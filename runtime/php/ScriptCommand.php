<?php

namespace Byteprint\Runtime\__NS__;

use Illuminate\Console\Command;

/** Runs a script of Console.yml. In it, $this is the command and $bloxent the library. */
abstract class ScriptCommand extends Command
{
    public function handle(Library $bloxent): int
    {
        $blueprint = $byteprint = $bloxent;
        $answer = require dirname(__DIR__).'/console/'.static::SCRIPT;

        // A script that returns nothing answers 1, which would mean that it failed.
        return $answer === false ? self::FAILURE : self::SUCCESS;
    }
}
