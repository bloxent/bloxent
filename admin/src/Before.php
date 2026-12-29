<?php

namespace Byteprint\Admin;

use FilesystemIterator;
use RecursiveDirectoryIterator;
use RecursiveIteratorIterator;
use RuntimeException;
use ZipArchive;

/** One copy of each extension as it was before the page changed it: the way back without the machine. Only its files; its data stays in the database. */
class Before
{
    /** @return array<string, array{version: string, time: int, steps: list<string>}> */
    public static function all(): array
    {
        $all = [];
        foreach (glob(self::folder().'/*.zip') ?: [] as $file) {
            if (preg_match('/^([a-z][a-z0-9-]{0,63})@([\w.+-]{1,60})\.zip$/D', basename($file), $found) === 1) {
                $all[$found[1]] = ['version' => $found[2], 'time' => (int) filemtime($file), 'steps' => self::steps($file)];
            }
        }

        return $all;
    }

    public static function file(string $id): ?string
    {
        $version = self::all()[$id]['version'] ?? null;

        return $version === null ? null : self::folder()."/$id@$version.zip";
    }

    /** Packs the folder first and only then forgets the older copy. Links are left out: a package has none. */
    public static function keep(string $id, string $version, string $folder): string
    {
        $home = self::folder();
        if (! is_dir($home) && ! @mkdir($home, 0700, true) && ! is_dir($home)) {
            throw new RuntimeException("Cannot make the folder $home for the way back.");
        }
        $new = tempnam($home, '.new');
        $zip = new ZipArchive;
        if ($new === false || dirname($new) !== $home || $zip->open($new, ZipArchive::OVERWRITE) !== true) {
            throw new RuntimeException("Cannot write into $home for the way back.");
        }
        $root = strlen(rtrim($folder, '/\\')) + 1;
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder, FilesystemIterator::SKIP_DOTS)) as $file) {
            if ($file->isFile() && ! $file->isLink() && ! $zip->addFile($file->getPathname(), str_replace('\\', '/', substr($file->getPathname(), $root)))) {
                @unlink($new);

                throw new RuntimeException("Cannot copy {$file->getPathname()} for the way back.");
            }
        }
        if (! $zip->close()) {
            @unlink($new);

            throw new RuntimeException("Cannot write into $home for the way back. Is the disk full?");
        }
        $old = self::file($id);
        $file = "$home/$id@$version.zip";
        rename($new, $file);
        if ($old !== null && $old !== $file) {
            @unlink($old);
        }

        return $file;
    }

    /**
     * The last step of several changes, for the way back over all of them. With a value it is written down.
     *
     * @return array{step: int, time: int, items: array<string, array{before: string, after: string}>}
     */
    public static function step(?array $new = null): array
    {
        $file = self::folder().'/step.json';
        if ($new !== null) {
            if (is_dir(dirname($file)) || @mkdir(dirname($file), 0700, true) || is_dir(dirname($file))) {
                @file_put_contents("$file.new", (string) json_encode($new)) !== false && @rename("$file.new", $file);
            }

            return $new;
        }
        $last = is_file($file) ? json_decode((string) @file_get_contents($file), true) : null;
        $items = is_array($last['items'] ?? null) ? array_filter($last['items'], static fn (mixed $one, int|string $id): bool => is_string($id) && is_string($one['before'] ?? null) && is_string($one['after'] ?? null), ARRAY_FILTER_USE_BOTH) : [];

        return ['step' => (int) ($last['step'] ?? 0), 'time' => (int) ($last['time'] ?? 0), 'items' => $items];
    }

    public static function forget(string $id): void
    {
        if (($file = self::file($id)) !== null) {
            @unlink($file);
        }
    }

    /**
     * Writes down what the files look like now, the way blx counts them. So `blx doctor` knows a change from this page from one by hand.
     * Without a folder it forgets the extension.
     */
    public static function print(string $id, ?string $folder): void
    {
        $home = self::folder();
        $file = "$home/prints.json";
        $all = is_file($file) ? (array) json_decode((string) file_get_contents($file), true) : [];
        unset($all[$id]);
        if ($folder !== null) {
            $all[$id] = self::content($folder);
        }
        if (is_dir($home) || @mkdir($home, 0700, true) || is_dir($home)) {
            @file_put_contents("$file.new", json_encode((object) $all)) !== false && @rename("$file.new", $file);
        }
    }

    private static function content(string $folder): string
    {
        $root = strlen(rtrim($folder, '/\\')) + 1;
        $files = [];
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder, FilesystemIterator::SKIP_DOTS)) as $file) {
            $path = str_replace('\\', '/', substr($file->getPathname(), $root));
            if ($file->isFile() && ! $file->isLink() && ! in_array('node_modules', explode('/', $path), true)) {
                $files[$path] = $file->getPathname();
            }
        }
        ksort($files, SORT_STRING);
        $all = hash_init('sha256');
        foreach ($files as $path => $place) {
            hash_update($all, "$path\0".hash_file('sha256', $place, true));
        }

        return hash_final($all);
    }

    /** @return list<string> the steps of its database that this copy knows */
    private static function steps(string $file): array
    {
        $zip = new ZipArchive;
        if ($zip->open($file, ZipArchive::RDONLY) !== true) {
            return [];
        }
        $names = [];
        for ($n = 0; $n < $zip->numFiles; $n++) {
            if (preg_match('~^database/migrations/([^/]+)\.php$~D', (string) $zip->getNameIndex($n), $found) === 1) {
                $names[] = $found[1];
            }
        }
        $zip->close();

        return $names;
    }

    /** In Docker the folder var outlives a new version of the panel, storage/app does not. */
    private static function folder(): string
    {
        $var = base_path('var');

        return is_dir($var) && is_writable($var) ? "$var/byteprint-before" : storage_path('app/byteprint-before');
    }
}
