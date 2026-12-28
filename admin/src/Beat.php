<?php

namespace Byteprint\Admin;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Support\Facades\Cache;

/** The smallest job there is. When somebody opens Health it goes through the queue once and says whether a worker takes it, and how fast. */
class Beat implements ShouldQueue
{
    use Queueable;

    private const string KEY = 'byteprint:beat';

    public int $tries = 1;

    public function __construct(private readonly float $sent) {}

    public function handle(): void
    {
        Cache::put(self::KEY, ['sent' => $this->sent, 'done' => microtime(true)], 86400);
    }

    /**
     * Sends one when the last is older than a minute. One that nobody took yet is waited for, so a queue that stands is not filled with more.
     *
     * @return array{sent: float, done: ?float}
     */
    public static function send(): array
    {
        $last = Cache::get(self::KEY);
        $waits = is_array($last) && $last['done'] === null;
        // After an hour it was lost, with a queue that was emptied for example.
        if (is_array($last) && microtime(true) - $last['sent'] < ($waits ? 3600 : 60)) {
            return $last;
        }
        $new = ['sent' => microtime(true), 'done' => null];
        if (Cache::add(self::KEY.':sends', true, 10)) {
            Cache::put(self::KEY, $new, 86400);
            dispatch(new self($new['sent']));
        }

        return $new;
    }
}
