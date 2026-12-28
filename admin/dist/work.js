// What the page changes, one after another. The rest of the page stays usable, and a bar below says where it is.
import { createElement as h, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Button, Dialog, Spinner, http, httpErrorToHuman } from '@pterodactyl/sdk';
import { Dot, Face, Icon, Said } from './ui.js';
import { has, list, nameOf, t } from './words.js';

const at = '/api/admin/extensions/byteprint';
let state = { waiting: [], now: null, ended: [], count: 0 };
const heard = new Set();
const set = (next) => {
    state = { ...state, ...next };
    heard.forEach((tell) => tell());
};
export const useWork = () => useSyncExternalStore((tell) => (heard.add(tell), () => heard.delete(tell)), () => state);

/** What the panel said, in the words of the reader where the page has them. */
export function reason(error) {
    const { why, detail, version, installed, offered } = error?.response?.data ?? {};
    if (!why) return { text: httpErrorToHuman(error) };
    if (why === 'author') return { text: strangers({ installed, offered }), asks: true };

    return { text: has(`why_${why}`) ? t(`why_${why}`, { version }) : t('why_failed'), note: detail };
}

/** The same name, made by somebody else. */
const strangers = ({ installed, offered }) => t('otherAuthor', { installed: installed ?? t('nobodyNamed'), offered: offered ?? t('nobodyNamed') });

const send = ({ kind, id, version, file, author }) => {
    if (kind !== 'file') return http.post(`${at}/${kind}/${id}`, { version, author }, { timeout: 300000 });
    const form = new FormData();
    form.append('package', file);
    if (author) form.append('author', '1');

    return http.post(`${at}/file`, form, { timeout: 300000 });
};

let refresh = () => Promise.resolve();
/** Each: { kind: get, file, back or remove, id, name, version }. What is in the row already is not taken twice. */
export async function start(some, again) {
    refresh = again;
    const there = [state.now, ...state.waiting].filter(Boolean).map((one) => one.id);
    const fresh = some.filter((one) => !there.includes(one.id));
    if (state.now) return set({ waiting: [...state.waiting, ...fresh], count: state.count + fresh.length });
    set({ waiting: fresh, ended: [], count: fresh.length });
    while (state.waiting.length) {
        const [now, ...waiting] = state.waiting;
        set({ now, waiting });
        let end;
        try {
            end = { ...now, ...(await send(now)).data, good: true };
            if (end.trouble) end = { ...end, good: false, text: t('why_trouble'), note: end.trouble };
        } catch (error) {
            end = { ...now, good: false, before: undefined, ...reason(error) };
        }
        set({ ended: [...state.ended, end] });
    }
    // The old page would go on talking to a new version of itself.
    if (state.ended.some((one) => one.good && one.id === 'byteprint')) return location.reload();
    await refresh();
    set({ now: null });
}

/** A press that puts one into the row and shows where it is. */
export function Act({ one, kind = 'get', main = true, refresh, children }) {
    const { now, waiting } = useWork();
    const works = now?.id === one.id;
    const waits = waiting.some((other) => other.id === one.id);

    return h('button', { type: 'button', className: `${main ? 'byp-main' : 'byp-quiet'} byp-act`, disabled: works || waits, 'aria-busy': works, onClick: () => start([{ ...one, kind, name: nameOf(one) }], refresh) },
        works && h(Spinner, { size: 'small' }), works ? t('working') : waits ? t('waits') : children);
}

export function Bar() {
    const { now, ended, count } = useWork();
    const [shut, setShut] = useState(null);
    useEffect(() => {
        if (!now) return;
        const ask = (event) => event.preventDefault();
        addEventListener('beforeunload', ask);

        return () => removeEventListener('beforeunload', ask);
    }, [now]);
    if (!now && (ended.length === 0 || shut === ended)) return null;
    const bad = ended.filter((one) => !one.good);
    const good = ended.filter((one) => one.good);
    const brought = [...new Set(good.flatMap((one) => one.brought ?? []))].map((id) => nameOf({ id, name: id }));

    const failed = bad.length > 0 && h('ul', { className: 'byp-bar-bad' }, bad.map((one) => h('li', { key: one.id }, h('p', {}, h(Dot, { tone: 'bad' }), h('strong', {}, one.name)), h('p', { className: 'byp-soft' }, one.text),
            one.asks && h('button', { type: 'button', className: 'byp-quiet', onClick: () => start([{ kind: one.kind, id: one.id, name: one.name, version: one.version, file: one.file, author: true }], refresh) }, t('replaceOther')),
            one.note && h('details', { className: 'byp-details' }, h('summary', {}, t('technical')), h('code', { dir: 'ltr' }, one.note)))));

    return h('section', { className: 'byp-bar', role: 'status', 'aria-label': t('changes') },
        now ? h('div', { className: 'byp-bar-now' }, h(Face, { key: now.id, id: now.id, icon: null, size: 32 }), h('p', {}, h('strong', {}, t(`do_${now.kind}`, { name: now.name })), count > 1 && h('span', { className: 'byp-soft' }, t('step', { number: Math.min(ended.length + 1, count), all: count }))))
            : h('div', { className: 'byp-bar-now' },
                h('div', { className: 'byp-bar-text' },
                    good.length > 0 && h('p', {}, h(Dot, { tone: 'good' }), h('strong', {}, good.length === 1 ? t(`did_${good[0].kind}`, { name: good[0].name, version: good[0].after ?? '' }) : t('did', { count: good.length }))),
                    brought.length > 0 && h('p', { className: 'byp-soft' }, t('brought', { names: list(brought) })),
                    good.length > 0 && h('p', { className: 'byp-soft' }, t('reloadText')),
                    failed),
                good.length > 0 && h('button', { type: 'button', className: 'byp-main', onClick: () => location.reload() }, t('reload')),
                h('button', { type: 'button', className: 'byp-quiet', onClick: () => setShut(ended) }, t('close'))),
        count > 1 && now && h('div', { className: 'byp-bar-line', 'aria-hidden': true }, h('span', { style: { transform: `scaleX(${ended.length / count})` } })),
        now && failed);
}

const packages = (files) => [...files].filter((file) => /\.(pteroext|blx|byp|zip)$/i.test(file.name));

/** Files from the computer, chosen or dropped anywhere on the page: first what is in them, then the press. */
export function Bring({ children, refresh }) {
    const [over, setOver] = useState(false);
    const [files, setFiles] = useState(null);
    const input = useRef(null);
    const take = async (all) => {
        const some = packages(all);
        if (all.length === 0) return;
        if (some.length === 0) return setFiles([{ name: all[0].name, bad: t('notPackage') }]);
        setFiles(some.map((file) => ({ name: file.name, file })));
        for (const [n, file] of some.entries()) {
            const form = new FormData();
            form.append('package', file);
            form.append('look', '1');
            const seen = await http.post(`${at}/file`, form, { timeout: 300000 }).then((answer) => ({ about: answer.data }), (error) => {
                const { text, note } = reason(error);

                return { bad: text, note };
            });
            setFiles((now) => now?.map((one, m) => (m === n ? { ...one, ...seen } : one)) ?? null);
        }
    };
    useEffect(() => {
        let deep = 0;
        const holds = (event) => event.dataTransfer?.types.includes('Files');
        const enter = (event) => holds(event) && (event.preventDefault(), deep++, setOver(true));
        const leave = (event) => holds(event) && --deep <= 0 && ((deep = 0), setOver(false));
        const stay = (event) => holds(event) && event.preventDefault();
        const drop = (event) => {
            if (!holds(event)) return;
            event.preventDefault();
            deep = 0;
            setOver(false);
            take(event.dataTransfer.files);
        };
        const all = { dragenter: enter, dragleave: leave, dragover: stay, drop };
        for (const [name, hear] of Object.entries(all)) addEventListener(name, hear);

        return () => { for (const [name, hear] of Object.entries(all)) removeEventListener(name, hear); };
    }, []);
    const ready = files?.filter((one) => one.about) ?? [];
    const looking = files?.some((one) => !one.about && !one.bad);

    return h('div', { className: 'byp-bring' },
        h('input', { ref: input, type: 'file', accept: '.pteroext,.blx,.byp,.zip', multiple: true, hidden: true, 'aria-label': t('chooseFile'), onChange: (event) => { take([...event.target.files]); event.target.value = ''; } }),
        children(() => input.current.click()),
        over && h('div', { className: 'byp-over' }, h('p', {}, h(Icon, { name: 'upload', size: 28 }), t('dropHere'))),
        h(Dialog, { open: files !== null, title: t('installFile'), onClose: () => setFiles(null) },
            h(Said, {}, h('ul', { className: 'byp-list byp-files' }, files?.map((one, n) => h('li', { key: n, className: 'byp-row' },
                one.about ? h(Face, { id: one.about.id, icon: null, size: 40 }) : h(Icon, { name: 'file', size: 24 }),
                h('div', { className: 'byp-row-text' },
                    h('p', {}, h('strong', {}, one.about ? nameOf(one.about) : one.name), one.about && h('bdi', { className: 'byp-soft' }, one.about.version)),
                    !one.about && !one.bad && h('p', { className: 'byp-soft' }, t('looking')),
                    one.bad && h('p', { className: 'byp-soft byp-dotted' }, h(Dot, { tone: 'bad' }), h('span', {}, one.bad)),
                    one.note && h('p', { className: 'byp-soft', dir: 'ltr' }, one.note),
                    one.about && h('p', { className: 'byp-soft' }, one.about.here ? t(one.about.here === one.about.version ? 'sameAgain' : 'replaces', { version: one.about.here }) : t('isNew')),
                    one.about?.other && h('p', { className: 'byp-soft byp-dotted' }, h(Dot, { tone: 'care' }), h('span', {}, strangers(one.about.other))),
                    one.about?.needs.length > 0 && h('p', { className: 'byp-soft byp-dotted' }, h(Dot, { tone: 'care' }), h('span', {}, t('needsFirst', { names: list(one.about.needs.map((id) => nameOf({ id, name: id }))) }))),
                    one.about && h('p', { className: 'byp-soft byp-dotted' }, h(Dot, { tone: one.about.known ? 'good' : 'off' }), h('span', {}, t(one.about.known ? 'fromList' : 'fromYou')))))))),
            h(Dialog.Footer, {},
                h(Button, { isSecondary: true, onClick: () => setFiles(null) }, t('cancel')),
                h(Button, { disabled: ready.length === 0 || looking, onClick: () => { setFiles(null); start(ready.map((one) => ({ kind: 'file', id: one.about.id, name: nameOf(one.about), file: one.file, author: Boolean(one.about.other) })), refresh); } }, looking ? t('looking') : ready.length > 1 ? t('installAll', { count: ready.length }) : t(ready[0]?.about.other ? 'replaceOther' : 'install')))));
}
