import { Link, router } from '@inertiajs/react';
import { useMemo } from 'react';

import { Button } from '@/components/ui/button';
import { type PageProps } from '@/wayfinder/pages';

import { meetingsApi } from '../../../vendor/meetings/api';
import { PageHeader } from '../../../vendor/meetings/frame';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { KeptRecordings } from '../../../vendor/meetings/kept';

/** The recordings of every meeting, for whoever manages them: to listen to, download and delete, fifty at a time. */
export default function Recordings({
    recordings,
    meetings,
    people,
    more,
    base,
}: PageProps<'vendor/meetings/Recordings'>) {
    const { t } = useTranslation();
    const api = useMemo(() => meetingsApi(base), [base]);
    const last = recordings.at(-1);
    const nameOf = (attendee: string) =>
        attendee.startsWith('g:')
            ? t('meetings.guest')
            : (people.find(
                  (person) => `${person.member.kind === 'person' ? 'p' : 'a'}:${person.member.id}` === attendee,
              )?.name ?? t('meetings.someone'));
    const titleOf = (id: number) => {
        const meeting = meetings.find((each) => each.id === id);
        return meeting?.title ?? (meeting ? t(`meetings.kinds.${meeting.kind}`) : `#${id}`);
    };

    return (
        <div className="grid gap-6">
            <PageHeader title={t('meetings.kept.all')} description={t('meetings.kept.all_description')} />
            {recordings.length === 0 ? (
                <p className="text-sm text-muted-foreground">{t('meetings.kept.none')}</p>
            ) : (
                <ul className="grid gap-6">
                    {recordings.map((recording) => (
                        <li key={recording.id} className="grid gap-2">
                            <h2 className="font-medium">
                                {t('meetings.kept.meeting', { name: titleOf(recording.meeting_id) })}
                            </h2>
                            <KeptRecordings
                                recordings={[recording]}
                                api={api}
                                nameOf={nameOf}
                                onChanged={() => router.reload()}
                            />
                        </li>
                    ))}
                </ul>
            )}
            {more && last && (
                <Button asChild variant="outline" className="justify-self-start">
                    <Link href={`${api.recordingsUrl}?before=${last.id}`}>{t('meetings.kept.older')}</Link>
                </Button>
            )}
        </div>
    );
}
