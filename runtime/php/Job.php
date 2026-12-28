<?php

namespace Byteprint\Runtime\__NS__;

use Illuminate\Support\Str;
use Pterodactyl\Services\Extensions\ExtensionJobProgress;

/** One running job, from $byteprint->job(). */
final class Job
{
    /** @param array<string, mixed> $report What everybody is told, see docs/shared.md. */
    public function __construct(public array $report)
    {
    }

    /** Give this to your queued job and take it up there again with $byteprint->findJob(). */
    public function id(): string
    {
        return $this->report['job'];
    }

    /** How far it is, from 0 to 100, or null when nobody can say. Call it as often as you like: it tells the others once in two seconds. */
    public function progress(?int $percent, string $text = ''): void
    {
        if ($this->report['state'] !== 'running') {
            return;
        }
        $told = $this->report['updated'];
        $this->report['progress'] = $percent === null ? null : max((int) $this->report['progress'], min(100, $percent));
        $this->report['text'] = Str::limit($text, 300, '');
        // Also when the clock was set back.
        if (abs(time() - $told) >= 2) {
            $this->tell();
        }
    }

    /** Whether a person asked to stop it. Look at a place where stopping leaves nothing half done, clean up, and call stopped(). */
    public function cancelled(): bool
    {
        return Jobs::asked($this->id());
    }

    public function done(string $text = ''): void
    {
        $this->end('done', $text);
    }

    public function failed(string $text): void
    {
        $this->end('failed', $text);
    }

    public function stopped(string $text = ''): void
    {
        $this->end('cancelled', $text);
    }

    private function end(string $state, string $text): void
    {
        if ($this->report['state'] !== 'running') {
            return;
        }
        $this->report['state'] = $state;
        $this->report['text'] = Str::limit($text, 300, '');
        $this->report['progress'] = $state === 'done' ? 100 : $this->report['progress'];
        $this->tell();
    }

    private function tell(): void
    {
        $this->report['updated'] = time();
        Jobs::keep($this->report);
        $state = ['running' => 'running', 'done' => 'completed'][$this->report['state']] ?? 'failed';
        if ($this->report['user'] !== null) {
            rescue(fn () => app(ExtensionJobProgress::class)->update('__ID__', $this->id(), (int) $this->report['progress'], $this->report['text'], $state), report: false);
        }
    }
}
