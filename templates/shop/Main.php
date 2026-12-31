<?php

namespace Paymenter\Extensions\Others\__NAME__;

use App\Attributes\ExtensionMeta;
use App\Classes\Extension\Extension;
use App\Helpers\ExtensionHelper;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Lang;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\View;
use Livewire\Livewire;
use Paymenter\Extensions\Others\__NAME__\Livewire\Page;

#[ExtensionMeta(
    name: '__TITLE__',
    description: 'Say in one sentence what it does.',
    version: '0.1.0',
    author: 'You',
)]
class __NAME__ extends Extension
{
    private const string TABLES = 'extensions/Others/__NAME__/database/migrations';

    // What the owner of the shop can set, under Admin, Extensions.
    public function getConfig($values = []): array
    {
        return [
            ['name' => 'most', 'type' => 'number', 'label' => 'Notes for each customer', 'default' => 20, 'min_value' => 1, 'max_value' => 500, 'required' => true],
        ];
    }

    // Runs with every page as long as the extension is on. Keep it short: no questions to other servers here.
    public function boot(): void
    {
        View::addNamespace('__SMALL__', __DIR__.'/resources/views');
        Lang::addNamespace('__SMALL__', __DIR__.'/lang');
        Livewire::component('__SMALL__.page', Page::class);
        Page::$most = max(1, (int) ($this->config('most') ?: 20));

        Route::middleware(['web', 'auth'])->get('/account/__PATH__', Page::class)->name('__SMALL__.page');
        // A line in the menu of the customer. An event like this must never answer false: that would stop all others.
        Event::listen('navigation.account', fn (): array => ['name' => __('__SMALL__::t.title'), 'route' => '__SMALL__.page', 'icon' => 'ri-sticky-note', 'priority' => 80]);
    }

    public function installed(): void
    {
        ExtensionHelper::runMigrations(self::TABLES);
    }

    // After an update. $old is the version from before.
    public function upgraded($old = null): void
    {
        ExtensionHelper::runMigrations(self::TABLES);
    }

    // When it is removed: leave nothing behind.
    public function uninstalled(): void
    {
        ExtensionHelper::rollbackMigrations(self::TABLES);
    }
}
