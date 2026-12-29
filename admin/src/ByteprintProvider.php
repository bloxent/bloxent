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
        // Loaded now, with everything else, and not in the middle of a page: when this very extension is replaced, its folder is away for a moment.
        if (class_exists(QuickFiles::class) && class_exists(PageData::class)) {
            $this->app->scoped(AssetComposer::class, PageData::class);
        }
    }

    public function boot(): void
    {
        $this->registerCommands([NoteCommand::class, LookCommand::class, UpdateCommand::class]);
        $this->registerApiRoutes();
        Jobs::listen();
        $this->registerSchedule(static function (Schedule $schedule): void {
            $schedule->call(static function (): void {
                Health::tick();
                Dates::settle();
            })->name('byteprint:dates')->everyTenMinutes();
            // Only when an administrator switched it on.
            $schedule->command('byteprint:update')->dailyAt('04:20')->when(Shelf::nightly(...))->withoutOverlapping()->runInBackground();
        });
    }
}
