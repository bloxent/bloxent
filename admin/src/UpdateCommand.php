<?php

namespace Byteprint\Admin;

use Illuminate\Console\Command;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Process;
use Pterodactyl\Services\Extensions\ExtensionRepository;
use Throwable;

/** Brings what is newer in the list as one step, a few in one PHP: whoever brought something still has the old classes in its memory. */
class UpdateCommand extends Command
{
    protected $signature = 'byteprint:update {id?*} {--step= : The step these belong to}';

    protected $description = 'Update the extensions that have a newer version in the list, as the page Bloxent does.';

    public function handle(ExtensionRepository $extensions, Shelf $shelf, Work $work, Step $steps): int
    {
        // As another user, a new file would belong to somebody the panel cannot take it from again.
        if (function_exists('posix_geteuid') && posix_geteuid() !== fileowner($extensions->directory())) {
            $this->error('Run this as the user the folder of the extensions belongs to.');

            return self::FAILURE;
        }
        $ids = array_values((array) $this->argument('id'));
        $step = (int) $this->option('step');
        if ($ids === []) {
            $failed = array_filter((array) $extensions->settings('byteprint')->get('did'), static fn ($note): bool => is_array($note) && $note['what'] === 'night' && $note['result'] === 'failed');
            // What did not work once is left for somebody to look at, not tried again every night.
            $new = collect($shelf->newer())->reject(static fn (array $one): bool => collect($failed)->contains(static fn (array $note): bool => $note['id'] === $one['id'] && $note['after'] === $one['version']))->pluck('id');
            // The page itself last and alone: what runs here is its own code.
            [$own, $others] = $new->partition(static fn (string $id): bool => $id === 'byteprint');
            $bad = 0;
            $step = time();
            foreach ([...$others->chunk(Step::AT_A_TIME), $own] as $some) {
                if ($some->isEmpty()) {
                    continue;
                }
                $end = Process::path(base_path())->timeout(900)->run([PHP_BINARY, 'artisan', 'byteprint:update', ...$some->values()->all(), "--step=$step"]);
                $this->line(trim($end->output()));
                $bad += (int) ! $end->successful();
            }

            return $bad === 0 ? self::SUCCESS : self::FAILURE;
        }
        if ($step > 0) {
            return $this->together($shelf, $steps, $extensions, $ids, $step);
        }
        if (count($ids) > 1) {
            $bad = array_filter($ids, fn (string $id): bool => $this->call('byteprint:update', ['id' => [$id]]) !== self::SUCCESS);

            return $bad === [] ? self::SUCCESS : self::FAILURE;
        }
        $id = $ids[0];
        $one = collect($shelf->newer())->firstWhere('id', $id);
        if ($one === null) {
            $this->line("$id: nothing newer.");

            return self::SUCCESS;
        }
        $lock = Cache::lock('byteprint:work', 300);
        if (! $lock->get()) {
            $this->error("$id: another change is running.");

            return self::FAILURE;
        }
        $before = $extensions->discovered()->get($id)?->version;
        try {
            $work->take($one);
            $work->write('night', $id, $before, $one['version'], 'done', null);
            $this->line("$id: $before > {$one['version']}");

            return self::SUCCESS;
        } catch (Throwable $why) {
            $work->write('night', $id, $before, $one['version'], 'failed', null);
            $this->error("$id: {$why->getMessage()}");

            return self::FAILURE;
        } finally {
            $lock->release();
        }
    }

    /** @param list<string> $ids */
    private function together(Shelf $shelf, Step $steps, ExtensionRepository $extensions, array $ids, int $step): int
    {
        $new = array_values(array_filter($shelf->newer(), static fn (array $one): bool => in_array($one['id'], $ids, true)));
        $lock = Cache::lock('byteprint:work', 900);
        if (! $lock->get()) {
            $this->error('Another change is running.');

            return self::FAILURE;
        }
        try {
            $before = $extensions->discovered()->map(static fn ($one): string => $one->version)->all();
            $bad = 0;
            foreach ($steps->take(array_map(static fn (array $one): array => ['id' => $one['id'], 'version' => $one['version']], $new), $step, 'night', null) as $one) {
                isset($one['why']) ? $this->error("{$one['id']}: ".($one['detail'] ?? $one['why'])) : $this->line("{$one['id']}: {$before[$one['id']]} > {$one['after']}");
                $bad += (int) isset($one['why']);
            }

            return $bad === 0 ? self::SUCCESS : self::FAILURE;
        } finally {
            $lock->release();
        }
    }
}
