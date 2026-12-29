<?php

namespace Byteprint\Admin;

use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Cache;
use Pterodactyl\Contracts\Extensions\InstallsExtensions;
use Pterodactyl\Models\Extension;
use Pterodactyl\Services\Extensions\ExtensionManifest;
use Pterodactyl\Services\Extensions\ExtensionRepository;
use Throwable;

/**
 * Several updates as one step. All of them come and are checked first, and what they replace is kept. Then they go in, and one fresh PHP looks at
 * all of them together. What does not start goes back to the version before, the others stay. One press takes the whole step back.
 */
class Step
{
    /** So many in one request, so that no web server gives up on it. A longer step takes several of them. */
    public const int AT_A_TIME = 8;

    public function __construct(
        private readonly ExtensionRepository $extensions,
        private readonly InstallsExtensions $installer,
        private readonly Shelf $shelf,
        private readonly Work $work,
    ) {}

    /** The newest versions of some extensions, as the reader saw them. */
    public function several(Request $request): JsonResponse
    {
        $said = $request->validate(['step' => 'required|integer|min:1', 'extensions' => 'required|array|min:1|max:'.self::AT_A_TIME, 'extensions.*.id' => 'required|string|max:64', 'extensions.*.version' => 'required|string|max:60']);

        return $this->locked(fn (): array => ['ended' => $this->take($said['extensions'], (int) $said['step'], 'get', $request->user()?->username)]);
    }

    /** A part of the last step goes back. The page asks again until nothing is left of it. */
    public function back(Request $request): JsonResponse
    {
        return $this->locked(function () use ($request): array {
            $open = self::open($this->extensions);
            // The page itself goes last and alone, for this is its own code.
            $some = array_slice(array_keys(array_diff_key($open, ['byteprint' => 0])) ?: array_keys($open), 0, self::AT_A_TIME);
            $ready = $files = $ended = [];
            try {
                foreach ($some as $id) {
                    $source = (string) Before::file($id);
                    // What gets installed is the copy, and keeping the version of now replaces that one.
                    $files[$id] = [(string) tempnam(sys_get_temp_dir(), 'blx'), $source];
                    try {
                        copy($source, $files[$id][0]);
                        $ready[$id] = [$files[$id][0], $this->work->read($files[$id][0])];
                    } catch (Throwable $why) {
                        $ended[$id] = $this->refused($id, $why);
                    }
                }
                $ended += $this->put($ready, null, true);
                foreach (array_filter($ended, static fn (array $one): bool => isset($one['why'])) as $id => $_) {
                    // Nothing was changed, so the way back stays the one it was.
                    Before::forget($id);
                    copy(...$files[$id]);
                }
            } finally {
                array_map(static fn (array $file): bool => @unlink($file[0]), $files);
            }
            foreach ($ended as $id => $one) {
                $this->work->write('back', $id, $open[$id]['after'], $open[$id]['before'], isset($one['why']) ? 'failed' : 'done', $request->user()?->username);
            }
            // One that does not go back is not asked for again.
            self::settle($some);

            return ['ended' => array_values($ended), 'left' => count(self::open($this->extensions))];
        });
    }

    /**
     * What the last step brought and what is still as it left it.
     *
     * @return array<string, array{before: string, after: string}>
     */
    public static function open(ExtensionRepository $extensions): array
    {
        $kept = Before::all();
        $here = $extensions->discovered();

        return array_filter(Before::step()['items'], static fn (array $one, string $id): bool => $here->get($id)?->version === $one['after'] && ($kept[$id]['version'] ?? null) === $one['before'], ARRAY_FILTER_USE_BOTH);
    }

    /**
     * @param  list<array{id: string, version: string}>  $wanted
     * @return list<array<string, mixed>> how each of them ended
     */
    public function take(array $wanted, int $step, string $what, ?string $who): array
    {
        $ready = $ended = $alone = $files = [];
        try {
            foreach ($wanted as ['id' => $id, 'version' => $version]) {
                try {
                    $one = $this->shelf->entry($id) ?? throw new Refused($this->shelf->read()['why'] === 'away' ? 'away' : 'gone');
                    if ($one['version'] !== $version) {
                        throw new Refused('other');
                    }
                    $files[] = $file = $this->shelf->package($one);
                    $new = $this->work->read($file);
                    if ($new->id !== $id || $new->version !== $version) {
                        throw new Refused('checksum');
                    }
                    $this->work->sameAuthor($new, false);
                    // One that brings others along takes the way that knows how.
                    if (array_diff(array_keys($new->dependencies()), $this->extensions->discovered()->keys()->all()) === []) {
                        $ready[$id] = [$file, $new];
                    } else {
                        $alone[$id] = $one;
                    }
                } catch (Throwable $why) {
                    $ended[$id] = $this->refused($id, $why);
                }
            }
            $before = $this->extensions->discovered()->map(static fn (ExtensionManifest $one): string => $one->version)->all();
            $ended += $this->put($ready, $step);
            foreach ($alone as $id => $one) {
                try {
                    self::note($step, $id, $before[$id] ?? null, $one['version']);
                    $ended[$id] = $this->work->take($one);
                } catch (Throwable $why) {
                    $ended[$id] = $this->refused($id, $why);
                }
            }
        } finally {
            array_map(static fn (string $file): bool => @unlink($file), $files);
        }
        // What failed is written last: the night looks there for what it need not try again.
        uasort($ended, static fn (array $a, array $b): int => (int) isset($a['why']) <=> (int) isset($b['why']));
        $versions = array_column($wanted, 'version', 'id');
        foreach ($ended as $id => $one) {
            $this->work->write($what, $id, $before[$id] ?? null, $versions[$id], isset($one['why']) ? 'failed' : 'done', $who);
        }

        return array_values($ended);
    }

    /**
     * @param  array<string, array{0: string, 1: ExtensionManifest}>  $ready
     * @return array<string, array<string, mixed>>
     */
    private function put(array $ready, ?int $step, bool $back = false): array
    {
        $here = $this->extensions->discovered();
        $rows = Extension::query()->whereIn('identifier', array_keys($ready))->get()->keyBy('identifier');
        $ended = $kept = $in = $alone = [];
        foreach ($this->sorted($ready, $back) as $id => [$file, $new]) {
            $row = $rows->get($id);
            $old = $here->get($id);
            if ($step !== null) {
                self::note($step, $id, $old?->version, $new->version);
            }
            // The page itself, one that is new, and one with a note about an old fault: each takes the careful way, with a look of its own.
            if ($id === 'byteprint' || $old === null || $row === null || $row->error !== null) {
                $alone[] = $id;

                continue;
            }
            try {
                $kept[$id] = Before::keep($id, $old->version, $old->directory);
            } catch (Throwable $why) {
                $ended[$id] = $this->refused($id, $why);

                continue;
            }
            $in[] = $id;
        }
        $went = [];
        foreach ($in as $id) {
            [$file, $new] = $ready[$id];
            try {
                $this->installer->install($file, (bool) $rows[$id]->enabled, true);
                Before::print($id, $this->extensions->directory()."/$id");
                $went[] = $id;
                $ended[$id] = ['id' => $id, 'name' => $new->name, 'theme' => $new->isTheme(), 'before' => $here[$id]->version, 'after' => $new->version, 'trouble' => null];
            } catch (Throwable $why) {
                // The panel has put its files back. By itself it says the same, or it only had to wait for another one.
                $alone[] = $id;
            }
        }

        $bad = $went === [] ? [] : $this->work->troubles(array_values(array_filter($went, static fn (string $id): bool => (bool) $rows[$id]->enabled)));
        // Which one it was is not to be seen when PHP itself ends. Then all of them go back, and in again one by one.
        $return = $bad === null ? $went : array_keys($bad);
        foreach ($went as $id) {
            if (! in_array($id, $return, true) && array_intersect(array_keys($ready[$id][1]->dependencies()), $return) !== []) {
                $return[] = $id;
            }
        }
        foreach (array_reverse(array_values(array_intersect($went, $return))) as $id) {
            try {
                $this->installer->install($kept[$id], (bool) $rows[$id]->enabled, true);
                Before::print($id, $this->extensions->directory()."/$id");
                $alone[] = $id;
            } catch (Throwable $why) {
                $ended[$id] = $this->refused($id, new Refused('failed', $why->getMessage()));
            }
        }
        foreach (array_keys($this->sorted(array_intersect_key($ready, array_flip($alone)), $back)) as $id) {
            try {
                $ended[$id] = $this->work->install(...$ready[$id]);
            } catch (Throwable $why) {
                $ended[$id] = $this->refused($id, $why);
            }
        }

        return $ended;
    }

    /** What is needed first. On the way back last. */
    private function sorted(array $ready, bool $back): array
    {
        $sorted = [];
        while ($ready !== []) {
            $free = array_filter($ready, static fn (array $one): bool => array_intersect_key($one[1]->dependencies(), $ready) === []) ?: $ready;
            $sorted += $free;
            $ready = array_diff_key($ready, $free);
        }

        return $back ? array_reverse($sorted, true) : $sorted;
    }

    /** @return array<string, mixed> */
    private function refused(string $id, Throwable $why): array
    {
        $why = $why instanceof Refused ? $why : new Refused('failed', $why->getMessage());

        return [...$why->more, 'id' => $id, 'why' => $why->why, 'detail' => $why->detail];
    }

    /** Written down before the change, so that one that is cut off can go back too. */
    private static function note(int $step, string $id, ?string $before, string $after): void
    {
        $last = Before::step();
        $items = $last['step'] === $step ? $last['items'] : [];
        if ($before !== null) {
            $items[$id] = ['before' => $before, 'after' => $after];
        }
        Before::step(['step' => $step, 'time' => time(), 'items' => $items]);
    }

    /** @param list<string> $ids */
    private static function settle(array $ids): void
    {
        $last = Before::step();
        Before::step(['items' => array_diff_key($last['items'], array_flip($ids))] + $last);
    }

    /** @param callable(): array<string, mixed> $do */
    private function locked(callable $do): JsonResponse
    {
        $lock = Cache::lock('byteprint:work', 600);
        if (! $lock->get()) {
            return new JsonResponse(['why' => 'busy', 'detail' => null], 422);
        }
        // Somebody who closes the page does not cut it off half way.
        ignore_user_abort(true);
        set_time_limit(0);
        try {
            return new JsonResponse($do());
        } finally {
            $lock->release();
        }
    }
}
