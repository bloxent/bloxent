<?php

namespace Byteprint\Admin;

use Illuminate\Filesystem\Filesystem;
use Illuminate\Support\Facades\File;
use Illuminate\View\View;
use Pterodactyl\Http\ViewComposers\AssetComposer;

/**
 * What the panel tells the browser about itself and its extensions. A page is made of two templates, and the panel puts all of
 * it together for each of them. With many extensions that is the dearest part of a page, so the second one gets what the first one got.
 */
class PageData extends AssetComposer
{
    /** @var array<string, mixed>|null */
    private ?array $data = null;

    public function compose(View $view): void
    {
        if ($this->data !== null) {
            $view->with($this->data);

            return;
        }

        $before = $view->getData();
        $files = File::getFacadeRoot();
        try {
            if ($files instanceof Filesystem) {
                File::swap(new QuickFiles($files));
            }
            parent::compose($view);
        } finally {
            File::swap($files);
        }
        $this->data = array_diff_key($view->getData(), $before);
    }
}
