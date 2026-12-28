<?php

namespace __SPACE__;

use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Support\Facades\DB;
use Pterodactyl\Models\Server;

/** Notes on a server. The panel has checked that this person may see the server; what they may do here is asked each time. */
class NotesController
{
    public function index(Request $request, Server $server): JsonResponse
    {
        abort_unless($request->user()->can('ext.__ID__.view', $server), 403);

        return response()->json([
            'notes' => DB::table('__TABLE__')->where('server_id', $server->id)->orderByDesc('id')->limit(100)->get(['id', 'text', 'created_at']),
            'edit' => $request->user()->can('ext.__ID__.edit', $server),
        ]);
    }

    public function store(Request $request, Server $server): JsonResponse
    {
        abort_unless($request->user()->can('ext.__ID__.edit', $server), 403);
        $values = $request->validate(['text' => ['required', 'string', 'max:500']]);
        $id = DB::table('__TABLE__')->insertGetId(['server_id' => $server->id, 'text' => $values['text'], 'created_at' => now()]);

        return response()->json(['id' => $id], 201);
    }

    public function destroy(Request $request, Server $server, int $note): Response
    {
        abort_unless($request->user()->can('ext.__ID__.edit', $server), 403);
        // Always with the server, or somebody could delete the notes of another one.
        abort_if(DB::table('__TABLE__')->where('server_id', $server->id)->where('id', $note)->delete() === 0, 404);

        return response()->noContent();
    }
}
