// What there is: the newest first, a whole set for one game, and everything the list offers. A press brings it, the machine of the panel is not needed.
import { createElement as h, useState } from 'react';
import { Spinner } from '@pterodactyl/sdk';
import { byPurpose, gameNames, sets } from './known.js';
import { Search, matches } from './home.js';
import { Offer } from './offer.js';
import { Box, Command, Face } from './ui.js';
import { Bring, start, useWork } from './work.js';
import { ago, nameOf, t } from './words.js';

const File = ({ refresh }) => h(Bring, { refresh }, (choose) => h(Box, { className: 'byp-drop' },
    h('div', {}, h('h2', {}, t('ownFile')), h('p', { className: 'byp-soft' }, t('ownFileText'))),
    h('button', { type: 'button', className: 'byp-main', onClick: choose }, t('chooseFile'))));

export default function More({ shelf, shelfPending, extensions, themes, notes, updates, askAgain, refresh }) {
    const [words, setWords] = useState('');
    const [asking, setAsking] = useState(false);
    const { now } = useWork();
    if (shelfPending) return h(Spinner, { centered: true });
    const again = () => {
        setAsking(true);
        askAgain().finally(() => setAsking(false));
    };
    if (!shelf?.at) {
        const local = shelf?.why === 'local';

        return h('div', { className: 'byp-stack' }, h(File, { refresh }),
            h('div', { className: 'byp-empty' }, h('p', {}, t(local ? 'listLocal' : 'listAway')), local ? h(Command, { text: 'byp search' }) : h('button', { type: 'button', className: 'byp-main', disabled: asking, onClick: again }, t('tryAgain'))));
    }
    const offered = shelf.extensions.filter((one) => one.file && one.id !== 'byteprint');
    const here = new Set([...extensions, ...themes].map((one) => one.id));
    const missing = offered.filter((one) => !here.has(one.id));
    const searches = words.trim() !== '';
    const found = (searches ? offered : missing).filter((one) => matches(one, words.trim()));
    const newest = [...offered].sort((a, b) => (b.date ?? '').localeCompare(a.date ?? '') || (b.time ?? 0) - (a.time ?? 0) || here.has(a.id) - here.has(b.id)).slice(0, 6);
    const played = notes.games.filter((game) => sets[game]);
    const kits = Object.keys(sets).map((game) => {
        const ids = (shelf.kits.find((one) => one.id === game)?.extensions ?? sets[game]).filter((id) => offered.some((one) => one.id === id));

        return { game, ids, left: ids.filter((id) => !here.has(id)) };
    }).filter((one) => one.left.length > 0).sort((a, b) => (played.indexOf(a.game) + 1 || 99) - (played.indexOf(b.game) + 1 || 99));
    const fitting = new Set(played.flatMap((game) => sets[game]));
    const fits = searches ? [] : found.filter((one) => fitting.has(one.id));
    const bring = (ids) => start(ids.map((id) => offered.find((one) => one.id === id)).map((one) => ({ ...one, kind: 'get', name: nameOf(one) })), refresh);
    const offers = (title, some, dated) => some.length > 0 && h('section', { key: title, className: 'byp-group' }, h('h2', {}, title),
        h('ul', { className: 'byp-offers' }, some.map((one) => h(Offer, { key: one.id, one, dated, refresh, here: here.has(one.id), fresh: updates.some((other) => other.id === one.id) }))));

    return h('div', { className: 'byp-stack' },
        h(Search, { value: words, onChange: setWords, label: t('searchList') }),
        !searches && h(File, { refresh }),
        !searches && offers(t('newestOnes'), newest, true),
        !searches && missing.length === 0 && h('div', { className: 'byp-empty' }, h('p', {}, t('haveAll'))),
        !searches && kits.length > 0 && h('section', { className: 'byp-group' }, h('h2', {}, t('perGame')),
            h('ul', { className: 'byp-kits' }, kits.map(({ game, ids, left }) => h('li', { key: game, className: 'byp-box' },
                h('h3', {}, t('everythingFor', { game: gameNames[game] })),
                h('div', { className: 'byp-kit-faces' }, ids.map((id) => h('span', { key: id, title: nameOf(offered.find((one) => one.id === id)), className: here.has(id) ? 'byp-kit-here' : '' }, h(Face, { id, icon: null, size: 32 })))),
                h('div', { className: 'byp-offer-end' }, h('p', { className: 'byp-soft' }, t('kitHave', { have: ids.length - left.length, all: ids.length })),
                    h('button', { type: 'button', className: 'byp-main', disabled: now !== null, onClick: () => bring(left) }, left.length === 1 ? t('install') : t('installAll', { count: left.length }))))))),
        offers(t('fits'), fits),
        byPurpose(found.filter((one) => !fits.includes(one))).map(([group, some]) => offers(t(`group_${group}`), some)),
        searches && found.length === 0 && h('div', { className: 'byp-empty' }, h('p', {}, t('nothingFound'))),
        h('div', { className: 'byp-offer-end' }, h('p', { className: 'byp-soft' }, t('listFrom', { time: ago(shelf.at) })), h('button', { type: 'button', className: 'byp-quiet', disabled: asking, onClick: again }, t('lookAgain'))),
    );
}
