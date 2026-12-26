<?php

namespace Byteprint\Admin;

use Illuminate\Console\Command;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Process;
use Pterodactyl\Services\Extensions\ExtensionRepository;
use Throwable;

/** Brings what is newer in the list, one after another, each in a PHP of its own: the first one still has the old classes in its memory. */
class UpdateCommand extends Command
{
    protected $signature = 'byteprint:update {id?}';

    protected $description = 'Update the extensions that have a newer version in the list, as the page Byteprint does.';

    public function handle(ExtensionRepository $extensions, Shelf $shelf, Work $work): int
    {
        // As another user, a new file would belong to somebody the panel cannot take it from again.
        if (function_exists('posix_geteuid') && posix_geteuid() !== fileowner($extensions->directory())) {
            $this->error('Run this as the user the folder of the extensions belongs to.');

            return self::FAILURE;
        }
        $id = $this->argument('id');
        if ($id === null) {
            $bad = 0;
            $failed = array_filter((array) $extensions->settings('byteprint')->get('did'), static fn ($note): bool => is_array($note) && $note['what'] === 'night' && $note['result'] === 'failed');
            foreach ($shelf->newer() as $one) {
                // What did not work once is left for somebody to look at, not tried again every night.
                if (collect($failed)->contains(static fn (array $note): bool => $note['id'] === $one['id'] && $note['after'] === $one['version'])) {
                    continue;
                }
                $end = Process::path(base_path())->timeout(300)->run([PHP_BINARY, 'artisan', 'byteprint:update', $one['id']]);
                $this->line(trim($end->output()));
                $bad += (int) ! $end->successful();
            }

            return $bad === 0 ? self::SUCCESS : self::FAILURE;
        }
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
}
