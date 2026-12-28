<?php

namespace Byteprint\Runtime\__NS__;

use Closure;
use Illuminate\Contracts\Cache\LockTimeoutException;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Str;
use Pterodactyl\Models\Server;
use Pterodactyl\Models\User;
use Pterodactyl\Services\Extensions\ExtensionJobProgress;
use Throwable;

/**
 * Work that takes a while, told to everybody the same way. docs/shared.md has the three events behind it, for extensions without conf.yml.
 * All of it works on a panel without Byteprint: then nobody listens, and the extensions still ask each other.
 */
final class Jobs
{
    private const string ID = '__ID__';

    /** What is over can still be read for a day. */
    private const int KEPT = 86400;

    /**
     * Starts a job. With a server nobody else may be at work there, and null comes back when somebody is: say so, or try again later.
     *
     * @param int $quiet Seconds without a word after which it counts as dead, so that a worker that fell over blocks nobody for ever.
     */
    public static function start(string $title, ?Server $server = null, ?User $user = null, bool $alone = true, bool $cancel = false, int $quiet = 900): ?Job
    {
        $begin = function () use ($title, $server, $user, $alone, $cancel, $quiet): ?Job {
            if ($server !== null && $alone && self::working($server) !== []) {
                return null;
            }
            // With a person behind it the panel's own hook useExtensionJobProgress(id) follows it too.
            $id = $user === null ? null : rescue(fn () => app(ExtensionJobProgress::class)->begin(self::ID, $user, $server)->id, null, false);
            $job = new Job([
                'format' => 1, 'extension' => self::ID, 'job' => $id ?? (string) Str::uuid(), 'server' => $server?->uuid, 'title' => Str::limit($title, 120, ''),
                'state' => 'running', 'progress' => null, 'text' => '', 'alone' => $server !== null && $alone, 'cancel' => $cancel, 'user' => $user?->id,
                'started' => time(), 'updated' => time(), 'quiet' => max(60, min(86400, $quiet)),
            ]);
            self::keep($job->report);

            return $job;
        };
        if ($server === null || ! $alone) {
            return $begin();
        }
        try {
            // Everybody who starts work on a server holds this one while asking and beginning, so two never begin together.
            return Cache::lock('byteprint:working:'.$server->uuid, 20)->block(10, $begin);
        } catch (LockTimeoutException) {
            return null;
        }
    }

    /** The same job in another process, a worker for example. */
    public static function find(string $id): ?Job
    {
        $report = Cache::get(self::key($id));

        return is_array($report) ? new Job($report) : null;
    }

    /**
     * Who works at this server right now. Empty means nobody.
     *
     * @return list<array{extension: string, title: string, since: ?int, job: ?string}>
     */
    public static function working(Server $server): array
    {
        $all = [];
        foreach (Event::getListeners('byteprint.working') as $listener) {
            try {
                $answer = $listener('byteprint.working', [$server, self::ID]);
            } catch (Throwable $problem) {
                report($problem);
                // Whoever cannot say it may be at work.
                $answer = [['extension' => 'unknown', 'title' => 'An extension could not say whether it is at work.']];
            }
            foreach (is_array($answer) ? (array_is_list($answer) ? $answer : [$answer]) : [] as $one) {
                if (is_array($one) && is_string($one['extension'] ?? null)) {
                    $all[] = $one + ['title' => $one['extension'], 'since' => null, 'job' => null];
                }
            }
        }
        // What an extension says about itself counts more than what Byteprint knows about it.
        $own = array_column(array_filter($all, fn (array $one): bool => ($one['from'] ?? null) !== 'byteprint'), 'extension');

        return array_values(array_filter($all, fn (array $one): bool => ($one['from'] ?? null) !== 'byteprint' || ! in_array($one['extension'], $own, true)));
    }

    /** What this extension answers to byteprint.working. */
    public static function answer(Server $server): array
    {
        $all = [];
        foreach (self::ids($server->uuid) as $id) {
            $one = Cache::get(self::key($id));
            if (is_array($one) && $one['alone'] && $one['state'] === 'running' && abs(time() - $one['updated']) < $one['quiet']) {
                $all[] = ['extension' => self::ID, 'title' => $one['title'], 'since' => $one['started'], 'job' => $id];
            }
        }

        return $all;
    }

    /** What this extension does on byteprint.cancel: it leaves a word for the worker. True when it did. */
    public static function cancel(string $extension, string $id, User $user): ?bool
    {
        $job = $extension === self::ID ? self::find($id) : null;
        if ($job === null) {
            return null;
        }
        $server = $job->report['server'] === null ? null : Server::query()->where('uuid', $job->report['server'])->first();
        $may = $user->root_admin || $job->report['user'] === $user->id || $server?->owner_id === $user->id;
        if (! $may || ! $job->report['cancel'] || $job->report['state'] !== 'running') {
            return false;
        }
        Cache::put(self::key($id).':cancel', true, self::KEPT);

        return true;
    }

    public static function asked(string $id): bool
    {
        return Cache::get(self::key($id).':cancel') === true;
    }

    /** @param array<string, mixed> $report */
    public static function keep(array $report): void
    {
        Cache::put(self::key($report['job']), $report, self::KEPT);
        if ($report['server'] !== null) {
            self::ids($report['server'], function (array $ids) use ($report): array {
                $ids = array_values(array_diff($ids, [$report['job']]));

                return $report['state'] === 'running' ? [...$ids, $report['job']] : $ids;
            });
        }
        // A listener of somebody else never stops the work.
        rescue(fn () => Event::dispatch('byteprint.job', [$report]));
    }

    /** @return list<string> */
    private static function ids(string $server, ?Closure $change = null): array
    {
        $key = 'byteprint:jobs:'.self::ID.':'.$server;
        if ($change === null) {
            return (array) Cache::get($key, []);
        }

        // Longer than one who died can hold it.
        return Cache::lock("$key:lock", 5)->block(7, function () use ($key, $change): array {
            $old = (array) Cache::get($key, []);
            $new = $change($old);
            if ($new !== $old) {
                Cache::put($key, $new, self::KEPT);
            }

            return $new;
        });
    }

    private static function key(string $id): string
    {
        return 'byteprint:job:'.self::ID.':'.$id;
    }
}
