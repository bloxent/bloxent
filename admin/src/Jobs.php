<?php

namespace Byteprint\Admin;

use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Str;
use Pterodactyl\Models\Backup;
use Pterodactyl\Models\Schedule;
use Pterodactyl\Models\Server;
use Throwable;

/**
 * Work on servers, told and asked the same way by every extension. docs/shared.md has the three events: byteprint.working, byteprint.job and
 * byteprint.cancel. Byteprint only adds what others cannot say: what the panel does itself, and extensions from before there was one way.
 */
class Jobs
{
    private const string KEY = 'byteprint:reports';

    /**
     * Extensions that write down their work in a table: its name, then what differs from the columns server_id, status and updated_at.
     * Whoever answers byteprint.working itself is not looked up here.
     */
    private const array KNOWN = [
        'templates' => ['tplx_jobs'], 'eggs' => ['eggsx_changes'], 'versions' => ['versions_changes'], 'worlds' => ['worldx_jobs'], 'saves' => ['savex_jobs'],
        'rusttools' => ['rusttools_wipes'], 'importer' => ['impo_imports'], 'market' => ['market_changes', 'states' => ['reading', 'running', 'undoing']],
        'backups-plus' => ['bakplus_runs', 'server' => 'uuid'], 'factorio' => ['factorio_changes', 'state' => 'state', 'time' => 'beat', 'unix' => true],
        'arktools' => ['arktl_jobs'], 'palworld' => ['palworld_jobs'], 'terraria' => ['terraria_changes', 'state' => 'state', 'time' => 'beat', 'unix' => true],
        'apps' => ['appsx_jobs', 'state' => 'state', 'time' => 'touched', 'unix' => true],
        // A row is there as long as folders are moved; "why" says what stopped it.
        'zomboidtools' => ['zomboidtools_moves', 'state' => 'why', 'states' => null, 'time' => 'beat', 'unix' => true],
    ];

    /** Longer than this nothing takes; the row was left behind. */
    private const int HOURS = 3;

    public static function listen(): void
    {
        Event::listen('byteprint.job', self::heard(...));
        Event::listen('byteprint.working', self::answer(...));
    }

    /** One word of a running job. Reports that make no sense are left out, whoever sent them. */
    public static function heard(mixed $report = null): void
    {
        $one = self::good($report);
        if ($one === null) {
            return;
        }
        // Waits longer than one who died can hold it, or the end of a job would be lost and its server count as busy.
        rescue(fn () => Cache::lock(self::KEY.':lock', 5)->block(7, function () use ($one): void {
            $all = self::kept();
            $key = $one['extension'].':'.$one['job'];
            unset($all[$key]);
            if ($one['state'] === 'running') {
                $all[$key] = $one;
            }
            Cache::put(self::KEY, array_slice($all, -500, null, true), 86400);
        }), report: false);
    }

    /** @return list<array<string, mixed>> what runs and has said so lately */
    public static function running(): array
    {
        return array_values(self::kept());
    }

    /** A clock that was set back must not make a job live longer, so a word from the future counts like an old one. @return array<string, array<string, mixed>> */
    private static function kept(): array
    {
        return array_filter((array) Cache::get(self::KEY, []), fn (mixed $one): bool => is_array($one) && abs(time() - $one['updated']) < $one['quiet']);
    }

    /** @return array<string, mixed>|null */
    private static function good(mixed $report): ?array
    {
        if (! is_array($report) || ! in_array($report['state'] ?? null, ['running', 'done', 'failed', 'cancelled'], true)) {
            return null;
        }
        [$extension, $job, $server] = [$report['extension'] ?? null, $report['job'] ?? null, $report['server'] ?? null];
        if (! is_string($extension) || preg_match('/^[a-z][a-z0-9-]{0,63}$/D', $extension) !== 1 || ! is_string($job) || preg_match('/^[\w.:-]{1,64}$/D', $job) !== 1 || ($server !== null && ! Str::isUuid($server))) {
            return null;
        }
        $number = fn (string $key, int $least, int $most, ?int $else): ?int => is_int($report[$key] ?? null) ? max($least, min($most, $report[$key])) : $else;
        $text = fn (string $key, int $most): string => is_string($report[$key] ?? null) ? Str::limit($report[$key], $most, '') : '';

        return ['extension' => $extension, 'job' => $job, 'server' => $server, 'title' => $text('title', 120) ?: $extension, 'state' => $report['state'], 'text' => $text('text', 300), 'progress' => $number('progress', 0, 100, null),
            'alone' => $server !== null && ($report['alone'] ?? true) === true, 'cancel' => ($report['cancel'] ?? false) === true, 'started' => $number('started', 0, time(), time()), 'updated' => time(), 'quiet' => $number('quiet', 60, 86400, 900)];
    }

    /** @return list<array<string, mixed>> */
    public static function answer(mixed $server = null): array
    {
        if (! $server instanceof Server) {
            return [];
        }
        $say = fn (string $who, string $title, mixed $since = null, ?string $job = null): array => ['extension' => $who, 'title' => $title, 'since' => is_numeric($since) ? (int) $since : ($since === null ? null : (strtotime((string) $since) ?: null)), 'job' => $job, 'from' => 'byteprint'];
        $all = [];
        foreach (self::kept() as $one) {
            if ($one['alone'] && $one['server'] === $server->uuid) {
                $all[] = $say($one['extension'], $one['title'], $one['started'], $one['job']);
            }
        }
        if ($server->status === Server::STATUS_INSTALLING) {
            $all[] = $say('panel', 'Install');
        }
        if ($server->status === Server::STATUS_RESTORING_BACKUP) {
            $all[] = $say('panel', 'Restore a backup');
        }
        if ($server->transfer()->exists()) {
            $all[] = $say('panel', 'Move to another node');
        }
        $since = now()->subHours(self::HOURS);
        $backup = Backup::query()->where('server_id', $server->id)->whereNull('completed_at')->where('created_at', '>', now()->subHours(6))->first();
        if ($backup !== null) {
            $all[] = $say('panel', 'Backup', $backup->created_at);
        }
        $schedule = Schedule::query()->where('server_id', $server->id)->where('is_processing', true)->where('updated_at', '>', $since)->first();
        if ($schedule !== null) {
            $all[] = $say('panel', "Schedule {$schedule->name}", $schedule->updated_at);
        }
        $tables = array_flip(rescue(fn (): array => Schema::getTableListing(schemaQualified: false), [], false));
        foreach (self::KNOWN as $name => $how) {
            if (! isset($tables[$how[0]])) {
                continue;
            }
            try {
                if (self::busy($server, $how)) {
                    $all[] = $say($name, $name);
                }
            } catch (Throwable) {
                // Whoever cannot be asked may be at work.
                $all[] = $say($name, $name);
            }
        }

        return $all;
    }

    /** @param array<int|string, mixed> $how */
    private static function busy(Server $server, array $how): bool
    {
        [$table, $column, $state, $time] = [$how[0], $how['server'] ?? 'server_id', $how['state'] ?? 'status', $how['time'] ?? 'updated_at'];
        // Another version of it, with a table nobody knows here.
        if (! Schema::hasColumns($table, [$column, $state, $time])) {
            return false;
        }
        $since = now()->subHours(self::HOURS);

        return DB::table($table)->where($column, $column === 'uuid' ? $server->uuid : $server->id)
            ->when(array_key_exists('states', $how) && $how['states'] === null, fn ($query) => $query->whereNull($state), fn ($query) => $query->whereIn($state, $how['states'] ?? ['running']))
            ->where($time, '>', ($how['unix'] ?? false) ? $since->getTimestamp() : $since)->exists();
    }

    /** Everybody who works at a server, each said once. @return list<array<string, mixed>> */
    public static function working(Server $server): array
    {
        $all = [];
        foreach (Event::getListeners('byteprint.working') as $listener) {
            try {
                $answer = $listener('byteprint.working', [$server, 'byteprint']);
            } catch (Throwable $problem) {
                report($problem);
                $answer = [['extension' => 'unknown', 'title' => 'An extension could not say whether it is at work.']];
            }
            foreach (is_array($answer) ? (array_is_list($answer) ? $answer : [$answer]) : [] as $one) {
                if (is_array($one) && is_string($one['extension'] ?? null)) {
                    $all[] = $one;
                }
            }
        }
        $own = array_column(array_filter($all, fn (array $one): bool => ($one['from'] ?? null) !== 'byteprint'), 'extension');

        return array_values(array_map(fn (array $one): array => ['extension' => $one['extension'], 'title' => is_string($one['title'] ?? null) ? $one['title'] : $one['extension'], 'since' => $one['since'] ?? null, 'job' => $one['job'] ?? null],
            array_filter($all, fn (array $one): bool => ($one['from'] ?? null) !== 'byteprint' || ! in_array($one['extension'], $own, true))));
    }

    /** For the page of a server. The panel has checked that this person may see it. */
    public function show(Server $server): JsonResponse
    {
        $reports = collect(self::kept())->where('server', $server->uuid);

        return new JsonResponse(['working' => array_map(function (array $one) use ($reports): array {
            $report = $reports->first(fn (array $other): bool => $other['extension'] === $one['extension'] && $other['job'] === $one['job']);

            return [...$one, 'progress' => $report['progress'] ?? null, 'text' => $report['text'] ?? '', 'cancel' => $report['cancel'] ?? false];
        }, self::working($server))], headers: ['Cache-Control' => 'no-store']);
    }

    /** Asks the extension to stop its job. Whether this person may do that, it decides itself. */
    public function cancel(Request $request, Server $server, string $extension, string $job): JsonResponse
    {
        $one = self::kept()["$extension:$job"] ?? null;
        abort_if($one === null || $one['server'] !== $server->uuid, 404);
        $asked = false;
        foreach (Event::getListeners('byteprint.cancel') as $listener) {
            // One that breaks must not keep the others from hearing it.
            $asked = rescue(fn (): bool => $listener('byteprint.cancel', [$extension, $job, $request->user()]) === true, false) || $asked;
        }
        abort_unless($asked, 403);

        return new JsonResponse(['asked' => true], 202);
    }
}
