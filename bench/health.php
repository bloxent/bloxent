<?php

// Health with one part after the other broken: it says so, quickly, and the others still answer. On a test panel: docker exec -i -u nginx <panel> php < bench/health.php

use Byteprint\Admin\Health;
use Illuminate\Support\Facades\Cache;
use Pterodactyl\Services\Extensions\ExtensionRepository;

chdir('/app');
require 'vendor/autoload.php';
$app = require 'bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();

$right = $wrong = 0;
$look = function () use ($app): array {
    $begun = microtime(true);
    $all = json_decode((new Health)($app->make(ExtensionRepository::class))->getContent(), true);

    return [array_column($all['checks'], null, 'name'), microtime(true) - $begun];
};
$is = function (string $what, array $set, string $name, string $tone, string $say, float $most = 5) use ($look, &$right, &$wrong): void {
    $was = array_map(fn (string $key): mixed => config($key), array_combine(array_keys($set), array_keys($set)));
    config($set);
    [$checks, $took] = $look();
    config($was);
    $one = $checks[$name];
    $good = count($checks) === 8 && $one['tone'] === $tone && $one['say'] === $say && $took < $most;
    $good ? $right++ : $wrong++;
    printf("%s %s, %.1f s%s\n", $good ? 'ok  ' : 'FAIL', $what, $took, $good ? '' : ' '.json_encode($one));
};
$own = 'database.connections.'.config('database.default');
$is('database works', [], 'database', 'good', 'answers');
$is('database with a wrong password', ["$own.password" => 'wrong'], 'database', 'bad', 'silent');
$is('database that nobody answers for', ["$own.host" => '10.255.255.1'], 'database', 'bad', 'silent');
$is('cache works', [], 'cache', 'good', 'answers');
$is('cache that nobody answers for', ['database.redis.cache.host' => '10.255.255.1', 'database.redis.default.host' => '10.255.255.1'], 'cache', 'bad', 'silent', 9);
$is('cache that forgets', ['cache.default' => 'array'], 'cache', 'care', 'forgets');
$is('no worker', ['queue.default' => 'sync'], 'queue', 'care', 'sync');
$is('mail into the log', ['mail.default' => 'log'], 'mail', 'care', 'log');
$is('mail server away', ['mail.default' => 'smtp', 'mail.mailers.smtp.host' => '127.0.0.1', 'mail.mailers.smtp.port' => 9], 'mail', 'bad', 'silent');
$is('mail server that nobody answers for', ['mail.default' => 'smtp', 'mail.mailers.smtp.host' => '10.255.255.1', 'mail.mailers.smtp.port' => 25], 'mail', 'bad', 'silent');
$is('mail server there', ['mail.default' => 'smtp', 'mail.mailers.smtp.host' => '127.0.0.1', 'mail.mailers.smtp.port' => 80], 'mail', 'good', 'answers');
$is('debug mode', ['app.debug' => true], 'debug', 'care', 'on');
$beat = Cache::get('byteprint:beat');
Cache::put('byteprint:beat', ['sent' => microtime(true) - 200, 'done' => null], 600);
$is('a worker that stands', [], 'queue', 'bad', 'stands');
$beat === null ? Cache::forget('byteprint:beat') : Cache::put('byteprint:beat', $beat, 600);
$tick = Cache::get('byteprint:tick');
Cache::put('byteprint:tick', time() - 3600, 600);
$is('a scheduler that stands', [], 'scheduler', 'bad', 'stands');
Cache::put('byteprint:tick', time() - 60, 600);
$is('a scheduler that runs', [], 'scheduler', 'good', 'works');
$tick === null ? Cache::forget('byteprint:tick') : Cache::put('byteprint:tick', $tick, 604800);
$logs = storage_path('logs');
$mode = fileperms($logs) & 07777;
chmod($logs, 0555);
$is('a folder it may not write', [], 'files', 'bad', 'shut');
chmod($logs, $mode);
echo "$right right, $wrong wrong\n";
exit($wrong > 0 ? 1 : 0);
