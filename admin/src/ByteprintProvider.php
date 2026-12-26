<?php

namespace Byteprint\Admin;

use Illuminate\Console\Scheduling\Schedule;
use Pterodactyl\Extensions\ExtensionProvider;
use Pterodactyl\Http\ViewComposers\AssetComposer;

class ByteprintProvider extends ExtensionProvider
{
    public function register(): void
    {
        Guard::watch($this->app);
        Bridge::build();
        Quick::keep($this->app);
        $this->app->scoped(AssetComposer::class, PageData::class);
    }

    public function boot(): void
    {
        $this->registerCommands([NoteCommand::class, LookCommand::class, UpdateCommand::class]);
        $this->registerApiRoutes();
        $this->registerSchedule(static function (Schedule $schedule): void {
            $schedule->call(Dates::settle(...))->name('byteprint:dates')->everyTenMinutes();
            // Only when an administrator switched it on.
            $schedule->command('byteprint:update')->dailyAt('04:20')->when(Shelf::nightly(...))->withoutOverlapping()->runInBackground();
        });
    }
}
