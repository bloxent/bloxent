import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Card, Input, ServerContentBlock, Spinner, http, httpErrorToHuman, useCurrentServer, useExtensionTranslation } from '@pterodactyl/sdk';

type Note = { id: number; text: string };

export default function Notes() {
    const server = useCurrentServer((one) => one.attributes);
    const { t, ready } = useExtensionTranslation('ui');
    const [text, setText] = useState('');
    const queries = useQueryClient();
    const key = ['{identifier}', server?.uuid];
    const address = `/api/client/servers/${server?.uuid}/extensions/{identifier}/notes`;
    const { data, error } = useQuery({
        queryKey: key,
        queryFn: () => http.get<{ notes: Note[]; edit: boolean }>(address).then((answer) => answer.data),
    });
    const again = { onSuccess: () => queries.invalidateQueries({ queryKey: key }) };
    const add = useMutation({ mutationFn: () => http.post(address, { text }).then(() => setText('')), ...again });
    const remove = useMutation({ mutationFn: (id: number) => http.delete(`${address}/${id}`), ...again });
    const problem = error ?? add.error ?? remove.error;

    if (!ready || (!data && !problem)) return <Spinner />;

    return (
        <ServerContentBlock title={t('menu')}>
            {problem && <Alert type='danger'>{httpErrorToHuman(problem)}</Alert>}
            <Card title={t('count', { server: server?.name ?? '' })}>
                {data?.edit && (
                    <form className='mb-4 flex gap-2' onSubmit={(event) => { event.preventDefault(); add.mutate(); }}>
                        <Input aria-label={t('new')} placeholder={t('new')} value={text} maxLength={500} required onChange={(event) => setText(event.target.value)} />
                        <Button type='submit' disabled={add.isPending || !text.trim()}>{t('add')}</Button>
                    </form>
                )}
                {data?.notes.length === 0 && <p className='text-muted-foreground'>{t('empty')}</p>}
                {data?.notes.map((note) => (
                    <div key={note.id} className='flex items-center justify-between gap-4 border-t border-border py-2'>
                        <span className='min-w-0 break-words'>{note.text}</span>
                        {data.edit && <Button isSecondary disabled={remove.isPending} onClick={() => remove.mutate(note.id)}>{t('delete')}</Button>}
                    </div>
                ))}
            </Card>
        </ServerContentBlock>
    );
}
