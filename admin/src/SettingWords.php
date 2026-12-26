<?php

namespace Byteprint\Admin;

use Illuminate\Contracts\Translation\Translator;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Arr;
use Pterodactyl\Services\Extensions\ExtensionSettingsRegistry;

/**
 * The names and helps of the settings of an extension in the language of the reader. An extension names its settings while the panel starts, before
 * anybody knows who reads them, so they always come in the language of the panel. Here they are looked up once more, first under
 * ext-<id>::settings.<key>.label, .help and .options.<value>; else by the text itself, for the many that already take it from settings.php.
 */
class SettingWords
{
    public function __construct(private readonly Translator $translator, private readonly ExtensionSettingsRegistry $settings) {}

    public function __invoke(Request $request, string $id): JsonResponse
    {
        $language = (string) $request->query('language', 'en');
        abort_unless(preg_match('/^[a-z]{2}(-[A-Za-z]{2,4})?$/D', $language) === 1, 422);

        return new JsonResponse(['fields' => (object) $this->of($id, $language)]);
    }

    /** @return array<string, array{label: string, help: ?string, tab: ?string, options: array<int, string>}> */
    public function of(string $id, string $language): array
    {
        $words = $this->words($id, $language);
        // The same place in the file of the panel's language tells which word a text is.
        $places = [];
        foreach ($this->words($id, (string) config('app.locale', 'en')) as $place => $text) {
            $places[$text] ??= $place;
        }
        $say = fn (?string $text, string $place): ?string => $text === null ? null : ($words[$place] ?? $words[$places[$text] ?? ''] ?? $text);

        $found = [];
        foreach ($this->settings->get($id)?->schema() ?? [] as $field) {
            $at = $field['input'];
            $found[$at] = [
                'label' => $say($field['label'], "$at.label"),
                'help' => $say($field['help'], "$at.help"),
                'tab' => $say($field['tab'], "$at.tab"),
                'options' => array_map(fn (array $one): string => (string) $say((string) $one['label'], "$at.options.".(is_bool($one['value']) ? json_encode($one['value']) : $one['value'])), $field['options']),
            ];
        }

        return $found;
    }

    /** @return array<string, string> */
    private function words(string $id, string $language): array
    {
        $all = $this->translator->get("ext-$id::settings", [], $language);

        return array_filter(is_array($all) ? Arr::dot($all) : [], is_string(...));
    }
}
