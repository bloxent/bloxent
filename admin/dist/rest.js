// Themes, what was changed, and what is needed to build.
import { createElement as h, useState } from 'react';
import { Input, SLOT_NAMES, Switch, http, httpErrorToHuman, toast } from '@pterodactyl/sdk';
import parts from './parts.js';
import { Box, Command, Dot, Face, Go, Open, shown, useAction } from './ui.js';
import { copy } from './ui.js';
import { Bring, reason } from './work.js';
import { aboutOf, ago, has, list, nameOf, t } from './words.js';

export function Themes({ themes, preview, studio, refresh }) {
    const [busy, run] = useAction(refresh);
    const stop = () => http.delete('/api/admin/themes/preview').then(() => location.reload(), (error) => toast.error(httpErrorToHuman(error)));
    const active = themes.find((one) => one.active);

    return h('div', { className: 'byp-stack' },
        preview && h(Box, { title: t('previewOn') }, h('p', { className: 'byp-text' }, t('previewText', { name: themes.find((one) => one.id === preview)?.name ?? preview })), h('div', { className: 'byp-presses' }, h('button', { type: 'button', className: 'byp-main', onClick: stop }, t('previewStop')))),
        studio && h(Box, { title: t('design') }, h('p', { className: 'byp-text' }, t('designText', { name: studio.label })), h('div', { className: 'byp-presses' }, h(Open, { path: studio.path, className: 'byp-main', 'aria-label': `${t('open')}: ${studio.label}, ${active.name}` }, t('openName', { name: studio.label })))),
        h(Box, { title: t('tab_themes'), note: t('themesText') },
            h('ul', { className: 'byp-list' }, themes.map((one) => h('li', { key: one.id, className: 'byp-row' },
                h(Face, { id: one.id, icon: one.icon || 'palette', size: 36 }),
                h('div', { className: 'byp-row-text' }, h('p', {}, one.id === 'classic' ? h('strong', {}, one.name) : h(Go, { to: { extension: one.id }, className: 'byp-tile-name' }, nameOf(one)), h('bdi', { className: 'byp-soft' }, one.version), one.active && h(Dot, { tone: 'good', label: t('inUse') })),
                    h('p', { className: 'byp-soft' }, one.problem ?? (one.id === 'classic' ? t('classicText') : aboutOf(one)))),
                one.active ? h('span', { className: 'byp-soft' }, t('inUse')) : h('button', { type: 'button', className: 'byp-quiet', disabled: busy !== null || !!one.problem, onClick: () => run(one.id, `/api/admin/themes/${one.id}/activate`, t('themeUsed', { name: one.name })) }, t('use')))))),
        h(Bring, { refresh }, (choose) => h(Box, { className: 'byp-drop' }, h('div', {}, h('h2', {}, t('addTheme')), h('p', { className: 'byp-soft' }, t('addThemeText'))), h('button', { type: 'button', className: 'byp-main', onClick: choose }, t('chooseFile')))),
        h(Box, { title: t('themeSettings') }, h('p', { className: 'byp-text' }, t('themeSettingsText')), h('div', { className: 'byp-presses' }, h(Open, { path: 'themes' }, t('open')))),
    );
}

const tones = { done: 'good', failed: 'bad', undone: 'off', unfinished: 'bad', kept: 'off' };

function Point({ point }) {
    const changes = point.changes.map((one) => `${shown(one.id)} ${one.before && one.after && one.before !== one.after ? `${one.before} > ${one.after}` : one.after ?? ''}`.trim());

    return h('li', { className: 'byp-row' }, h(Dot, { tone: tones[point.result] ?? 'off' }),
        h('div', { className: 'byp-row-text' }, h('p', {}, h('code', { dir: 'ltr' }, `blx ${shown(point.command)}`)),
            h('p', { className: 'byp-soft' }, h('span', {}, has(`result_${point.result}`) ? t(`result_${point.result}`) : point.result), changes.slice(0, 6).map((text, n) => h('bdi', { key: n }, text)), changes.length > 6 && h('span', {}, t('andMore', { count: changes.length - 6 })), point.database && h('span', {}, t('databaseKept')))),
        h('time', { className: 'byp-soft', dateTime: new Date(point.time * 1000).toISOString() }, ago(point.time)));
}

const saw = { done: 'good', failed: 'bad' };

function Did({ one }) {
    const to = one.before && one.after && one.before !== one.after ? `${one.before} > ${one.after}` : one.after ?? one.before ?? '';

    return h('li', { className: 'byp-row' }, h(Dot, { tone: saw[one.result] ?? 'off' }),
        h('div', { className: 'byp-row-text' }, h('p', {}, h('strong', {}, one.id === 'byteprint' ? 'Bloxent' : nameOf({ id: one.id, name: one.id })), h('bdi', { className: 'byp-soft', dir: 'ltr' }, to)),
            h('p', { className: 'byp-soft' }, h('span', {}, t(one.what === 'get' && one.before ? 'history_update' : `history_${one.what}`)), one.result === 'failed' && h('span', {}, t('result_failed')), one.who && h('bdi', {}, one.who))),
        h('time', { className: 'byp-soft', dateTime: new Date(one.time * 1000).toISOString() }, ago(one.time)));
}

function Nightly({ on, refresh }) {
    const [busy, setBusy] = useState(false);
    const change = async (next) => {
        setBusy(true);
        await http.post('/api/admin/extensions/byteprint/nightly', { on: next }).catch((error) => toast.error(httpErrorToHuman(error)));
        await refresh();
        setBusy(false);
    };

    return h(Box, { title: t('nightly'), note: t('nightlyText') }, h(Switch, { checked: on, disabled: busy, onChange: change, label: t('nightlyOn') }));
}

/** The way back over everything the last step brought. A few in one request, until nothing is left of it. */
function LastStep({ step, refresh }) {
    const [left, setLeft] = useState(null);
    const back = async () => {
        const bad = [];
        setLeft(step.count);
        try {
            for (let more = step.count; more > 0;) {
                const { data } = await http.post('/api/admin/extensions/byteprint/step/back', {}, { timeout: 300000 });
                bad.push(...data.ended.filter((one) => one.why));
                setLeft((more = data.ended.length ? data.left : 0));
            }
            bad.length ? toast.error(t('stepStayed', { names: list(bad.map((one) => nameOf({ id: one.id, name: one.id }))) })) : toast.success(t('stepIsBack'));
        } catch (error) {
            toast.error(error?.response?.data?.why ? reason(error).text : httpErrorToHuman(error));
        }
        await refresh();
        setLeft(null);
    };

    return h(Box, { title: t('stepLast'), note: t('stepText', { count: step.count }) }, h('div', { className: 'byp-presses' },
        h('button', { type: 'button', className: 'byp-quiet', disabled: left !== null, 'aria-busy': left !== null, onClick: back }, left === null ? t('stepBack', { count: step.count }) : t('stepLeft', { count: left })),
        h('time', { className: 'byp-soft', dateTime: new Date(step.time * 1000).toISOString() }, ago(step.time))));
}

export function History({ notes, refresh }) {
    const points = notes.state?.points ?? [];
    const did = notes.did ?? [];

    return h('div', { className: 'byp-stack' },
        h(Nightly, { on: notes.nightly, refresh }),
        notes.step?.count > 1 && h(LastStep, { step: notes.step, refresh }),
        h(Box, { title: t('changedHere'), note: t('changedText') }, did.length ? h('ul', { className: 'byp-list byp-long' }, did.map((one, n) => h(Did, { key: `${one.time}-${n}`, one }))) : h('p', { className: 'byp-text' }, t('nothingYet'))),
        points.length > 0 && h(Box, { title: t('changed') }, h('ul', { className: 'byp-list' }, points.map((point) => h(Point, { key: point.number, point })))),
        h(Box, { title: t('goBack'), note: t('goBackText') }, h(Command, { text: 'sudo blx undo', about: t('undoText') }), h(Command, { text: 'sudo blx off --all', about: t('emergency') })),
    );
}

function Finder({ title, note, label, items }) {
    const [word, setWord] = useState('');
    const [all, setAll] = useState(false);
    const found = items.filter((one) => `${one.name} ${one.text ?? ''}`.toLowerCase().includes(word.trim().toLowerCase()));

    return h(Box, { title, note },
        h(Input, { type: 'search', value: word, placeholder: t('search'), 'aria-label': label, onChange: (event) => setWord(event.target.value) }),
        h('ul', { className: 'byp-names', dir: 'ltr' }, (all ? found : found.slice(0, 8)).map((one) => h('li', { key: one.name },
            h('button', { type: 'button', onClick: () => copy(one.copy), title: one.copy }, h('code', {}, one.name), one.text && h('span', {}, one.text))))),
        found.length === 0 && h('p', { className: 'byp-soft' }, t('nothingFound')),
        found.length > 8 && h('div', { className: 'byp-presses' }, h('button', { type: 'button', className: 'byp-quiet', onClick: () => setAll(!all) }, all ? t('fewer') : t('showAll', { count: found.length }))),
    );
}

const marks = () => {
    try {
        return localStorage.getItem('byteprint.places') === 'on';
    } catch {
        return false;
    }
};
const mark = (on) => {
    if (on) localStorage.setItem('byteprint.places', 'on');
    else localStorage.removeItem('byteprint.places');
    location.reload();
};

export function Build() {
    const [on] = useState(marks);

    return h('div', { className: 'byp-stack' },
        h(Box, { title: t('start'), note: t('startText') },
            ['blx lab', 'blx init my-extension', 'blx convert my-extension.blueprint', 'blx create my-panel --template layout', 'blx dev --lab', 'blx package'].map((text, n) => h(Command, { key: text, text, about: t(`build_${n + 1}`) }))),
        h(Box, { title: t('places'), note: t('placesText') }, h(Switch, { checked: on, onChange: mark, label: t('placesShow') })),
        h(Finder, { title: t('slots', { count: SLOT_NAMES.length }), note: t('slotsText'), label: t('search'), items: SLOT_NAMES.map((name) => ({ name, copy: `slots.register('${name}', Component);` })) }),
        h(Finder, { title: t('parts', { count: parts.length }), note: t('partsText'), label: t('search'), items: parts.map((one) => ({ name: one.name, text: one.about, copy: `blx take ${one.name}` })) }),
    );
}
