<?php

namespace Byteprint\Admin;

use Illuminate\Filesystem\Filesystem;
use Symfony\Component\Finder\SplFileInfo;

/**
 * Lists a folder without the search of Symfony. The panel lists the language files of every extension for every page, hundreds of them,
 * to see whether one has changed. The answer is the same, it only comes sooner.
 */
class QuickFiles extends Filesystem
{
    public function __construct(private readonly Filesystem $files) {}

    /** @return list<SplFileInfo> */
    public function allFiles($directory, $hidden = false)
    {
        return $hidden ? $this->files->allFiles($directory, $hidden) : $this->within((string) $directory);
    }

    public function directories($directory, array|string|int $depth = 0)
    {
        return $this->files->directories($directory, $depth);
    }

    /** @return list<SplFileInfo> */
    private function within(string $directory, string $below = ''): array
    {
        $found = [];
        // Of an extension that is being replaced the folder can be gone since the panel saw it.
        foreach (@scandir($directory) ?: [] as $name) {
            if ($name[0] === '.') {
                continue;
            }
            $path = $directory.DIRECTORY_SEPARATOR.$name;
            $file = $below.$name;
            if (is_dir($path)) {
                array_push($found, ...$this->within($path, $file.DIRECTORY_SEPARATOR));
            } else {
                $found[] = new SplFileInfo($path, $below === '' ? '' : rtrim($below, DIRECTORY_SEPARATOR), $file);
            }
        }

        return $found;
    }
}
