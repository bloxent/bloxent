<?php

use __SPACE__\NotesController;
use Illuminate\Support\Facades\Route;

// /api/client/servers/{server}/extensions/__ID__/notes. The panel lets nobody in who may not see that server.
Route::get('/notes', [NotesController::class, 'index']);
Route::post('/notes', [NotesController::class, 'store']);
Route::delete('/notes/{note}', [NotesController::class, 'destroy'])->whereNumber('note');
