import { Suspense, createElement as h, lazy } from 'react';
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

export default definePterodactylExtension({
    setup({ screens, slots }) {
        screens.register('main', () => import('./page.js'));
        // Only in the browser of a developer who asked for it.
        if (shows()) {
            for (const name of SLOT_NAMES) slots.register(name, () => h(Suspense, { fallback: null }, h(Place, { name })));
        }
    },
});
