<?php

namespace Byteprint\Admin;

use Closure;
use Illuminate\Http\JsonResponse;
use Illuminate\Redis\RedisManager;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Queue;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Str;
use PDO;
use Pterodactyl\Models\Server;
use Pterodactyl\Services\Extensions\ExtensionRepository;
use Throwable;

/**
 * Whether what the panel stands on works. Every question is asked by itself and with a time limit, so one that hangs or fails takes nothing
 * else with it. It changes nothing: a value in the cache and one tiny job are all it leaves behind.
 */
class Health
{
    /** Seconds a part of the panel has for its answer. */
    private const int LIMIT = 2;

    /** Milliseconds after which an answer makes every page slow. */
    private const int SLOW = 400;

    private const string TICK = 'byteprint:tick';

    public function __invoke(ExtensionRepository $extensions): JsonResponse
    {
        $checks = [
            $this->check('database', $this->database(...)),
            $this->check('cache', $this->cache(...)),
            $this->check('queue', $this->queue(...)),
            $this->check('scheduler', $this->scheduler(...)),
            $this->check('mail', $this->mail(...)),
            $this->check('disk', $this->disk(...)),
            $this->check('files', fn (): array => $this->files($extensions)),
            $this->check('debug', $this->debug(...)),
        ];

        return new JsonResponse(['checks' => $checks, 'works' => rescue($this->works(...), [], false)], headers: ['Cache-Control' => 'no-store']);
    }

    /** The scheduler was here. Called by the job it runs anyway every ten minutes. */
    public static function tick(): void
    {
        rescue(fn () => Cache::put(self::TICK, time(), 604800), report: false);
    }

    /** @param Closure(): array{0: string, 1: string, 2?: array<string, mixed>} $look tone, word and what is filled in */
    private function check(string $name, Closure $look): array
    {
        try {
            [$tone, $say, $values] = $look() + [2 => []];
        } catch (Throwable) {
            // The reason is in the panel's log or cannot be; it may hold a password, so it is not shown here.
            [$tone, $say, $values] = ['bad', 'silent', []];
        }

        return ['name' => $name, 'tone' => $tone, 'say' => $say, 'values' => (object) $values];
    }

    /** A connection of its own, so that its time limit touches nobody else. */
    private function database(): array
    {
        $own = (array) config('database.connections.'.config('database.default'));
        $own['options'] = [PDO::ATTR_TIMEOUT => self::LIMIT] + ($own['options'] ?? []);
        $before = ini_set('mysqlnd.net_read_timeout', (string) (self::LIMIT + 1));
        config(['database.connections.byteprint_health' => $own]);
        try {
            $link = DB::connection('byteprint_health');
            $link->select('select 1');
            $from = hrtime(true);
            $link->select('select 1');

            return $this->took($from);
        } finally {
            DB::purge('byteprint_health');
            is_string($before) && ini_set('mysqlnd.net_read_timeout', $before);
        }
    }

    private function cache(): array
    {
        $store = (array) config('cache.stores.'.config('cache.default'));
        if (in_array($store['driver'] ?? '', ['array', 'null'], true)) {
            return ['care', 'forgets'];
        }
        $sign = Str::random(12);
        if (($store['driver'] ?? '') === 'redis') {
            $all = (array) config('database.redis');
            $link = $store['connection'] ?? 'default';
            $all[$link] = ['timeout' => self::LIMIT, 'read_timeout' => self::LIMIT] + (array) ($all[$link] ?? []);
            $redis = (new RedisManager(app(), (string) ($all['client'] ?? 'phpredis'), $all))->connection($link);
            $redis->command('get', ['byteprint:sign']);
            $from = hrtime(true);
            $redis->command('setex', ['byteprint:sign', 30, $sign]);

            return $redis->command('get', ['byteprint:sign']) === $sign ? $this->took($from) : ['bad', 'lost'];
        }
        $from = hrtime(true);

        return Cache::put('byteprint:sign', $sign, 30) && Cache::get('byteprint:sign') === $sign ? $this->took($from) : ['bad', 'lost'];
    }

    /** @return array{0: string, 1: string, 2: array<string, int>} */
    private function took(int $from): array
    {
        $ms = max(1, (int) round((hrtime(true) - $from) / 1e6));

        return $ms > self::SLOW ? ['care', 'slow', ['ms' => $ms]] : ['good', 'answers', ['ms' => $ms]];
    }

    private function queue(): array
    {
        $driver = (string) config('queue.connections.'.config('queue.default').'.driver');
        if ($driver === 'sync') {
            return ['care', 'sync'];
        }
        if (in_array($driver, ['null', ''], true)) {
            return ['bad', 'thrown'];
        }
        $beat = Beat::send();
        if ($beat['done'] === null) {
            $since = (int) (microtime(true) - $beat['sent']);

            // The worker looks every three seconds, and one long job before this one is no fault.
            return $since < 90 ? ['wait', 'waits'] : ['bad', 'stands', ['since' => (int) $beat['sent']]];
        }
        $waiting = array_sum(array_map(fn (string $name): int => (int) Queue::size($name), array_unique(['high', 'standard', 'low', (string) config('queue.connections.'.config('queue.default').'.queue', 'standard')])));
        if ($waiting > 100) {
            return ['care', 'many', ['count' => $waiting]];
        }
        $table = (string) config('queue.failed.table', 'failed_jobs');
        $failed = Schema::hasTable($table) ? DB::table($table)->where('failed_at', '>', now()->subDays(7))->count() : 0;

        return $failed > 0 ? ['care', 'failed', ['count' => $failed]] : ['good', 'works', ['seconds' => max(1, (int) round($beat['done'] - $beat['sent']))]];
    }

    private function scheduler(): array
    {
        $last = Cache::get(self::TICK);
        // Redis gives a number back as a text.
        if (! is_numeric($last)) {
            return ['wait', 'new'];
        }
        $last = (int) $last;

        // Every ten minutes, and one may be missed while something large runs.
        return time() - $last > 1500 ? ['bad', 'stands', ['since' => $last]] : ['good', 'works', ['since' => $last]];
    }

    private function mail(): array
    {
        $name = (string) config('mail.default');
        $mailer = (array) config("mail.mailers.$name");
        $driver = (string) ($mailer['transport'] ?? $name);
        if (in_array($driver, ['log', 'array', ''], true)) {
            return ['care', 'log'];
        }
        if ($driver !== 'smtp') {
            return ['good', 'set', ['driver' => $driver]];
        }
        // Only whether somebody answers at that door: no name, no password and no mail goes there.
        [$host, $port] = [(string) ($mailer['host'] ?? ''), (int) ($mailer['port'] ?? 25)];
        $line = $host === '' ? false : @stream_socket_client('tcp://'.(str_contains($host, ':') && $host[0] !== '[' ? "[$host]" : $host).':'.$port, $code, $why, self::LIMIT + 1);
        if ($line === false) {
            return ['bad', 'silent', ['host' => "$host:$port"]];
        }
        fclose($line);

        return ['good', 'answers', ['host' => "$host:$port"]];
    }

    private function disk(): array
    {
        $least = null;
        foreach ([storage_path(), base_path(), storage_path('app')] as $folder) {
            [$all, $free] = [@disk_total_space($folder), @disk_free_space($folder)];
            if ($all && $free !== false && ($least === null || $free < $least['free'])) {
                $least = ['free' => $free, 'all' => $all];
            }
        }
        if ($least === null) {
            return ['wait', 'unknown'];
        }
        $gigabyte = 1024 ** 3;

        return match (true) {
            $least['free'] < $gigabyte / 4 => ['bad', 'little', $least],
            $least['free'] < $gigabyte * 2 && $least['free'] / $least['all'] < 0.1 => ['care', 'little', $least],
            default => ['good', 'room', $least],
        };
    }

    private function files(ExtensionRepository $extensions): array
    {
        $folders = [storage_path('logs'), storage_path('framework/cache'), storage_path('framework/views'), base_path('bootstrap/cache'), $extensions->directory(), (string) config('extensions.assets_directory')];
        $logs = glob(storage_path('logs').'/*.log') ?: [];
        $own = glob($extensions->directory().'/*', GLOB_ONLYDIR) ?: [];
        $shut = array_filter([...$folders, ...array_slice($logs, -3), ...$own], fn (string $place): bool => $place !== '' && file_exists($place) && ! is_writable($place));
        $short = fn (string $place): string => ltrim(str_replace(base_path(), '', $place), '/');

        return $shut === [] ? ['good', 'fine'] : ['bad', 'shut', ['names' => array_map($short, array_slice(array_values($shut), 0, 5))]];
    }

    private function debug(): array
    {
        return config('app.debug') ? ['care', 'on'] : ['good', 'off'];
    }

    /** What extensions say they are doing. */
    private function works(): array
    {
        $names = Server::query()->whereIn('uuid', array_filter(array_column($all = Jobs::running(), 'server')))->pluck('name', 'uuid');

        return array_map(fn (array $one): array => ['extension' => $one['extension'], 'title' => $one['title'], 'text' => $one['text'], 'progress' => $one['progress'], 'started' => $one['started'], 'server' => $names[$one['server'] ?? ''] ?? null], $all);
    }
}
