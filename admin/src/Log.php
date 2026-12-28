<?php

namespace Byteprint\Admin;

use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

/**
 * The panel's own log, newest first, for administrators. It only reads, only files of the folder of logs, and never sends a secret: what the
 * panel knows as one, and what looks like one, is taken out before anything leaves.
 */
class Log
{
    /** Read at once, from the end. */
    private const int PIECE = 262144;

    /** Looked through for one answer. Whoever searches further asks again. */
    private const int MOST = 4194304;

    /** How far the beginning of one endless entry is looked for. */
    private const int BACK = 67108864;

    private const int ROWS = 40;

    /** A longer one says no more about its cause. */
    private const int LONG = 12000;

    private const array LEVELS = ['error' => ['emergency', 'alert', 'critical', 'error'], 'warning' => ['emergency', 'alert', 'critical', 'error', 'warning']];

    private const string HEAD = '~^\[(\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d[^\]]{0,20})\] [\w.-]{1,40}\.([A-Z]{4,9}): ~m';

    public function __invoke(Request $request): JsonResponse
    {
        $said = static fn (string $key): string => is_scalar($value = $request->input($key)) ? (string) $value : '';
        $files = self::files();
        $name = $said('file') !== '' ? $said('file') : (collect($files)->first(static fn (array $one): bool => str_starts_with($one['name'], 'laravel'))['name'] ?? $files[0]['name'] ?? '');
        // Only a name of this very list is opened, so no path can lead anywhere else.
        $file = collect($files)->firstWhere('name', $name);
        if ($file === null) {
            return new JsonResponse(['files' => $files, 'file' => null, 'rows' => [], 'before' => null, 'gone' => $files !== []]);
        }
        $words = mb_substr(trim(mb_scrub($said('words'))), 0, 100);
        $end = $said('before') !== '' ? min(max(0, (int) $said('before')), $file['size']) : $file['size'];
        [$rows, $before] = self::read(storage_path('logs/'.$name), $end, $words, self::LEVELS[$said('level')] ?? null, $said('before') !== '');

        return new JsonResponse(['files' => $files, 'file' => $name, 'rows' => $rows, 'before' => $before, 'gone' => false], headers: ['Cache-Control' => 'no-store'], options: JSON_INVALID_UTF8_SUBSTITUTE);
    }

    /** @return list<array{name: string, size: int, time: int}> the newest first */
    public static function files(): array
    {
        $all = [];
        foreach (glob(storage_path('logs').'/*.log') ?: [] as $path) {
            // A link could show any file of the machine.
            if (is_file($path) && ! is_link($path) && is_readable($path) && preg_match('/^[\w.-]{1,120}$/D', basename($path)) === 1) {
                $all[] = ['name' => basename($path), 'size' => (int) filesize($path), 'time' => (int) filemtime($path)];
            }
        }
        usort($all, fn (array $a, array $b): int => [$b['time'], $b['name']] <=> [$a['time'], $a['name']]);

        return array_slice($all, 0, 60);
    }

    /**
     * @param list<string>|null $levels
     * @param bool $within whether the end is a place somebody named. Then it counts only where a line begins, or it could cut a secret in two.
     * @return array{0: list<array<string, mixed>>, 1: ?int} and where the next, older ones begin
     */
    public static function read(string $path, int $end, string $words, ?array $levels, bool $within = false): array
    {
        $rows = [];
        $looked = 0;
        $cleaner = new Cleaner(Cleaner::secrets());
        $log = fopen($path, 'rb');
        if ($log === false) {
            return [[], null];
        }
        try {
            if ($within && $end > 0) {
                [$end] = self::line($log, $end + 1);
            }
            if (! self::shaped($log, $end)) {
                return self::plain($log, $end, $words, $levels, $cleaner);
            }
            while ($end > 0 && $looked < self::MOST) {
                $from = max(0, $end - self::PIECE);
                fseek($log, $from);
                $text = (string) stream_get_contents($log, $end - $from);
                $parts = self::parts($text, $from === 0);
                if ($parts === []) {
                    // One entry longer than the piece. Its beginning says what it is about, so that is looked for.
                    [$from, $found] = self::beginning($log, $from);
                    $looked += $end - $from;
                    if (! $found) {
                        $end = $from;

                        continue;
                    }
                    fseek($log, $from);
                    $parts = self::parts((string) stream_get_contents($log, min(self::PIECE, $end - $from)), $from === 0) ?: [[0, null, null, '']];
                } else {
                    $looked += $end - $from;
                }
                foreach (array_reverse($parts) as [$at, $time, $level, $said]) {
                    $end = $from + $at;
                    if ($levels !== null && ! in_array($level, $levels, true)) {
                        continue;
                    }
                    if ($words !== '' && mb_stripos($said, $words) === false) {
                        continue;
                    }
                    try {
                        $said = $cleaner->clean(self::shortened(mb_scrub($said)));
                    } catch (Refused) {
                        // This one stays hidden, and the others are shown all the same.
                        if ($words === '') {
                            $rows[] = ['hidden' => true] + self::row($end, $time, $level, '');
                        }

                        continue;
                    }
                    // What was hidden is not found either, or the search would tell it letter by letter.
                    if ($words !== '' && mb_stripos($said, $words) === false) {
                        continue;
                    }
                    $rows[] = self::row($end, $time, $level, $said);
                    if (count($rows) >= self::ROWS) {
                        break 2;
                    }
                }
            }
        } finally {
            fclose($log);
        }

        return [$rows, $end > 0 ? $end : null];
    }

    /** Cut at the end of a line or a word, never in the middle: half a secret would not be known as one. */
    private static function shortened(string $said): string
    {
        if (strlen($said) <= self::LONG) {
            return $said;
        }
        $said = mb_strcut($said, 0, self::LONG);
        $end = strrpos($said, "\n") ?: strrpos($said, ' ');

        return $end === false ? '' : substr($said, 0, $end);
    }

    /** @return array<string, mixed> */
    private static function row(int $at, ?string $time, ?string $level, string $said): array
    {
        [$first, $rest] = explode("\n", ltrim($said, "\r\n"), 2) + [1 => ''];
        // What the panel adds for programs stands behind the sentence.
        if (preg_match('~^(\S.*?) (\{"\w+":.*)$~', rtrim($first), $parts) === 1) {
            [$first, $rest] = [$parts[1], $parts[2]."\n".$rest];
        }

        return ['at' => $at, 'time' => $time, 'level' => $level, 'text' => rtrim($first), 'more' => trim($rest)];
    }

    /** Where the entry that goes on at this place began, or how far it was looked for. @param resource $log @return array{0: int, 1: bool} */
    private static function beginning($log, int $at): array
    {
        for ($least = max(0, $at - self::BACK); $at > $least;) {
            $from = max(0, $at - self::PIECE);
            fseek($log, $from);
            // A little more than the piece: the head may lie across its end.
            if (preg_match_all(self::HEAD, (string) stream_get_contents($log, $at - $from + 200), $heads, PREG_OFFSET_CAPTURE) > 0) {
                return [$from + end($heads[0])[1], true];
            }
            $at = $from;
        }

        return [$at, $at === 0];
    }

    /** Where the line begins that ends at this place, or how far it was looked for. @param resource $log @return array{0: int, 1: bool} */
    private static function line($log, int $end): array
    {
        $at = $end - 1;
        for ($least = max(0, $at - self::MOST); $at > $least;) {
            $from = max(0, $at - self::PIECE);
            fseek($log, $from);
            $line = strrpos((string) stream_get_contents($log, $at - $from), "\n");
            if ($line !== false) {
                return [$from + $line + 1, true];
            }
            $at = $from;
        }

        return [$at, $at === 0];
    }

    /** Whether the file has entries with a time and a level, as those of the panel do. @param resource $log */
    private static function shaped($log, int $end): bool
    {
        foreach ([0, max(0, $end - self::PIECE)] as $at) {
            fseek($log, $at);
            if (preg_match(self::HEAD, (string) stream_get_contents($log, self::PIECE)) === 1) {
                return true;
            }
        }

        return false;
    }

    /**
     * Any other file, line by line. What people search for is shown with its line only.
     *
     * @param resource $log
     * @param list<string>|null $levels
     * @return array{0: list<array<string, mixed>>, 1: ?int}
     */
    private static function plain($log, int $end, string $words, ?array $levels, Cleaner $cleaner): array
    {
        if ($levels !== null) {
            return [[], null];
        }
        $rows = [];
        for ($looked = 0; $end > 0 && $looked < self::PIECE && count($rows) < self::ROWS;) {
            $was = $end;
            $from = max(0, $end - self::LONG);
            fseek($log, $from);
            $text = (string) stream_get_contents($log, $end - $from);
            if ($from > 0 && ($line = strpos($text, "\n")) !== false && $line + 1 < strlen($text)) {
                $from += $line + 1;
                $text = substr($text, $line + 1);
            } elseif ($from > 0) {
                // A line longer than that. Only its beginning is shown: from its middle nobody could tell what is a secret.
                [$from, $found] = self::line($log, $end);
                fseek($log, $from);
                $text = $found ? self::shortened((string) stream_get_contents($log, min(self::LONG + 1, $end - $from))) : '';
            }
            $end = $at = $from;
            $looked += max(self::LONG, $was - $from);
            // Cleaned as a whole first: a secret can go on in the next line.
            try {
                $clean = $cleaner->clean(mb_scrub($text));
            } catch (Refused) {
                if ($words === '') {
                    $rows[] = ['at' => "$at.0", 'time' => null, 'level' => null, 'text' => '', 'more' => '', 'hidden' => true];
                }

                continue;
            }
            $lines = array_values(array_filter(explode("\n", $clean), static fn (string $one): bool => trim($one) !== '' && ($words === '' || mb_stripos($one, $words) !== false)));
            foreach (array_reverse($lines, true) as $n => $one) {
                $rows[] = ['at' => "$at.$n", 'time' => null, 'level' => null, 'text' => rtrim($one), 'more' => ''];
            }
        }

        return [$rows, $end > 0 ? $end : null];
    }

    /** @return list<array{0: int, 1: ?string, 2: ?string, 3: string}> where each entry begins, its time, its level and its text */
    private static function parts(string $text, bool $whole): array
    {
        preg_match_all(self::HEAD, $text, $heads, PREG_OFFSET_CAPTURE | PREG_SET_ORDER);
        $parts = [];
        foreach ($heads as $n => $head) {
            $begin = $head[0][1] + strlen($head[0][0]);
            $parts[] = [$head[0][1], $head[1][0], strtolower($head[2][0]), substr($text, $begin, ($heads[$n + 1][0][1] ?? strlen($text)) - $begin)];
        }
        // At the very beginning, or in a file of another shape: what stands before the first entry, as it is.
        $first = $parts[0][0] ?? strlen($text);
        if ($whole && trim(substr($text, 0, $first)) !== '') {
            array_unshift($parts, [0, null, null, substr($text, 0, $first)]);
        }

        return $parts;
    }
}
