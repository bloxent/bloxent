// One extension of the list: as a card, and as a page of its own before it is here.
import { createElement as h, useState } from 'react';
import { Dialog } from '@pterodactyl/sdk';
import { groupOf } from './known.js';
import { Box, Face, Go, Icon, Lines, Out } from './ui.js';
import { Act } from './work.js';
import { aboutOf, day, language, nameOf, t } from './words.js';

export const picture = (id, name) => `/api/admin/extensions/byteprint/picture/${id}/${name}`;

/** What can be done with it now: get it, bring it up to date, or open it. */
export function Get({ one, here, fresh, refresh }) {
    if (!here) return h(Act, { one, refresh }, t('install'));
    if (fresh) return h(Act, { one, refresh }, t('update'));

    return h(Go, { to: { extension: one.id }, className: 'byp-quiet' }, t('open'));
}

export function Offer({ one, here, fresh, dated, refresh }) {
    const [gone, setGone] = useState(false);

    return h('li', { className: 'byp-offer' },
        !gone && h('img', { className: 'byp-offer-picture', src: picture(one.id, 'page'), alt: '', loading: 'lazy', decoding: 'async', onError: () => setGone(true) }),
        h('div', { className: 'byp-offer-text' },
            h('div', { className: 'byp-offer-name' }, h(Face, { id: one.id, icon: null, size: 32 }), h('h3', {}, h(Go, { to: { extension: one.id }, className: 'byp-tile-name' }, nameOf(one)))),
            h('p', { className: 'byp-soft' }, aboutOf(one)),
            h('div', { className: 'byp-offer-end' }, h('span', { className: 'byp-soft' }, h('bdi', {}, one.version), dated && one.date && h('span', {}, day(one.date))), h(Get, { one, here, fresh, refresh }))));
}

/** Some of a list are only guessed; what is not there takes itself away. */
export function Pictures({ id, name, names }) {
    const [gone, setGone] = useState([]);
    const [shown, setShown] = useState(null);

    return h('div', { className: 'byp-pictures', role: 'group', 'aria-label': t('pictures') },
        names.filter((one) => !gone.includes(one)).map((one, n) => h('button', { key: one, type: 'button', onClick: () => setShown(one), 'aria-label': t('pictureLarge', { number: n + 1 }) }, h('img', { src: picture(id, one), alt: '', loading: 'lazy', decoding: 'async', onError: () => setGone((all) => [...all, one]) }))),
        h(Dialog, { open: shown !== null, title: name, onClose: () => setShown(null) }, shown && h('img', { className: 'byp-large', src: picture(id, shown), alt: '' })));
}

export function Coming({ one, back, refresh }) {
    return h('div', { className: 'byp-stack' },
        back,
        h('header', { className: 'byp-one-head' },
            h(Face, { id: one.id, icon: null, size: 64 }),
            h('div', { className: 'byp-one-name' }, h('h2', {}, nameOf(one)), h('p', { className: 'byp-soft' }, t(`group_${groupOf(one.id)}`), h('bdi', {}, one.version), one.author && h('span', {}, t('by', { name: one.author })))),
            h('div', { className: 'byp-presses' }, h(Act, { one, refresh }, t('install')))),
        h('div', { className: 'byp-two' },
            h('div', { className: 'byp-stack' },
                h(Box, { title: t('whatItIs') }, h('p', { className: 'byp-text' }, aboutOf(one)),
                    h(Pictures, { id: one.id, name: nameOf(one), names: ['page', 'server', 'admin', 'phone'] })),
                one.notes && h(Box, { title: t('news', { version: one.version }) }, language !== 'en' && h('p', { className: 'byp-soft' }, t('newsEnglish')), h(Lines, { text: one.notes }))),
            h('div', { className: 'byp-stack' },
                h(Box, { title: t('goodToKnow') }, h('p', { className: 'byp-text' }, t('installText'))),
                one.source && h(Box, { title: t('links') }, h('ul', { className: 'byp-links' }, h('li', {}, h(Out, { to: one.source }, t('guide'))), h('li', {}, h(Out, { to: `${one.source}/issues` }, t('report'))))))));
}
