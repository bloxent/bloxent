<?php

use Byteprint\Admin\Health;
use Byteprint\Admin\Home;
use Byteprint\Admin\Log;
use Byteprint\Admin\SettingWords;
use Byteprint\Admin\Step;
use Byteprint\Admin\Work;
use Illuminate\Support\Facades\Route;

// /api/admin/extensions/byteprint: the panel lets only root administrators in.
Route::get('/notes', [Home::class, 'notes'])->name('notes');
Route::get('/list', [Home::class, 'shelf'])->name('list');
Route::get('/one/{id}', [Home::class, 'one'])->where('id', '[a-z0-9-]{1,64}')->name('one');
Route::get('/words/{id}', SettingWords::class)->where('id', '[a-z0-9-]{1,64}')->name('words');
Route::get('/icons', [Home::class, 'icons'])->name('icons');
// Only looking: nothing in these two changes anything.
Route::get('/health', Health::class)->name('health');
Route::get('/log', Log::class)->name('log');
Route::get('/picture/{id}/{name}', [Home::class, 'picture'])->where(['id' => '[a-z0-9-]{1,64}', 'name' => '[a-z0-9-]{1,40}'])->name('picture');

// What the page changes. The panel asks for the same rights as for its own page Extensions.
Route::post('/get/{id}', [Work::class, 'get'])->where('id', '[a-z0-9-]{1,64}')->name('get');
// Several updates as one step, and the way back over all of it.
Route::post('/several', [Step::class, 'several'])->name('several');
Route::post('/step/back', [Step::class, 'back'])->name('step-back');
Route::post('/file', [Work::class, 'bring'])->name('file');
Route::post('/back/{id}', [Work::class, 'back'])->where('id', '[a-z0-9-]{1,64}')->name('back');
Route::post('/remove/{id}', [Work::class, 'remove'])->where('id', '[a-z0-9-]{1,64}')->name('remove');
Route::post('/nightly', [Work::class, 'nightly'])->name('nightly');
