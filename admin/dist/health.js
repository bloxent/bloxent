// Whether what the panel stands on works, in plain words. It stands by itself: when another part of this page gets no answer, this one still does.
import { createElement as h } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Alert, Spinner, http, httpErrorToHuman } from '@pterodactyl/sdk';
import { Box, Command, Dot } from './ui.js';
import { ago, amount, has, list, nameOf, t } from './words.js';

const tones = { good: 'good', care: 'care', bad: 'bad', wait: 'off' };
const fixes = { queue_stands: 'sudo byp doctor --fix', files_shut: 'sudo byp doctor --fix', disk_little: null };

function words(name, say, values) {
    const key = `h_${name}_${say}`;
    const filled = { ...values, since: values.since && ago(values.since), free: values.free && amount(values.free), all: values.all && amount(values.all), names: values.names && list(values.names) };

    return t(has(key) ? key : `h_${say}`, filled);
}

function Check({ one }) {
    const fix = fixes[`${one.name}_${one.say}`];

    return h('li', { className: 'byp-row byp-check' }, h(Dot, { tone: tones[one.tone] ?? 'off', label: t(`tone_${one.tone}`) }),
        h('div', { className: 'byp-row-text' }, h('h3', {}, t(`h_${one.name}`)), h('p', {}, words(one.name, one.say, one.values)), h('p', { className: 'byp-soft' }, t(`h_${one.name}_about`)),
            fix && one.tone === 'bad' && h(Command, { text: fix })));
}

const Work = ({ one }) => h('li', { className: 'byp-row' },
    h('div', { className: 'byp-row-text' },
        h('p', {}, h('strong', {}, one.server ? t('workAt', { title: one.title, server: one.server }) : one.title), h('span', { className: 'byp-soft' }, nameOf({ id: one.extension, name: one.extension }))),
        one.text && h('p', { className: 'byp-soft' }, one.text)),
    one.progress !== null && h('span', { className: 'byp-soft byp-number' }, `${one.progress} %`));

export default function Health() {
    const { data, error, isPending, isFetching, refetch } = useQuery({
        queryKey: ['byteprint', 'health'], queryFn: () => http.get('/api/admin/extensions/byteprint/health', { timeout: 60000 }).then((answer) => answer.data), retry: false, staleTime: 0,
        // The test job needs a moment. Afterwards nobody has to be asked again.
        refetchInterval: ({ state }) => (state.data?.checks.some((one) => one.name === 'queue' && one.say === 'waits') ? 2000 : state.data?.works.length ? 5000 : false),
    });
    if (isPending) return h(Spinner, { centered: true });
    if (error) return h('div', { className: 'byp-stack' }, h(Alert, { type: 'danger' }, httpErrorToHuman(error)), h(Command, { text: 'sudo byp doctor', about: t('healthDown') }));
    const worst = ['bad', 'care'].find((tone) => data.checks.some((one) => one.tone === tone)) ?? 'good';

    return h('div', { className: 'byp-stack' },
        h('div', { className: 'byp-health-head' }, h('h2', { role: 'status' }, h(Dot, { tone: tones[worst] }), t(`health_${worst}`)),
            h('button', { type: 'button', className: 'byp-quiet byp-act', disabled: isFetching, 'aria-busy': isFetching, onClick: () => refetch() }, t('lookAgain'))),
        h(Box, {}, h('ul', { className: 'byp-list' }, data.checks.map((one) => h(Check, { key: one.name, one })))),
        h(Box, { title: t('workNow'), note: t('workNote') }, data.works.length ? h('ul', { className: 'byp-list' }, data.works.map((one, n) => h(Work, { key: n, one }))) : h('p', { className: 'byp-soft' }, t('workNone'))),
        h('p', { className: 'byp-soft byp-text' }, t('healthDown')));
}
