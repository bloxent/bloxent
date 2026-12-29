// What needs somebody, in plain words, each with what solves it.
import { createElement as h } from 'react';
import { Command, Dot, Face, Lines, shown, useAction } from './ui.js';
import { Act, start, useWork } from './work.js';
import { ago, list, nameOf, t } from './words.js';

/** While loading, the panel leaves the extension out. Every other phase means: it runs, and something in it went wrong once. */
const LOADING = ['register', 'boot', 'compatibility'];

/** What PHP, the database and the panel say when an extension asks for something that is not there or looks different now. */
const UNFIT = /Call to undefined (method|function)|(Class|Interface|Trait) "[^"]+" not found|Unknown column|Base table or view not found|Undefined constant|Undefined property|Too few arguments|Unknown named parameter|must be compatible|abstract method|requires (panel|sdk|php) /;

export function stateOf(one, notes) {
    if (one.state === 'invalid') return ['bad', 'stateUnread'];
    if (!one.enabled) return ['off', 'stateOff'];
    if (!one.error) return notes?.waiting?.includes(one.id) ? ['care', 'stateWaits'] : ['good', 'stateOn'];

    return LOADING.includes(one.error_phase ?? 'boot') ? ['bad', 'stateDown'] : ['care', 'stateOnce'];
}

const Item = ({ tone, face, title, text, note, children }) => h('li', { className: 'byp-need' },
    face ?? h(Dot, { tone }),
    h('div', { className: 'byp-need-text' },
        h('p', { className: 'byp-need-title' }, face && h(Dot, { tone }), h('strong', {}, title)),
        text && h('p', { className: 'byp-soft' }, text),
        note && h('details', { className: 'byp-details' }, h('summary', {}, t('technical')), h('code', { dir: 'ltr' }, note)),
        children));

const Press = ({ main, ...rest }) => h('button', { type: 'button', className: main ? 'byp-main' : 'byp-quiet', ...rest });

/** One extension with something to say. The panel clears its note when an extension is switched on again; switching on what is on changes nothing else. */
export function Trouble({ one, refresh, face = true }) {
    const [busy, run] = useAction(refresh);
    const [tone, state] = stateOf(one);
    const name = nameOf(one);
    const on = (done) => run('on', `/api/admin/extensions/${one.id}/enable`, done);
    const icon = face && h(Face, { id: one.id, icon: one.icon, size: 36 });
    const wait = { disabled: busy !== null };
    if (state === 'stateUnread') return h(Item, { tone, title: t('unread', { name: one.id }), text: t('unreadText'), note: one.error }, h(Command, { text: `sudo blx remove ${one.id}` }));
    if (state === 'stateDown') {
        return h(Item, { tone, face: icon, title: t('down', { name }), text: t(UNFIT.test(one.error) ? 'unfitText' : 'downText'), note: one.error },
            h('div', { className: 'byp-presses' }, h(Press, { main: true, ...wait, onClick: () => on(t('isOn', { name })) }, t('tryAgain')),
                h(Press, { ...wait, onClick: () => run('off', `/api/admin/extensions/${one.id}/disable`, t('isOff', { name })) }, t('switchOff'))));
    }

    return h(Item, { tone, face: icon, title: t('once', { name }), text: UNFIT.test(one.error) ? t('unfitText') : one.errored_at ? t('onceTime', { time: ago(Date.parse(one.errored_at) / 1000) }) : t('onceText'), note: one.error },
        h('div', { className: 'byp-presses' }, h(Press, { main: true, ...wait, onClick: () => on(t('cleared')) }, t('seen'))));
}

/** The newer version, when the list has one; until then the page only says what is wrong. */
function Newer({ id, updates, refresh }) {
    const one = updates.find((other) => other.id === id);

    return one ? h('div', { className: 'byp-presses' }, h(Act, { one, refresh }, t('updateTo', { version: one.version }))) : h('p', { className: 'byp-soft' }, t('noNewer'));
}

function Updates({ updates, refresh }) {
    const { now } = useWork();

    return h(Item, { tone: 'care', title: t('updates', { count: updates.length }), text: t('updatesText') },
        h('ul', { className: 'byp-list byp-updates' }, updates.map((one) => h('li', { key: one.id, className: 'byp-row' },
            h(Face, { id: one.id, icon: null, size: 32 }),
            h('div', { className: 'byp-row-text' }, h('p', {}, h('strong', {}, nameOf(one)), h('bdi', { className: 'byp-soft' }, one.version)),
                one.notes && h('details', { className: 'byp-details' }, h('summary', {}, t('news', { version: one.version })), h(Lines, { text: one.notes }))),
            h(Act, { one, main: updates.length === 1, refresh }, t('update'))))),
        updates.length > 1 && h('div', { className: 'byp-presses' }, h('button', { type: 'button', className: 'byp-main', disabled: now !== null, onClick: () => start(updates.map((one) => ({ ...one, kind: 'get', update: true, name: nameOf(one) })), refresh) }, t('updateAll'))));
}

/** Everything that needs somebody, the worst first. Nothing to say, nothing shown. */
export function Needs({ extensions, themes, notes, updates, refresh }) {
    // One that is off does not run and needs nobody. "Seen" would even turn it on again, as the panel forgets a mistake only that way.
    const wrong = extensions.filter((one) => (one.enabled && one.error) || one.state === 'invalid').sort((a, b) => (stateOf(b)[0] === 'bad') - (stateOf(a)[0] === 'bad'));
    const theme = themes.find((one) => one.active && one.problem);
    // A change that never told its end. While it is young, it may still be at work.
    const begun = notes.begun && Date.now() / 1000 - notes.begun.time > 1200 ? [notes.begun] : [];
    const cut = begun.concat(notes.begun?.cut ?? [], notes.state?.cut ?? []);
    const cutNames = [...new Set(cut.flatMap((one) => one.ids ?? []))].map((id) => nameOf(extensions.find((one) => one.id === id) ?? { id, name: shown(id) }));
    const doctor = notes.doctor;
    // What the check found about parts that do not fit is said in the words of the reader; the rest are sentences of blx.
    const unfit = (doctor?.unfit ?? []).filter((one) => extensions.some((other) => other.id === one.id && other.enabled && other.version === one.version));
    const fixes = (doctor?.fixes ?? []).filter((fix) => !fix.unfit);
    const stopped = notes.stopped ?? [];
    const named = (id) => nameOf(extensions.find((one) => one.id === id) ?? { id, name: id });
    const changed = Boolean(doctor?.panel) && (doctor.panel !== notes.panel || doctor.php !== notes.php);
    if (stopped.length + unfit.length + Number(changed) + wrong.length + fixes.length + updates.length + cut.length === 0 && !theme) return null;

    return h('section', { className: 'byp-box byp-needs', 'aria-label': t('needs') },
        h('header', { className: 'byp-box-head' }, h('h2', {}, t('needs'))),
        h('ul', { className: 'byp-need-list' },
            cut.length > 0 && h(Item, { tone: 'bad', title: t('cut'), text: list(cutNames) }, h(Command, { text: 'sudo blx undo --cut-off', about: t('cutText') })),
            theme && h(Item, { tone: 'bad', title: t('themeBad', { name: theme.name }), text: t('themeBadText'), note: theme.problem }, h(Command, { text: 'sudo blx theme classic' })),
            stopped.map((one) => h(Item, { key: one.id, tone: 'bad', title: t('stopped', { name: list([...new Set([named(one.id), ...one.names.slice(1)])]) }), text: t('stoppedText', one), note: one.reason }, h(Newer, { id: one.id, updates, refresh }))),
            wrong.map((one) => h(Trouble, { key: one.id, one, refresh })),
            changed && h(Item, { tone: 'care', title: t('panelNew'), text: t('panelNewText', notes) }, h(Command, { text: 'sudo blx doctor' })),
            !changed && unfit.map((one) => h(Item, { key: one.id, tone: 'care', title: t('partsGone', { name: named(one.id) }), text: t('partsGoneText'), note: one.parts.join('\n') }, h(Newer, { id: one.id, updates, refresh }))),
            fixes.map((fix) => h(Item, { key: fix.command + fix.reason, tone: 'care', title: t('doctorFound'), text: h('span', { dir: 'ltr' }, shown(fix.reason)) }, h(Command, { text: fix.command }))),
            updates.length > 0 && h(Updates, { updates, refresh }),
        ));
}
