{{-- The colours are those of the theme, so the page fits every shop, light and dark. --}}
<div class="container mt-14 space-y-4">
    <h1 class="text-2xl font-bold">{{ __('__SMALL__::t.title') }}</h1>
    <form wire:submit="add" class="space-y-3">
        <x-form.input name="text" :label="__('__SMALL__::t.new')" wire:model="text" required maxlength="500" />
        <x-button.primary type="submit" class="!w-fit">{{ __('__SMALL__::t.add') }}</x-button.primary>
    </form>
    @forelse ($notes as $note)
        <div class="bg-background-secondary border border-neutral rounded-lg p-4 flex items-center justify-between gap-4" wire:key="note-{{ $note->id }}">
            <p class="break-words min-w-0">{{ $note->text }}</p>
            <x-button.secondary wire:click="remove({{ $note->id }})" class="!w-fit">{{ __('__SMALL__::t.remove') }}</x-button.secondary>
        </div>
    @empty
        <p>{{ __('__SMALL__::t.none') }}</p>
    @endforelse
</div>
