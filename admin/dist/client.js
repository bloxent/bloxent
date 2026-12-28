import { Suspense, createElement as h, lazy, useEffect, useState } from 'react';
import { SLOT_NAMES, definePterodactylExtension } from '@pterodactyl/sdk';

// The panel loads this file on every page, so it is all there is: the page brings its own words and styles when it is opened.
const Place = lazy(() => import('./places.js'));
const shows = () => {
    try {
        return localStorage.getItem('byteprint.places') === 'on';
    } catch {
        return false;
    }
};

// The panel loads the pages of the others beside this file. One that does not come, or comes after the panel stopped waiting, leaves a dead page
// behind that says nothing. The same address is asked for once here as well, which costs no second request, and only tells whether it came.
const late = (one, why, tries = 0) => import(`./late.js${tries ? `?${tries}` : ''}`).then((help) => help.default(one, why), () => tries < 20 && setTimeout(late, 3000, one, why, tries + 1));
for (const one of window.SiteConfiguration?.extensions ?? []) {
    if (one.theme || !one.screens?.length || one.id === 'byteprint') continue;
    const slow = setTimeout(late, 15000, one, 'slow');
    import(one.entry).then(() => 'here', (error) => (/fetch|import|load/i.test(error?.message) && !/export named/.test(error.message) ? 'lost' : 'broken')).then((end) => {
        clearTimeout(slow);
        if (end === 'lost') late(one, end);
    });
}

// Whose work this is, once at the bottom of every page of the panel, below the panel's own line. Roost says it already, and then this one stays away.
const BOTTOM = /^(dashboard|account\.(?!navigation)\w+|server\.(?!navigation)\w+|panel\.(?!navigation)\w+)\.after$/;
const Credit = () => {
    const [said, setSaid] = useState(false);
    useEffect(() => setSaid([...document.querySelectorAll('a[href="https://zrzur.com"]')].some((one) => !one.closest('[data-byteprint-credit]') && one.offsetParent)), []);
    if (said) return null;
    return h('p', { dir: 'ltr', 'data-byteprint-credit': '', className: 'py-4 text-center text-xs text-muted-foreground' },
        'Byteprint by ', h('a', { href: 'https://zrzur.com', target: '_blank', rel: 'noopener noreferrer', className: 'underline-offset-4 hover:text-foreground hover:underline' }, 'Zrzur'), ' \u00a9 2026');
};

export default definePterodactylExtension({
    setup({ screens, slots }) {
        screens.register('main', () => import('./page.js'));
        for (const name of SLOT_NAMES) if (BOTTOM.test(name)) slots.register(name, Credit);
        // Only in the browser of a developer who asked for it.
        if (shows()) {
            for (const name of SLOT_NAMES) slots.register(name, () => h(Suspense, { fallback: null }, h(Place, { name })));
        }
    },
});
