<?php

// What the page may never do, on a test panel: docker exec -i -u nginx <panel> php < bench/store.php
// It uses a made-up list and a made-up extension "storetest", and takes both away again.

use Byteprint\Admin\Before;
use Byteprint\Admin\Shelf;
use Byteprint\Admin\Step;
use Byteprint\Admin\Work;
use Illuminate\Http\Request;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Http;
use Pterodactyl\Contracts\Extensions\RemovesExtensions;
use Pterodactyl\Models\Extension;
use Pterodactyl\Services\Extensions\ExtensionRepository;

chdir('/app');
require '/app/vendor/autoload.php';
$app = require '/app/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();

$right = $wrong = 0;
$is = function (string $what, mixed $got, mixed $want) use (&$right, &$wrong): void {
    $got === $want ? $right++ : $wrong++;
    if ($got !== $want) {
        echo "WRONG $what: ".json_encode($got).' instead of '.json_encode($want)."\n";
    }
};
$pack = function (string $version, string $boot = '', string $id = 'storetest', array $more = []): string {
    $file = tempnam('/tmp', 'st');
    $zip = new ZipArchive;
    $zip->open($file, ZipArchive::OVERWRITE);
    $class = 'V'.str_replace('.', '', $version);
    $zip->addFromString('extension.json', json_encode(['id' => $id, 'name' => 'Store test', 'version' => $version, 'provider' => "StoreTest\\$class", 'autoload' => ['StoreTest\\' => 'src/'], 'requires' => ['panel' => '^2.0', 'php' => '^8.3', 'sdk' => '^2.0'], ...$more]));
    $zip->addFromString("src/$class.php", "<?php\nnamespace StoreTest;\nclass $class extends \\Pterodactyl\\Extensions\\ExtensionProvider { public function boot(): void { $boot } }\n");
    $zip->close();

    return $file;
};
$list = 'https://list.test/list.json';
$own = $app->make(ExtensionRepository::class)->settings('byteprint');
$was = [$own->get('state'), $own->get('did'), $own->get('nightly')];
$offer = function (?string $file, array $entry = []) use ($list): void {
    Cache::store('file')->forget('byteprint:list-2:'.sha1($list));
    Cache::store('file')->forget('byteprint:list-2:'.sha1($list).':failed');
    $bytes = $file === null ? '' : file_get_contents($file);
    Http::swap(new Illuminate\Http\Client\Factory);
    Http::fake([
        'list.test/list.json' => Http::response(json_encode(['format' => 1, 'extensions' => [['id' => 'storetest', 'name' => 'Store test', 'version' => '1.0.0', 'file' => 'https://list.test/a.pteroext', 'sha256' => hash('sha256', $bytes), ...$entry]]])),
        'list.test/a.pteroext' => Http::response($bytes),
        '*' => Http::response('no', 404),
    ]);
};
$ask = function (string $what, mixed ...$more) use ($app): array {
    foreach ([ExtensionRepository::class, Shelf::class, Work::class] as $class) {
        $app->forgetInstance($class);
    }
    $answer = $app->make(Work::class)->$what(...$more);

    return $answer->getData(true) + ['status' => $answer->getStatusCode()];
};
$version = fn (): ?string => Extension::query()->where('identifier', 'storetest')->value('version');
$on = fn (): bool => (bool) Extension::query()->where('identifier', 'storetest')->value('enabled');
$get = fn (): array => $ask('get', Request::create('/', 'POST'), 'storetest');

try {
    $own->set('state', ['list' => $list]);

    $offer($pack('1.0.0'), ['sha256' => str_repeat('0', 64)]);
    $is('a file with another checksum', $get()['why'] ?? null, 'checksum');
    $offer($pack('1.0.0'), ['sha256' => 'none']);
    $is('no checksum at all', $get()['why'] ?? null, 'gone');
    foreach (['http://list.test/a.pteroext', 'https://169.254.169.254/a', 'https://evil.test/a', 'file:///etc/passwd', '../a.pteroext', 'https://list.test@evil.test/a'] as $bad) {
        $offer($pack('1.0.0'), ['file' => $bad]);
        $is("a package from $bad", $get()['why'] ?? null, 'gone');
    }
    $offer($pack('1.0.0', '', 'otherid'));
    $is('a package that is another extension', $get()['why'] ?? null, 'checksum');
    $offer($pack('1.0.1'));
    $is('a package that is another version', $get()['why'] ?? null, 'checksum');
    $offer($pack('1.0.0'), ['withdrawn' => 'bad']);
    $is('a withdrawn version', $get()['why'] ?? null, 'gone');
    $offer($pack('1.0.0', '', 'storetest', ['requires' => ['panel' => '^9.0', 'php' => '^8.3', 'sdk' => '^2.0']]));
    $is('one for another panel', $get()['why'] ?? null, 'failed');
    $is('nothing came in by all this', $version(), null);

    $offer($pack('1.0.0'));
    $is('a good one', $get()['after'] ?? null, '1.0.0');
    $is('it is on', $on(), true);

    $offer($pack('1.1.0', 'throw new \RuntimeException("broken on purpose");'), ['version' => '1.1.0']);
    $bad = $get();
    $is('an update that throws goes back', [$bad['why'] ?? null, $bad['version'] ?? null, $version(), $on()], ['returned', '1.0.0', '1.0.0', true]);
    $is('and says why', str_contains($bad['detail'] ?? '', 'broken on purpose'), true);
    // A visitor who met 1.1.0 writes it down late, when 1.0.0 is back.
    $late = fn () => Extension::query()->where('identifier', 'storetest')->update(['error' => 'broken on purpose', 'error_phase' => 'boot', 'errored_at' => now()]);
    $late();
    $offer($pack('1.1.1', 'this is no php'), ['version' => '1.1.1']);
    $is('an update PHP cannot read goes back', [$get()['why'] ?? null, $version(), $on()], ['returned', '1.0.0', true]);
    $offer($pack('1.1.2', '} public function register(string $needed): void {'), ['version' => '1.1.2']);
    $is('an update that stops PHP for good goes back', [$get()['why'] ?? null, $version(), $on()], ['returned', '1.0.0', true]);
    exec('php artisan byteprint:look storetest', $out, $code);
    $is('and what is back runs', $code, 0);

    // Somebody who met a version that is gone does not switch off the one that is back.
    $file = $app->make(ExtensionRepository::class)->directory().'/storetest/extension.json';
    $good = file_get_contents($file);
    $met = function () use ($app, $file): void {
        (new ReflectionMethod(Byteprint\Admin\Guard::class, 'ended'))->invoke(null, $app, 'Declaration of x', dirname($file).'/src/V100.php');
        $app->make(ExtensionRepository::class)->flushDiscovery();
    };
    $app->make(ExtensionRepository::class)->flushDiscovery();
    $app->make(ExtensionRepository::class)->discovered();
    file_put_contents($file, str_replace('"1.0.0"', '"1.0.9"', $good));
    $met();
    $is('a late one leaves the version that came after it', $on(), true);
    file_put_contents($file, $good);
    $app->make(ExtensionRepository::class)->flushDiscovery();
    $met();
    $is('one that is still there is switched off', $on(), false);
    Artisan::call('p:extension:enable', ['id' => 'storetest']);
    $is('and on again', $on(), true);

    // At night: not again what did not work.
    $late();
    $offer($pack('1.2.0', 'throw new \RuntimeException("x");'), ['version' => '1.2.0']);
    $is('at night it fails once', Artisan::call('byteprint:update', ['id' => 'storetest']), 1);
    $is('and the old one is there', $version(), '1.0.0');
    $did = array_values(array_filter((array) $app->make(ExtensionRepository::class)->settings('byteprint')->get('did'), fn ($one) => $one['what'] === 'night'));
    $is('written down', [$did[0]['after'] ?? null, $did[0]['result'] ?? null], ['1.2.0', 'failed']);
    $is('the second night leaves it', [Artisan::call('byteprint:update'), $version()], [0, '1.0.0']);

    $offer($pack('1.3.0'), ['version' => '1.3.0']);
    $is('a good update', [$get()['after'] ?? null, $version()], ['1.3.0', '1.3.0']);
    $is('the way back is kept', Before::all()['storetest']['version'] ?? null, '1.0.0');
    $is('back', [$ask('back', Request::create('/', 'POST'), 'storetest')['after'] ?? null, $version()], ['1.0.0', '1.0.0']);

    // One that is off stays off.
    Artisan::call('p:extension:disable', ['id' => 'storetest']);
    $offer($pack('1.3.0'), ['version' => '1.3.0']); // A made-up answer can be read once only.
    $is('an update of one that is off leaves it off', [($off = $get())['after'] ?? json_encode($off), $on()], ['1.3.0', false]);

    $lock = Cache::lock('byteprint:work', 30);
    $lock->get();
    $is('two at a time', $get()['why'] ?? null, 'busy');
    $lock->release();

    $file = fn (string $path, bool $look = false): Request => Request::create('/', 'POST', $look ? ['look' => '1'] : [], [], ['package' => new UploadedFile($path, 'x.pteroext', null, null, true)]);
    $odd = tempnam('/tmp', 'st');
    file_put_contents($odd, 'no zip');
    $is('a file that is no package', $ask('bring', $file($odd, true))['why'] ?? null, 'file');
    $zip = new ZipArchive;
    $zip->open($odd, ZipArchive::OVERWRITE);
    $zip->addFromString('../../evil.php', 'x');
    $zip->addFromString('extension.json', '{}');
    $zip->close();
    $is('a package that writes outside', $ask('bring', $file($odd, true))['why'] ?? null, 'file');
    $is('no file at all', $ask('bring', Request::create('/', 'POST'))['why'] ?? null, 'upload');
    $seen = $ask('bring', $file($pack('1.3.0'), true));
    $is('looking changes nothing', [$seen['here'] ?? null, $version()], ['1.3.0', '1.3.0']);

    // The same name, made by somebody else.
    $bob = ['author' => 'Bob'];
    $agree = Request::create('/', 'POST', ['author' => '1']);
    $offer($pack('1.4.0', '', 'storetest', $bob), ['version' => '1.4.0']);
    $other = $get();
    $is('the work of another author asks first', [$other['why'] ?? null, $other['installed'] ?? null, $other['offered'] ?? null, $version()], ['author', null, 'Bob', '1.3.0']);
    $offer($pack('1.4.0', '', 'storetest', $bob), ['version' => '1.4.0']);
    $is('at night it does not come at all', [Artisan::call('byteprint:update', ['id' => 'storetest']), $version()], [1, '1.3.0']);
    $is('a file of another author says so when it is looked at', $ask('bring', $file($pack('1.4.0', '', 'storetest', $bob), true))['other'] ?? null, ['installed' => null, 'offered' => 'Bob']);
    $is('and does not come in without a word', [$ask('bring', $file($pack('1.4.0', '', 'storetest', $bob)))['why'] ?? null, $version()], ['author', '1.3.0']);
    $offer($pack('1.4.0', '', 'storetest', $bob), ['version' => '1.4.0']);
    $is('it comes when somebody agrees', [$ask('get', $agree, 'storetest')['after'] ?? null, $version()], ['1.4.0', '1.4.0']);
    $offer($pack('1.5.0', '', 'storetest', ['author' => ' bob ']), ['version' => '1.5.0']);
    $is('the same author never asks', [$get()['after'] ?? null, $version()], ['1.5.0', '1.5.0']);

    // A server that is busy for a moment, first for the list, then for the file.
    $offer($path = $pack('1.6.0', '', 'storetest', $bob), ['version' => '1.6.0']);
    $bytes = file_get_contents($path);
    $body = json_encode(['format' => 1, 'extensions' => [['id' => 'storetest', 'name' => 'Store test', 'version' => '1.6.0', 'file' => 'https://list.test/a.pteroext', 'sha256' => hash('sha256', $bytes)]]]);
    Http::swap(new Illuminate\Http\Client\Factory);
    Http::fake(['list.test/list.json' => Http::sequence()->push('', 503)->push($body), 'list.test/a.pteroext' => Http::sequence()->push('', 503)->push('', 502)->push($bytes)]);
    $is('busy for a moment is asked again', [$get()['after'] ?? null, $version()], ['1.6.0', '1.6.0']);
    $offer($pack('1.7.0', '', 'storetest', $bob), ['version' => '1.7.0']);
    Http::swap(new Illuminate\Http\Client\Factory);
    Http::fake(['list.test/*' => Http::response('', 503)]);
    $app->make(Shelf::class)->read(true);
    $is('busy all the time says so and changes nothing', [$get()['why'] ?? null, $version()], ['away', '1.6.0']);
    $offer($pack('1.6.0', '', 'storetest', $bob), ['version' => '1.6.0']);

    // Several as one step: the bad one goes back, the others stay, and one press takes them back.
    $offers = function (array $files) use ($list): void {
        Cache::store('file')->forget('byteprint:list-2:'.sha1($list));
        Cache::store('file')->forget('byteprint:list-2:'.sha1($list).':failed');
        $answers = $rows = [];
        foreach ($files as $id => [$version, $file]) {
            $answers["list.test/$id.pteroext"] = Http::response(file_get_contents($file));
            $rows[] = ['id' => $id, 'name' => $id, 'version' => $version, 'file' => "https://list.test/$id.pteroext", 'sha256' => hash_file('sha256', $file)];
        }
        Http::swap(new Illuminate\Http\Client\Factory);
        Http::fake(['list.test/list.json' => Http::response(json_encode(['format' => 1, 'extensions' => $rows])), ...$answers, '*' => Http::response('no', 404)]);
    };
    $some = function (string $version, array $boots = []) use ($pack): array {
        $files = [];
        foreach (['storetest', 'storetest-b', 'storetest-c'] as $n => $id) {
            // Each with a class of its own, for they run side by side.
            $file = $pack($version, $boots[$id] ?? '', $id, ['author' => 'Bob', 'provider' => "StoreTest$n\\V".str_replace('.', '', $version), 'autoload' => ["StoreTest$n\\" => 'src/']]);
            $zip = new ZipArchive;
            $zip->open($file);
            $name = 'src/V'.str_replace('.', '', $version).'.php';
            $zip->addFromString($name, str_replace('namespace StoreTest;', "namespace StoreTest$n;", $zip->getFromName($name)));
            $zip->close();
            $files[$id] = [$version, $file];
        }

        return $files;
    };
    $step = function (array $files, int $number) use ($app): array {
        foreach ([ExtensionRepository::class, Shelf::class, Work::class, Step::class] as $one) {
            $app->forgetInstance($one);
        }
        $answer = $app->make(Step::class)->several(Request::create('/', 'POST', ['step' => $number, 'extensions' => array_map(static fn (string $id, array $one): array => ['id' => $id, 'version' => $one[0]], array_keys($files), $files)]));

        return array_column($answer->getData(true)['ended'], 'why', 'id') + array_column($answer->getData(true)['ended'], 'after', 'id');
    };
    $back = function () use ($app): array {
        foreach ([ExtensionRepository::class, Shelf::class, Work::class, Step::class] as $one) {
            $app->forgetInstance($one);
        }

        return $app->make(Step::class)->back(Request::create('/', 'POST'))->getData(true);
    };
    $versions = static fn (): array => Extension::query()->where('identifier', 'like', 'storetest%')->orderBy('identifier')->pluck('version')->all();
    foreach ($some('2.0.0') as $id => [, $file]) {
        $app->make(ExtensionRepository::class)->flushDiscovery();
        $app->make(Pterodactyl\Contracts\Extensions\InstallsExtensions::class)->install($file, true, $id === 'storetest');
    }
    Artisan::call('p:extension:disable', ['id' => 'storetest-c']);
    $offers($files = $some('2.1.0', ['storetest-b' => 'throw new \RuntimeException("broken on purpose");']));
    $is('several at once, the bad one goes back', [$step($files, 1), $versions()], [['storetest-b' => 'returned', 'storetest' => '2.1.0', 'storetest-c' => '2.1.0'], ['2.1.0', '2.0.0', '2.1.0']]);
    $is('the one that was off stays off', (bool) Extension::query()->where('identifier', 'storetest-c')->value('enabled'), false);
    $gone = $back();
    $is('one press takes the step back', [$gone['left'] ?? null, count($gone['ended'] ?? []), $versions()], [0, 2, ['2.0.0', '2.0.0', '2.0.0']]);
    $is('and only once', $back()['ended'] ?? null, []);
    $offers($files = $some('2.2.0', ['storetest-b' => 'exit(1);']));
    $is('one that ends PHP takes nobody along', [$step($files, 2)['storetest-b'] ?? null, $versions()], ['returned', ['2.2.0', '2.0.0', '2.2.0']]);
    $offers($files = $some('2.3.0'));
    $files['storetest'][0] = '2.2.9';
    $is('what is on the list by now is not what the reader saw', [$step($files, 3)['storetest'] ?? null, $versions()], ['other', ['2.2.0', '2.3.0', '2.3.0']]);
    foreach (['storetest-b', 'storetest-c'] as $id) {
        $ask('remove', Request::create('/', 'POST'), $id, $app->make(RemovesExtensions::class));
    }
    $app->make(ExtensionRepository::class)->flushDiscovery();

    $is('it cannot remove itself', $ask('remove', Request::create('/', 'POST'), 'byteprint', $app->make(RemovesExtensions::class))['why'] ?? null, 'own');
    $is('removed', [$ask('remove', Request::create('/', 'POST'), 'storetest', $app->make(RemovesExtensions::class))['before'] ?? null, $version(), is_dir('/app/extensions/storetest'), Before::file('storetest')], ['2.2.0', null, false, null]);
} finally {
    foreach (['storetest', 'storetest-b', 'storetest-c'] as $id) {
        rescue(fn () => $app->make(RemovesExtensions::class)->remove($id), null, false);
        Before::forget($id);
    }
    foreach (['state', 'did', 'nightly'] as $n => $key) {
        $own->set($key, $was[$n]);
    }
    array_map(unlink(...), glob('/tmp/st*') ?: []);
}
$left = glob('/tmp/blx*') ?: [];
$is('nothing left in /tmp', $left, []);
echo "$right right, $wrong wrong\n";
exit($wrong === 0 ? 0 : 1);
