<?php

namespace Byteprint\Admin;

use Illuminate\Contracts\Cache\Repository;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Http;
use Pterodactyl\Services\Extensions\ExtensionRepository;
use Throwable;

/**
 * The extension list blx uses. The panel asks for it at most every six hours, and only when an administrator opens the page or wants updates at night; a picture once a week.
 * Kept in files, because pictures have no place in the memory of a cache server.
 */
class Shelf
{
    public const int PICTURE = 1048576;

    private const string LIST = 'https://raw.githubusercontent.com/bloxent/list/main/extensions.json';

    private const int LARGEST = 2097152;

    private const int PACKAGE = 52428800;

    public function __construct(private readonly ExtensionRepository $extensions) {}

    /** @return array{at: ?int, why: ?string, kits: list<array<string, mixed>>, extensions: list<array<string, mixed>>} */
    public function read(bool $fresh = false): array
    {
        $address = $this->address();
        if ($address === null) {
            return ['at' => null, 'why' => 'local', 'kits' => [], 'extensions' => []];
        }
        $key = 'byteprint:list-2:'.sha1($address);
        $kept = $this->keep()->get($key);
        if (is_array($kept) && $kept['at'] > time() - ($fresh ? 30 : 21600)) {
            return $kept;
        }
        $failed = $key.':failed';
        if (! $this->keep()->has($failed)) {
            $list = json_decode((string) $this->fetch($address, self::LARGEST, again: 2), true);
            if (is_array($list) && ($list['format'] ?? null) === 1 && is_array($list['extensions'] ?? null)) {
                $new = ['at' => time(), 'why' => null, 'kits' => $this->kits($list['kits'] ?? []), 'extensions' => $this->entries([...$list['extensions'], ...$this->own($list['byteprint'] ?? null)], $address)];
                $this->keep()->put($key, $new, 2592000);

                return $new;
            }
            // Not asked again on every look.
            $this->keep()->put($failed, true, 120);
        }

        // An older answer is better than none.
        return is_array($kept) ? $kept : ['at' => null, 'why' => 'away', 'kits' => [], 'extensions' => []];
    }

    /** @return array<string, mixed>|null */
    public function entry(string $id): ?array
    {
        return collect($this->read()['extensions'])->firstWhere('id', $id);
    }

    /** @return list<array<string, mixed>> what is installed here and newer in the list */
    public function newer(): array
    {
        $here = $this->extensions->discovered();

        return array_values(array_filter($this->read()['extensions'], static fn (array $one): bool => $one['file'] !== null && $here->has($one['id']) && version_compare($one['version'], $here->get($one['id'])->version, '>')));
    }

    /** Brings the package into a file of its own, with exactly the content the list names. Whoever asks deletes the file. */
    public function package(array $one): string
    {
        if (($one['file'] ?? null) === null) {
            throw new Refused('gone');
        }
        $bytes = $this->fetch($one['file'], self::PACKAGE, 60, 3) ?? throw new Refused('away');
        if (! hash_equals($one['sha256'], hash('sha256', $bytes))) {
            throw new Refused('checksum');
        }
        $file = tempnam(sys_get_temp_dir(), 'blx');
        if ($file === false || file_put_contents($file, $bytes) !== strlen($bytes)) {
            throw new Refused('failed', 'Cannot write into '.sys_get_temp_dir().'.');
        }

        return $file;
    }

    public static function nightly(): bool
    {
        return (bool) app(ExtensionRepository::class)->settings('byteprint')->get('nightly');
    }

    public function picture(string $id, string $name): ?string
    {
        $entry = collect($this->read()['extensions'])->firstWhere('id', $id);
        $icon = $entry['icon'] ?? null;
        if ($icon === null) {
            return null;
        }
        // The other pictures lie beside the icon. A project keeps its icon as PNG, whatever the list says.
        $address = preg_replace('~/[^/]+$~D', $name === 'icon' ? '/icon.png' : "/$name.webp", $icon);
        $key = 'byteprint:picture:'.sha1($address);
        $kept = $this->keep()->get($key);
        if (is_string($kept)) {
            return $kept === '' ? null : base64_decode($kept);
        }
        $bytes = $this->fetch($address, self::PICTURE) ?? ($name === 'icon' && $address !== $icon ? $this->fetch($icon, self::PICTURE) : null);
        $this->keep()->put($key, $bytes === null ? '' : base64_encode($bytes), $bytes === null ? 3600 : 604800);

        return $bytes;
    }

    private function keep(): Repository
    {
        return Cache::store('file');
    }

    /** Null when the list is a file on the machine: the panel does not read files of the machine for this page. */
    private function address(): ?string
    {
        $said = $this->extensions->settings('byteprint')->get('state')['list'] ?? null;
        if (! is_string($said) || $said === '') {
            return self::LIST;
        }

        // An older byp noted the list at our old name.
        if ($said === 'https://raw.githubusercontent.com/byteprinthq/list/main/list.json') {
            return self::LIST;
        }

        return str_starts_with($said, 'https://') ? $said : null;
    }

    /** @param int $again how often a server that is busy for a moment is asked once more, as long as the time for an answer is not over */
    private function fetch(string $address, int $most, int $seconds = 10, int $again = 0): ?string
    {
        try {
            $last = microtime(true) + $seconds;
            do {
                $answer = Http::timeout((int) max(1, min(max(8, $seconds - 2), ceil($last - microtime(true)))))->connectTimeout(4)->withOptions(['stream' => true, 'allow_redirects' => ['max' => 3, 'protocols' => ['https']]])->get($address);
                $busy = in_array($answer->status(), [408, 429, 500, 502, 503, 504], true);
            } while ($busy && $again-- > 0 && microtime(true) + 3 < $last && sleep(1) === 0);
            if (! $answer->successful()) {
                return null;
            }
            $body = $answer->toPsrResponse()->getBody();
            $bytes = '';
            $end = microtime(true) + $seconds;
            while (! $body->eof()) {
                $bytes .= $body->read(65536);
                if (strlen($bytes) > $most || microtime(true) > $end) {
                    return null;
                }
            }

            return $bytes;
        } catch (Throwable) {
            return null;
        }
    }

    /** @return list<array<string, mixed>> the newest version of each that was not withdrawn, only what the page shows */
    private function entries(array $all, string $list): array
    {
        $found = [];
        foreach ($all as $one) {
            if (! is_array($one) || ! is_string($one['id'] ?? null) || ! preg_match('/^[a-z0-9-]{1,64}$/D', $one['id']) || ! is_string($one['version'] ?? null) || is_string($one['withdrawn'] ?? null)) {
                continue;
            }
            if (isset($found[$one['id']]) && version_compare($found[$one['id']]['version'], $one['version'], '>=')) {
                continue;
            }
            $text = fn (string $key, int $most): ?string => is_string($one[$key] ?? null) ? mb_substr($one[$key], 0, $most) : null;
            $source = $text('source', 300);
            $sum = strtolower($text('sha256', 80) ?? '');
            $found[$one['id']] = [
                'id' => $one['id'], 'version' => mb_substr($one['version'], 0, 40), 'name' => $text('name', 80) ?? $one['id'], 'description' => $text('description', 400),
                'theme' => ($one['type'] ?? null) === 'theme', 'author' => $text('author', 80), 'date' => $text('date', 10), 'time' => is_int($one['time'] ?? null) ? $one['time'] : null, 'notes' => $text('notes', 4000),
                'keywords' => array_slice(array_values(array_filter((array) ($one['keywords'] ?? []), is_string(...))), 0, 20),
                'source' => $source !== null && str_starts_with($source, 'https://') ? $source : null,
                'icon' => $this->near($one['icon'] ?? null, $list, 'raw.githubusercontent.com'),
                'file' => preg_match('/^[0-9a-f]{64}$/D', $sum) === 1 ? $this->near($one['file'] ?? null, $list, 'github.com') : null, 'sha256' => $sum,
            ];
        }
        ksort($found);

        return array_values($found);
    }

    /** This page itself, which the list names apart from the others: nobody installs it from the list by name. */
    private function own(mixed $one): array
    {
        return is_array($one) ? [['id' => 'byteprint', 'name' => 'Bloxent', 'source' => 'https://github.com/bloxent/bloxent', ...$one, 'id' => 'byteprint']] : [];
    }

    /** Only from where the list itself is, or from GitHub: a list must not send the panel to other machines. */
    private function near(mixed $what, string $list, string $github): ?string
    {
        if (! is_string($what) || $what === '' || strlen($what) > 400) {
            return null;
        }
        if (! str_contains($what, '://')) {
            $what = preg_match('~^[\w./+-]+$~D', $what) && ! str_contains($what, '..') ? preg_replace('~/[^/]*$~D', '/', $list).ltrim($what, '/') : '';
        }
        $host = parse_url($what, PHP_URL_HOST);

        return str_starts_with($what, 'https://') && ($host === $github || $host === parse_url($list, PHP_URL_HOST)) ? $what : null;
    }

    /** @return list<array<string, mixed>> */
    private function kits(mixed $all): array
    {
        $kits = [];
        foreach (is_array($all) ? $all : [] as $kit) {
            if (is_array($kit) && is_string($kit['id'] ?? null) && preg_match('/^[a-z0-9-]{1,64}$/D', $kit['id']) && is_array($kit['extensions'] ?? null)) {
                $kits[] = ['id' => $kit['id'], 'name' => mb_substr((string) ($kit['name'] ?? $kit['id']), 0, 80), 'extensions' => array_values(array_filter($kit['extensions'], is_string(...)))];
            }
        }

        return $kits;
    }
}
