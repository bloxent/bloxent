<?php

use Byteprint\Admin\Jobs;
use Illuminate\Support\Facades\Route;

// /api/client/servers/{server}/extensions/byteprint: the panel lets nobody in who may not see that server.
Route::get('/working', [Jobs::class, 'show'])->name('working');
Route::post('/working/{extension}/{job}/cancel', [Jobs::class, 'cancel'])->where(['extension' => '[a-z][a-z0-9-]{0,63}', 'job' => '[\w.:-]{1,64}'])->name('cancel');
