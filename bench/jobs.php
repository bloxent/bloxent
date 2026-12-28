<?php

// Shared work (docs/shared.md) as an extension without conf.yml does it, and what Byteprint says for others. On a test panel: docker exec -i -u nginx <panel> php < bench/jobs.php
chdir('/app'); require 'vendor/autoload.php'; $app = require 'bootstrap/app.php'; $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
use Illuminate\Support\Facades\{Event,DB,Cache}; use Byteprint\Admin\Jobs; use Pterodactyl\Models\Server;
$ok = 0; $is = function (string $what, bool $good, mixed $more = null) use (&$ok) { $good ? $ok++ : print("WRONG $what ".json_encode($more)."\n"); };
$s = Server::first(); $is('nobody', Jobs::working($s) === [], Jobs::working($s));
$say = fn (array $m) => Event::dispatch('byteprint.job', [['format' => 1, 'extension' => 'demo', 'job' => 'j1', 'server' => $s->uuid, 'title' => 'Clean', 'state' => 'running', ...$m]]);
$say(['progress' => 40, 'cancel' => true]); $w = Jobs::working($s); $is('a report counts', count($w) === 1 && $w[0]['extension'] === 'demo' && ! isset($w[0]['from']), $w);
$say(['state' => 'done']); $is('and ends', Jobs::working($s) === []);
foreach (['x', null, [], ['state' => 'running'], ['extension' => '../a', 'job' => 'a', 'state' => 'running'], ['extension' => 'a', 'job' => "a\nb", 'state' => 'running'], ['extension' => 'a', 'job' => 'a', 'state' => 'running', 'server' => 'no', 'title' => ['x']]] as $bad) { Event::dispatch('byteprint.job', [$bad]); }
$is('nonsense is left out', Jobs::running() === [], Jobs::running());
$say(['alone' => false]); $is('one that disturbs nobody', Jobs::working($s) === [] && count(Jobs::running()) === 1); $say(['state' => 'failed']);
$say(['quiet' => 60]); $all = Cache::get('byteprint:reports'); $all['demo:j1']['updated'] -= 61; Cache::put('byteprint:reports', $all, 600); $is('a silent one is dead', Jobs::working($s) === []);
$say(['quiet' => 60]); $all = Cache::get('byteprint:reports'); $all['demo:j1']['updated'] += 7200; Cache::put('byteprint:reports', $all, 600); $is('a clock that was set back keeps nobody alive', Jobs::working($s) === []);
$say([]); $held = Cache::lock('byteprint:reports:lock', 5); $held->get(); $say(['state' => 'done']); $is('the end is heard though somebody died with the lock', Jobs::working($s) === [], Jobs::working($s));
Event::listen('byteprint.cancel', fn () => throw new RuntimeException('broken')); Event::listen('byteprint.cancel', fn (string $extension) => $extension === 'demo' ? true : null); $say(['cancel' => true]);
$request = Illuminate\Http\Request::create('/', 'POST'); $request->setUserResolver(fn () => Pterodactyl\Models\User::first()); try { $code = (new Jobs)->cancel($request, $s, 'demo', 'j1')->getStatusCode(); } catch (Throwable $why) { $code = $why->getMessage(); } $is('one that breaks keeps nobody from stopping', $code === 202, $code); $say(['state' => 'cancelled']);
$s->forceFill(['status' => 'installing'])->saveQuietly(); $is('install', Jobs::working($s->refresh())[0]['extension'] === 'panel'); $s->forceFill(['status' => null])->saveQuietly();
$b = DB::table('backups')->insertGetId(['server_id' => $s->id, 'uuid' => (string) Illuminate\Support\Str::uuid(), 'name' => 'x', 'ignored_files' => '[]', 'disk' => 'wings', 'bytes' => 0, 'created_at' => now(), 'updated_at' => now()]); $is('backup', (Jobs::working($s)[0]['title'] ?? '') === 'Backup', Jobs::working($s)); DB::table('backups')->delete($b);
Event::listen('byteprint.working', fn ($server, $who) => ['extension' => 'one', 'title' => 'One']); Event::listen('byteprint.working', fn () => null); Event::listen('byteprint.working', fn () => throw new RuntimeException('broken'));
$w = Jobs::working($s); $is('own answer, none, and a broken one', array_column($w, 'extension') === ['one', 'unknown'], $w);
DB::statement('create table tplx_jobs (id int auto_increment primary key, server_id int, status varchar(20), updated_at timestamp)'); DB::table('tplx_jobs')->insert(['server_id' => $s->id, 'status' => 'running', 'updated_at' => now()]);
$is('an older extension by its table', in_array('templates', array_column(Jobs::working($s), 'extension'), true)); DB::table('tplx_jobs')->update(['updated_at' => now()->subHours(4)]); $is('left behind', ! in_array('templates', array_column(Jobs::working($s), 'extension'), true)); DB::statement('drop table tplx_jobs');
$t = hrtime(true); for ($i = 0; $i < 20; $i++) Jobs::answer($s); echo 'one answer ', round((hrtime(true) - $t) / 2e7, 1), " ms\n";
echo "$ok right\n";
