<?php

namespace Paymenter\Extensions\Others\__NAME__\Livewire;

use App\Livewire\Component;
use Illuminate\Support\Facades\Auth;
use Paymenter\Extensions\Others\__NAME__\Models\Note;

class Page extends Component
{
    public static int $most = 20;

    public string $text = '';

    public function add(): void
    {
        $this->validate(['text' => ['required', 'string', 'max:500']]);
        if (Note::where('user_id', Auth::id())->count() >= self::$most) {
            $this->addError('text', __('__SMALL__::t.full'));

            return;
        }
        Note::create(['user_id' => Auth::id(), 'text' => $this->text]);
        $this->reset('text');
    }

    // The number comes from the browser. Whose note it is must be asked every time.
    public function remove(int $id): void
    {
        Note::where('user_id', Auth::id())->whereKey($id)->delete();
    }

    public function render()
    {
        return view('__SMALL__::page', ['notes' => Note::where('user_id', Auth::id())->latest('id')->get()])->layoutData(['title' => __('__SMALL__::t.title')]);
    }
}
