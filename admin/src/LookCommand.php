<?php

namespace Byteprint\Admin;

use Illuminate\Console\Command;
use Pterodactyl\Models\Extension;
use Pterodactyl\Services\Extensions\ExtensionRepository;

/**
 * Whether extensions start. By the time this runs, the panel has started all of them. What this PHP met is what counts: the note in the
 * database is shared with every visitor, who may have written or cleared it with another version in memory.
 */
class LookCommand extends Command
{
    protected $signature = 'byteprint:look {id*} {--each : Say it of each, as JSON}';

    protected $description = 'Say whether an extension starts.';

    public function handle(ExtensionRepository $extensions): int
    {
        $ids = array_values((array) $this->argument('id'));
        $rows = Extension::query()->whereIn('identifier', $ids)->get()->keyBy('identifier');
        $on = $extensions->enabled();
        $wrong = [];
        foreach ($ids as $id) {
            $one = $rows->get($id);
            if ($one === null || ! $one->enabled || ! $on->has($id)) {
                $wrong[$id] = (string) ($one?->error ?? ($one?->enabled ? 'It does not start.' : 'It is not switched on.'));
            }
        }
        if ($this->option('each')) {
            $this->line((string) json_encode((object) array_map(static fn (string $why): string => mb_substr($why, 0, 600), $wrong), JSON_INVALID_UTF8_SUBSTITUTE));

            return self::SUCCESS;
        }
        foreach ($wrong as $why) {
            $this->line($why);
        }

        return $wrong === [] ? self::SUCCESS : self::FAILURE;
    }
}
