<?php

// The log viewer: every entry once, nothing secret, no way out of its folder, and large files. On a test panel: docker exec -i -u nginx <panel> php < bench/log.php
chdir('/app'); require 'vendor/autoload.php'; $app = require 'bootstrap/app.php'; $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
use Byteprint\Admin\Log;
$ok = 0; $is = function (string $what, bool $good, mixed $more = null) use (&$ok) { $good ? $ok++ : print("WRONG $what ".json_encode($more)."\n"); };
$ask = function (array $q) { $r = (new Log)(Illuminate\Http\Request::create('/', 'GET', $q)); return json_decode($r->getContent(), true); };
$place = storage_path('logs/laravel-bench.log');
$dbpass = 'Zq7'.bin2hex(random_bytes(6)); config(['services.test.secret' => $dbpass]);
$nodeKey = Pterodactyl\Models\Node::first()->getDecryptedKey(); $appKey = substr(config('app.key'), 7);
$text = '';
for ($i = 1; $i <= 3000; $i++) { $text .= "[2026-12-26 10:00:00] production.".($i % 10 === 0 ? 'ERROR' : 'INFO').": entry number $i ".($i === 500 ? "key $appKey and $nodeKey" : '').($i === 600 ? "plain $dbpass here, mail bob@example.org from 91.34.7.12 password=Hunter22x" : '')." {\"exception\":\"x\n#0 /app/a.php(1)\n#1 {main}\"}\n"; }
file_put_contents($place, $text);
$seen = []; $all = ''; $before = null; $n = 0;
do { $a = $ask(['file' => 'laravel-bench.log'] + ($before === null ? [] : ['before' => $before])); foreach ($a['rows'] as $r) { preg_match('/number (\d+)/', $r['text'], $m); $seen[] = (int) $m[1]; $all .= $r['text'].$r['more']; } $before = $a['before']; $n++; } while ($before !== null && $n < 500);
$is('every entry once, newest first', $seen === range(3000, 1), [count($seen), $n]);
foreach (['node key' => $nodeKey, 'app key' => $appKey, 'config secret' => $dbpass, 'password' => 'Hunter22x', 'mail' => 'bob@example.org', 'address' => '91.34.7.12'] as $w => $secret) $is("hidden: $w", ! str_contains($all, $secret));
$a = $ask(['file' => 'laravel-bench.log', 'level' => 'error']); $is('only errors', count($a['rows']) === 40 && array_unique(array_column($a['rows'], 'level')) === ['error'], count($a['rows']));
$a = $ask(['file' => 'laravel-bench.log', 'words' => 'number 1234 ']); $is('search', count($a['rows']) === 1, count($a['rows']));
$a = $ask(['file' => 'laravel-bench.log', 'words' => substr($dbpass, 0, 6)]); $is('a secret is not found by its beginning', $a['rows'] === [], $a['rows']);
foreach (['../../.env', '/etc/passwd', 'laravel-bench.log/../../../.env', '..', ''] as $bad) { $a = $ask(['file' => $bad]); $is("no way out: $bad", $bad === '' ? str_starts_with($a['file'], 'laravel') : $a['file'] === null && $a['rows'] === [], $a['file']); }
@symlink('/etc/passwd', storage_path('logs/link.log')); $is('no links', ! in_array('link.log', array_column(Log::files(), 'name'), true)); @unlink(storage_path('logs/link.log'));
// one entry of 6 MB, and a file without entries
file_put_contents($place, "[2026-12-26 10:00:00] production.INFO: first\n[2026-12-26 10:00:01] production.ERROR: ".str_repeat("x y ", 1500000)."\n[2026-12-26 10:00:02] production.INFO: last\n");
$t = microtime(true); $rows = []; $before = null; $n = 0; do { $a = $ask(['file' => 'laravel-bench.log'] + ($before === null ? [] : ['before' => $before])); $rows = [...$rows, ...array_column($a['rows'], 'text')]; $before = $a['before']; $n++; } while ($before !== null && $n < 20);
$is('one huge entry does not hide the others', $rows[0] === 'last' && end($rows) === 'first', [array_map(fn ($r) => substr($r, 0, 20), $rows), $n]); echo 'huge ', round(microtime(true) - $t, 2), " s, ", $n, " asks\n";
file_put_contents($place, implode("\n", array_map(fn ($i) => "line $i of a program", range(1, 5000))));
$rows = []; $before = null; $n = 0; do { $a = $ask(['file' => 'laravel-bench.log'] + ($before === null ? [] : ['before' => $before])); $rows = [...$rows, ...array_column($a['rows'], 'text')]; $before = $a['before']; $n++; } while ($before !== null && $n < 300);
$is('a file of another shape', $rows === array_map(fn ($i) => "line $i of a program", range(5000, 1)), [count($rows), $n, $rows[0] ?? null]);
// A line longer than a piece, in a file of another shape: a secret is never cut in two, and never stands without its name.
$whole = function (array $q = []) use ($ask): string { $all = ''; $before = null; $n = 0; do { $a = $ask(['file' => 'laravel-bench.log'] + $q + ($before === null ? [] : ['before' => $before])); foreach ($a['rows'] as $r) { $all .= $r['text']."\n".$r['more']."\n"; } $before = $a['before']; } while ($before !== null && ++$n < 300); return $all; };
$cut = []; foreach (range(0, 40) as $shift) { foreach (['{"a":"'.str_repeat('x', 7000).'","password":"Hunter22secretvalue","b":"'.str_repeat('y', 11985 - $shift).'"}', 'x '.str_repeat('x', 7000).' Authorization: Bearer abcdefABCDEFsecretvalue '.str_repeat('y', 11985 - $shift)] as $line) { file_put_contents($place, "one\n$line\ntwo\n"); $all = $whole(); if (str_contains($all, 'value') || ! str_contains($all, "one\n") || ! str_contains($all, "two\n")) { $cut[] = $shift; } } }
$is('a long line keeps its secrets', $cut === [], $cut);
$old = base64_encode(random_bytes(32)); config(['app.previous_keys' => ["base64:$old"], 'database.redis.bench.url' => 'redis://default:Red1sSecretX@cache:6379']);
file_put_contents($place, "[2026-12-26 10:00:00] production.INFO: with $old and Red1sSecretX\n"); $all = $whole(); $is('an earlier key, and a password inside an address', ! str_contains($all, $old) && ! str_contains($all, 'Red1sSecretX'), $all);
// Whoever names a place in the middle of a secret does not get its first half.
$text = "[2026-12-26 10:00:00] production.INFO: first\n[2026-12-26 10:00:01] production.INFO: with $old behind\n"; file_put_contents($place, $text); $told = []; foreach (range(0, 30) as $n) { $told[] = json_encode($ask(['file' => 'laravel-bench.log', 'before' => strpos($text, $old) + $n])['rows']); }
$is('no secret bit by bit', array_filter($told, fn ($one) => str_contains($one, substr($old, 0, 4))) === [], $told[20]);
// One that cannot be cleaned is not shown, and hides no other.
file_put_contents($place, "[2026-12-26 10:00:00] production.INFO: first\n[2026-12-26 10:00:01] production.ERROR: ".'password="'.str_repeat('a b ', 2500)."\n[2026-12-26 10:00:02] production.INFO: last\n"); $was = ini_set('pcre.backtrack_limit', '10');
$rows = $ask(['file' => 'laravel-bench.log'])['rows'] ?? []; ini_set('pcre.backtrack_limit', $was); $is('one that cannot be cleaned hides alone', count($rows) === 3 && $rows[0]['text'] === 'last' && ($rows[1]['hidden'] ?? false) && $rows[1]['text'] === '' && $rows[2]['text'] === 'first', $rows);
foreach ([['words' => ['a']], ['file' => ['a']], ['level' => ['x']], ['before' => ['1']], ['before' => str_repeat('9', 30)], ['words' => "\xff\xfe"]] as $q) { try { $ask($q); $ok++; } catch (Throwable $why) { $is('an odd question', false, $why->getMessage()); } }
$h = fopen($place, 'w'); fwrite($h, "[2026-12-26 10:00:00] production.INFO: head\n"); $b = str_repeat(str_repeat('z', 127)."\n", 8192); for ($i = 0; $i < 300; $i++) fwrite($h, $b); fclose($h);
$a = $ask(['file' => 'laravel-bench.log']); $is('one endless entry is given up, and older text can be asked for', $a['rows'] === [] && $a['before'] > 0 && $a['before'] < 250e6, [count($a['rows']), $a['before']]);
// 100 MB
$h = fopen($place, 'w'); $b = str_repeat("[2026-12-26 10:00:00] production.INFO: ".str_repeat('word ', 40)."\n", 4000); for ($i = 0; $i < 100; $i++) fwrite($h, $b); fclose($h);
$t = microtime(true); $a = $ask(['file' => 'laravel-bench.log']); $one = microtime(true) - $t; $t = microtime(true); $a = $ask(['file' => 'laravel-bench.log', 'words' => 'never there']); echo '100 MB: first page ', round($one, 2), ' s, a search ', round(microtime(true) - $t, 2), ' s, ', round(memory_get_peak_usage() / 1e6), " MB\n"; $is('search goes on', $a['rows'] === [] && $a['before'] > 0);
unlink($place); echo "$ok right\n";
