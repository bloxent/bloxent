<?php

namespace Byteprint\Admin;

use Closure;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Process;
use Pterodactyl\Contracts\Extensions\InstallsExtensions;
use Pterodactyl\Contracts\Extensions\RemovesExtensions;
use Pterodactyl\Models\Extension;
use Pterodactyl\Services\Extensions\ExtensionManifest;
use Pterodactyl\Services\Extensions\ExtensionManifestValidator;
use Pterodactyl\Services\Extensions\ExtensionPackageLocator;
use Pterodactyl\Services\Extensions\ExtensionRepository;
use Symfony\Component\Process\PhpExecutableFinder;
use Throwable;

/**
 * Everything the page changes: get, update, bring a file, go back, remove. The panel's own installer does the work, so the panel's own checks
 * hold. On top of that: a download has to have the checksum the list names, the version before is kept, and after an update a fresh PHP looks
 * whether the extension starts. If it does not, the version before comes back by itself.
 */
class Work
{
    private const int LARGEST = 50 * 1024 * 1024;

    private const string ID = '/^[a-z][a-z0-9-]{0,63}$/D';

    public function __construct(
        private readonly ExtensionRepository $extensions,
        private readonly InstallsExtensions $installer,
        private readonly ExtensionPackageLocator $packages,
        private readonly ExtensionManifestValidator $validator,
        private readonly Shelf $shelf,
    ) {}

    /** The newest version of the list. The reader says which one they saw: something else is never installed in its place. */
    public function get(Request $request, string $id): JsonResponse
    {
        return $this->answer($request, 'get', $id, function () use ($request, $id): array {
            $one = $this->shelf->entry($id) ?? throw new Refused($this->shelf->read()['why'] === 'away' ? 'away' : 'gone');
            if ($request->filled('version') && $request->string('version')->value() !== $one['version']) {
                throw new Refused('other');
            }

            return $this->take($one, agreed: $request->boolean('author'));
        });
    }

    /** A file from the computer of the reader. With "look" it only says what is in it. */
    public function bring(Request $request): JsonResponse
    {
        $file = $request->file('package');
        if ($file === null || is_array($file) || ! $file->isValid()) {
            return $this->refusal(new Refused('upload', $file !== null && ! is_array($file) ? $file->getErrorMessage() : null));
        }
        $path = $file->getRealPath();
        if ($path === false || filesize($path) > self::LARGEST) {
            return $this->refusal(new Refused('large'));
        }
        if ($request->boolean('look')) {
            try {
                return new JsonResponse($this->look($path));
            } catch (Throwable $why) {
                return $this->refusal(new Refused('file', $why->getMessage()));
            }
        }

        return $this->answer($request, 'file', null, function () use ($request, $path): array {
            $new = $this->read($path);
            $this->sameAuthor($new, $request->boolean('author'));

            return $this->install($path, $new);
        });
    }

    /** The version before. */
    public function back(Request $request, string $id): JsonResponse
    {
        return $this->answer($request, 'back', $id, function () use ($id): array {
            $file = Before::file($id) ?? throw new Refused('nothing');

            return $this->install($file, $this->read($file));
        });
    }

    public function remove(Request $request, string $id, RemovesExtensions $remover): JsonResponse
    {
        return $this->answer($request, 'remove', $id, function () use ($id, $remover): array {
            if ($id === 'byteprint') {
                throw new Refused('own');
            }
            $before = $this->extensions->discovered()->get($id)?->version;
            $remover->remove($id);
            Before::forget($id);
            Before::print($id, null);

            return ['id' => $id, 'before' => $before, 'after' => null];
        });
    }

    /** Whether the panel brings updates by itself, at night. Off until somebody wants it. */
    public function nightly(Request $request): JsonResponse
    {
        $this->extensions->settings('byteprint')->set('nightly', $request->boolean('on'));

        return new JsonResponse(['nightly' => $request->boolean('on')]);
    }

    /** @return array<string, mixed> one entry of the list, with what it needs, those first */
    public function take(array $one, int $deep = 0, bool $agreed = false): array
    {
        $file = $this->shelf->package($one);
        try {
            $manifest = $this->read($file);
            if ($manifest->id !== $one['id'] || $manifest->version !== $one['version']) {
                throw new Refused('checksum');
            }
            $this->sameAuthor($manifest, $agreed);
            $brought = [];
            foreach ($manifest->dependencies() as $id => $_) {
                if ($deep < 4 && ! $this->extensions->discovered()->has($id) && ($other = $this->shelf->entry($id)) !== null) {
                    $brought = [...$brought, ...($this->take($other, $deep + 1)['brought'] ?? []), $id];
                }
            }

            return [...$this->install($file, $manifest), 'brought' => $brought];
        } finally {
            @unlink($file);
        }
    }

    /** Two people can choose the same name. What one of them made is not replaced by the other's before somebody says so. */
    public function sameAuthor(ExtensionManifest $new, bool $agreed): void
    {
        $other = $this->otherAuthor($new);
        if ($other !== null && ! $agreed) {
            throw new Refused('author', null, ['installed' => $other['installed'], 'offered' => $other['offered']]);
        }
    }

    /** @return array{installed: ?string, offered: ?string}|null who made each, when that is not the same */
    private function otherAuthor(ExtensionManifest $new): ?array
    {
        $old = $this->extensions->discovered()->get($new->id);
        $who = fn (?string $author): ?string => trim((string) $author) === '' ? null : mb_substr(trim((string) $author), 0, 80);
        if ($old === null || mb_strtolower((string) $who($old->author)) === mb_strtolower((string) $who($new->author))) {
            return null;
        }

        return ['installed' => $who($old->author), 'offered' => $who($new->author)];
    }

    public function read(string $path): ExtensionManifest
    {
        return $this->packages->using($path, fn (string $folder): ExtensionManifest => $this->validator->fromDirectory($folder));
    }

    /** @return array<string, mixed> */
    private function look(string $path): array
    {
        $one = $this->read($path);
        $here = $this->extensions->discovered()->get($one->id);
        $offered = $this->shelf->entry($one->id);

        return [
            'id' => $one->id, 'name' => $one->name, 'version' => $one->version, 'author' => $one->author, 'description' => $one->description, 'theme' => $one->isTheme(),
            'here' => $here?->version,
            'other' => $this->otherAuthor($one),
            'needs' => array_values(array_filter(array_keys($one->dependencies()), fn (string $id): bool => ! $this->extensions->configuredEnabled()->has($id))),
            // The same file the list names: nobody changed it on the way.
            'known' => $offered !== null && hash_equals((string) $offered['sha256'], hash_file('sha256', $path)),
        ];
    }

    /** @return array<string, mixed> */
    public function install(string $path, ExtensionManifest $new): array
    {
        $old = $this->extensions->discovered()->get($new->id);
        $was = Extension::query()->where('identifier', $new->id)->first();
        $kept = null;
        if ($old !== null) {
            // Going back: the copy is what gets installed, so it must not be replaced before that is done.
            $source = $path;
            if ($path === Before::file($new->id)) {
                $path = tempnam(sys_get_temp_dir(), 'blx');
                copy($source, $path);
            }
            $kept = Before::keep($new->id, $old->version, $old->directory);
        }
        // A note about an old fault may be a late one, from a visitor who still met a version that is gone. Only a look says whether the one here runs.
        $ran = $was?->enabled && ($was->error === null || $this->trouble($new->id) === null);
        try {
            try {
                $this->installer->install($path, $was === null || $was->enabled, $old !== null);
            } catch (Throwable $why) {
                // Nothing was changed, so the way back stays the one it was.
                if (isset($source)) {
                    Before::forget($new->id);
                    copy($path, $source);
                }

                throw $why;
            }
            Before::print($new->id, $this->extensions->directory()."/{$new->id}");
            $trouble = $was === null || $was->enabled ? $this->trouble($new->id) : null;
        } finally {
            if (isset($source) && $source !== $path) {
                @unlink($path);
            }
        }
        if ($trouble !== null && $kept !== null && $ran) {
            $this->installer->install($kept, true, true);
            Before::print($new->id, $old->directory);

            throw new Refused('returned', $trouble, ['version' => $old->version]);
        }

        return ['id' => $new->id, 'name' => $new->name, 'theme' => $new->isTheme(), 'before' => $old?->version, 'after' => $new->version, 'trouble' => $trouble];
    }

    /** This PHP still has the old classes in its memory. A new one says whether the extension starts, and the panel writes down what it caught. */
    private function trouble(string $id): ?string
    {
        $php = (new PhpExecutableFinder)->find(false);
        if ($php === false || ! function_exists('proc_open')) {
            return null;
        }
        try {
            $end = Process::path(base_path())->timeout(40)->run([$php, 'artisan', 'byteprint:look', $id]);
        } catch (Throwable) {
            return null;
        }

        return $end->successful() ? null : (mb_substr(trim($end->output() ?: $end->errorOutput()), 0, 600) ?: 'It does not start.');
    }

    /**
     * The same for several, asked once.
     *
     * @param  list<string>  $ids
     * @return array<string, string>|null what each of those that do not start says, or nothing at all when PHP itself did not come to its end
     */
    public function troubles(array $ids): ?array
    {
        $php = (new PhpExecutableFinder)->find(false);
        if ($ids === [] || $php === false || ! function_exists('proc_open')) {
            return [];
        }
        try {
            // Always as a list, so that one alone is answered the same way.
            $end = Process::path(base_path())->timeout(60)->run([$php, 'artisan', 'byteprint:look', ...$ids, '--each']);
        } catch (Throwable) {
            return null;
        }
        $said = json_decode((string) strrchr("\n".trim($end->output()), "\n"), true);

        return is_array($said) ? $said : null;
    }

    /** One change at a time, written down whatever its end. */
    private function answer(Request $request, string $what, ?string $id, Closure $do): JsonResponse
    {
        if ($id !== null && preg_match(self::ID, $id) !== 1) {
            return $this->refusal(new Refused('gone'));
        }
        $lock = Cache::lock('byteprint:work', 300);
        if (! $lock->get()) {
            return $this->refusal(new Refused('busy'));
        }
        // Somebody who closes the page does not cut it off half way.
        ignore_user_abort(true);
        try {
            $done = $do();
            $this->write($what, $done['id'], $done['before'], $done['after'], 'done', $request->user()?->username);

            return new JsonResponse($done);
        } catch (Throwable $why) {
            $why = $why instanceof Refused ? $why : new Refused('failed', $why->getMessage());
            if ($id !== null && ! in_array($why->why, ['gone', 'other', 'nothing', 'own', 'author'], true)) {
                $this->write($what, $id, $this->extensions->discovered()->get($id)?->version, null, 'failed', $request->user()?->username);
            }

            return $this->refusal($why);
        } finally {
            $lock->release();
        }
    }

    /** What the page did, for its History. */
    public function write(string $what, string $id, ?string $before, ?string $after, string $result, ?string $who): void
    {
        $own = $this->extensions->settings('byteprint');
        $own->set('did', array_slice([['time' => time(), 'what' => $what, 'id' => $id, 'before' => $before, 'after' => $after, 'result' => $result, 'who' => $who], ...(array) $own->get('did')], 0, 40));
    }

    private function refusal(Refused $why): JsonResponse
    {
        return new JsonResponse(['why' => $why->why, 'detail' => $why->detail, ...$why->more], 422);
    }
}
