# Work that others see

A backup, a move of folders, an update of a game: work that takes a while should be seen by everybody it concerns. The person at the panel wants
to know how far it is. Another extension must not change the same files at the same time.

There is one way for both. It has three events of Laravel and needs nothing but the panel: an extension that uses it also runs on a panel
without Bloxent. Then the extensions still ask each other, and only the overview under Admin, Bloxent, Health is missing.

## With conf.yml

`$bloxent` does all of it.

```php
$job = $bloxent->job('Clean the world', $server, $request->user(), cancel: true);
if ($job === null) {
    $who = $bloxent->working($server)[0]['title'] ?? 'Something else';
    abort(409, "$who is at work on this server.");
}
CleanWorld::dispatch($job->id());

return response()->json(['job' => $job->id()], 202);
```

And in the queued job:

```php
public function handle(Library $bloxent): void
{
    $job = $bloxent->findJob($this->id);
    if ($job === null) {
        return;
    }
    foreach ($this->parts() as $n => $part) {
        if ($job->cancelled()) {
            $job->stopped();

            return;
        }
        $this->clean($part);
        $job->progress($n * 10, "Part $n of 10");
    }
    $job->done();
}

public function failed(): void
{
    app(Library::class)->findJob($this->id)?->failed('It did not work.');
}
```

| | |
|---|---|
| `job($title, $server, $user, alone, cancel, quiet)` | Starts one. `null` when somebody else is at work on that server. Two that start in the same moment never both get one |
| `alone: false` | The job disturbs nobody and waits for nobody, reading a list for example |
| `cancel: true` | People may stop it. You have to look at `cancelled()` for that, at places where stopping leaves nothing half done |
| `quiet: 900` | After so many seconds without a word it counts as dead and blocks nobody any longer. Say more when one step takes longer |
| `progress($percent, $text)` | As often as you like. The others are told once in two seconds |
| `working($server)` | Only looking, without starting anything |

When there is a person behind it, the page can follow it with the panel's own hook: `useExtensionJobProgress(id)`.

Whoever starts it, the owner of the server and administrators may stop it.

## With your own code

These are the three events. Their names are from when Bloxent was called Byteprint, and extensions of that time use them too. They stay as they are; new things only ever come as new keys, so leave out what you do not know.

### byteprint.working

Asks who works at a server right now. Whoever wants to start something asks, whoever works answers.

```php
use Illuminate\Support\Facades\Event;
use Pterodactyl\Models\Server;

// Answering, in boot() of your provider.
Event::listen('byteprint.working', function (Server $server, string $asker): array {
    return MyJob::runningAt($server) ? [['extension' => 'my-extension', 'title' => 'Clean the world', 'since' => $time, 'job' => $id]] : [];
});
```

| Key | |
|---|---|
| `extension` | Your identifier. Needed |
| `title` | A few words for people. They may be shown to everybody who may see the server, so no names of files or persons |
| `since` | A Unix time or `null` |
| `job` | Your own name for it or `null` |
| `from` | Only for Bloxent, which answers for the panel itself and for older extensions. What an extension says about itself counts more |

Asking is `Event::dispatch('byteprint.working', [$server, 'my-extension'])`. It gives a list with the answer of each listener; put them together. An empty
one means that nobody works there. Answer quickly and from your own database: do not ask Wings.

To ask and to start without somebody slipping in between, hold this lock for both:

```php
Cache::lock('byteprint:working:'.$server->uuid, 20)->block(10, function () { /* ask, and write down that you started */ });
```

### byteprint.job

Tells how a job stands: once at the start, now and then in between, and once at the end.

```php
Event::dispatch('byteprint.job', [[
    'format' => 1, 'extension' => 'my-extension', 'job' => $id, 'server' => $server->uuid, 'title' => 'Clean the world',
    'state' => 'running', 'progress' => 40, 'text' => 'Part 4 of 10', 'started' => $time, 'quiet' => 900,
]]);
```

| Key | |
|---|---|
| `extension`, `job`, `state` | Needed. The job has up to 64 letters, digits, `.`, `_`, `:` or `-`. The state is `running`, `done`, `failed` or `cancelled` |
| `server` | The uuid, or left out when it is not about one server |
| `title`, `text`, `progress` | What people read, and 0 to 100 or `null` |
| `alone` | `false` when others may work there at the same time |
| `cancel` | `true` when it listens to `byteprint.cancel` |
| `started`, `quiet` | When it began, and after how many seconds without a word it counts as dead: 60 to 86400 |

### byteprint.cancel

Asks to stop a job. The payload is `[string $extension, string $job, User $user]`. Answer `null` when it is not yours, `false` when this person may not, and
`true` when you will stop it. **Check the right yourself**: Bloxent only checked that this person may see the server.

## The address for pages

With Bloxent on the panel, `GET /api/client/servers/{server}/extensions/byteprint/working` answers everybody who may see that server with
`{"working": [{"extension", "title", "since", "job", "progress", "text", "cancel"}]}`, and `POST …/working/{extension}/{job}/cancel` asks to stop one.
Without Bloxent both are 404, so your page treats that as "nobody".
