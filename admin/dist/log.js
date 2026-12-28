// The panel's own log. The panel takes every secret out before it sends anything.
import { createElement as h, useDeferredValue, useState } from 'react';
import { useInfiniteQuery } from '@tanstack/react-query';
import { Alert, Spinner, http, httpErrorToHuman } from '@pterodactyl/sdk';
import { Search } from './home.js';
import { Dot, copy } from './ui.js';
import { amount, t } from './words.js';

const tones = { emergency: 'bad', alert: 'bad', critical: 'bad', error: 'bad', warning: 'care' };
const levels = ['all', 'warning', 'error'];

function Entry({ one }) {
    const text = one.hidden ? t('why_unclean') : one.text;
    const whole = [`[${one.time ?? ''}] ${one.level ?? ''}`, text, one.more].filter(Boolean).join('\n');

    return h('li', { className: 'byp-row byp-entry' }, h(Dot, { tone: tones[one.level] ?? 'off', label: one.level ?? undefined }),
        h('div', { className: 'byp-row-text' },
            one.time && h('p', { className: 'byp-soft' }, h('bdi', {}, one.time), one.level && h('bdi', {}, one.level)),
            h('p', { dir: one.hidden ? undefined : 'ltr', className: 'byp-entry-text' }, text),
            one.more && h('details', { className: 'byp-details' }, h('summary', {}, t('technical')), h('pre', { dir: 'ltr', tabIndex: 0 }, one.more))),
        h('button', { type: 'button', className: 'byp-quiet', onClick: () => copy(whole) }, t('copy')));
}

export default function Log() {
    const [file, setFile] = useState(null);
    const [level, setLevel] = useState('all');
    const [typed, setTyped] = useState('');
    const words = useDeferredValue(typed.trim());
    const { data, error, isPending, isFetching, isFetchingNextPage, fetchNextPage, hasNextPage, refetch } = useInfiniteQuery({
        queryKey: ['byteprint', 'log', file, level, words], initialPageParam: null, retry: false, staleTime: 0, placeholderData: (old) => old,
        queryFn: ({ pageParam, signal }) => http.get('/api/admin/extensions/byteprint/log', { signal, timeout: 60000, params: { file, level, words: words || null, before: pageParam } }).then((answer) => answer.data),
        getNextPageParam: (last) => last.before ?? undefined,
    });
    if (isPending) return h(Spinner, { centered: true });
    const pages = data?.pages ?? [];
    const [first] = pages;
    const rows = pages.flatMap((page) => page.rows);
    const pick = (label, value, set, all) => h('label', { className: 'byp-pick' }, h('span', { className: 'byp-soft' }, label), h('select', { value, onChange: (event) => set(event.target.value) }, all.map(([key, text]) => h('option', { key, value: key }, text))));

    return h('div', { className: 'byp-stack' },
        h(Search, { value: typed, onChange: setTyped, label: t('logSearch') }),
        first?.files.length > 0 && h('div', { className: 'byp-picks' },
            pick(t('logFile'), file ?? first.file ?? '', setFile, first.files.map((one) => [one.name, `${one.name} (${amount(one.size)})`])),
            pick(t('logShow'), level, setLevel, levels.map((name) => [name, t(`level_${name}`)])),
            h('button', { type: 'button', className: 'byp-quiet byp-act', disabled: isFetching, 'aria-busy': isFetching, onClick: () => refetch() }, t('lookAgain'))),
        h('p', { className: 'byp-soft byp-text' }, t('logHidden')),
        error && h(Alert, { type: 'danger' }, httpErrorToHuman(error)),
        first && (first.gone ? h('p', { className: 'byp-soft' }, t('logGone')) : first.files.length === 0 ? h('p', { className: 'byp-soft' }, t('logNone'))
            : rows.length === 0 ? h('p', { className: 'byp-soft', role: 'status' }, t(hasNextPage ? 'logFurther' : words || level !== 'all' ? 'nothingFound' : 'logEmpty'))
                : h('ul', { className: 'byp-list byp-box' }, rows.map((one) => h(Entry, { key: one.at, one })))),
        hasNextPage && h('button', { type: 'button', className: 'byp-quiet byp-older', disabled: isFetchingNextPage, 'aria-busy': isFetchingNextPage, onClick: () => fetchNextPage() }, t(rows.length ? 'logOlder' : 'logBack')));
}
