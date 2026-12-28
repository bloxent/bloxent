// This file runs in the panel as it is: no build, no Node, no packages.
// h('div', { className: 'x' }, 'text') is what <div className="x">text</div> becomes.
import { createElement as h, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Card, Input, ServerContentBlock, Spinner, definePterodactylExtension, http, httpErrorToHuman, useCurrentServer, useExtensionTranslation } from '@pterodactyl/sdk';

function Page() {
    const server = useCurrentServer((one) => one.attributes);
    // The words are in resources/lang/<language>/ui.php.
    const { t, ready } = useExtensionTranslation('ui');
    const [text, setText] = useState('');
    const queries = useQueryClient();
    const key = ['__ID__', server?.uuid];
    const address = `/api/client/servers/${server?.uuid}/extensions/__ID__/notes`;
    const { data, error } = useQuery({ queryKey: key, queryFn: () => http.get(address).then((answer) => answer.data) });
    const again = { onSuccess: () => queries.invalidateQueries({ queryKey: key }) };
    const add = useMutation({ mutationFn: () => http.post(address, { text }).then(() => setText('')), ...again });
    const remove = useMutation({ mutationFn: (id) => http.delete(`${address}/${id}`), ...again });
    const problem = error ?? add.error ?? remove.error;
    if (!ready || (!data && !problem)) return h(Spinner);

    return h(ServerContentBlock, { title: t('menu') },
        problem && h(Alert, { type: 'danger' }, httpErrorToHuman(problem)),
        h(Card, { title: t('count', { server: server?.name ?? '' }) },
            data?.edit && h('form', { style: { display: 'flex', gap: '0.5rem' }, onSubmit: (event) => { event.preventDefault(); add.mutate(); } },
                h(Input, { 'aria-label': t('new'), placeholder: t('new'), value: text, maxLength: 500, required: true, onChange: (event) => setText(event.target.value) }),
                h(Button, { type: 'submit', disabled: add.isPending || !text.trim() }, t('add')),
            ),
            data?.notes.length === 0 && h('p', null, t('empty')),
            data?.notes.map((note) => h('div', { key: note.id, style: { display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '1rem', marginTop: '0.5rem' } },
                h('span', { style: { minWidth: 0, overflowWrap: 'anywhere' } }, note.text),
                data.edit && h(Button, { isSecondary: true, disabled: remove.isPending, onClick: () => remove.mutate(note.id) }, t('delete')),
            )),
        ),
    );
}

export default definePterodactylExtension({
    setup({ screens }) {
        // "main" is the screen declared in extension.json.
        screens.register('main', () => Promise.resolve({ default: Page }));
    },
});
