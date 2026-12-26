<?php

namespace Byteprint\Admin;

use Illuminate\Console\Command;
use Pterodactyl\Models\Extension;
use Pterodactyl\Services\Extensions\ExtensionRepository;

/**
 * Whether an extension starts. By the time this runs, the panel has started all of them. What this PHP met is what counts: the note in the
 * database is shared with every visitor, who may have written or cleared it with another version in memory.
 */
class LookCommand extends Command
{
    protected $signature = 'byteprint:look {id}';

    protected $description = 'Say whether an extension starts.';

    public function handle(ExtensionRepository $extensions): int
    {
        $one = Extension::query()->where('identifier', $this->argument('id'))->first();
        if ($one === null || ! $one->enabled || ! $extensions->enabled()->has($one->identifier)) {
            $this->line((string) ($one?->error ?? ($one?->enabled ? 'It does not start.' : 'It is not switched on.')));

            return self::FAILURE;
        }

        return self::SUCCESS;
    }
}
