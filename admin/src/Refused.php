<?php

namespace Byteprint\Admin;

use RuntimeException;

/** Why something was not done: a word the page has a sentence for in every language, and what the panel or PHP said about it. */
class Refused extends RuntimeException
{
    public function __construct(public readonly string $why, public readonly ?string $detail = null, public readonly array $more = [])
    {
        parent::__construct($detail ?? $why);
    }
}
