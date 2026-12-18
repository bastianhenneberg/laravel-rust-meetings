import { Link, router } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import { type Meeting, type MeetingShelf, type PageProps } from '@/wayfinder/pages';

import { meetingsApi } from '../../../vendor/meetings/api';
import { PlaceCall } from '../../../vendor/meetings/call';
import { PageHeader } from '../../../vendor/meetings/frame';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { useMeetingEvents } from '../../../vendor/meetings/realtime';
import { useJoin } from '../../../vendor/meetings/running';
import { ScheduleMeeting } from '../../../vendor/meetings/schedule';
import { byKey, heldTime, meetingName, plannedTime } from '../../../vendor/meetings/shown';

const SHELVES: MeetingShelf[] = ['open', 'running', 'past'];

/** How many meetings the server sends at a time, as the crate's `PER_PAGE`: a full page may have more after it. */
const PER_PAGE = 50;

/** The reader's meetings on one shelf, the newest first, fifty at a time. */
export default function Index({
    me,
    shelf,
    meetings,
    people,
    abilities,
    people_url,
    base,
}: PageProps<'vendor/meetings/Index'>) {
    const { t, locale } = useTranslation();
    const api = useMemo(() => meetingsApi(base), [base]);
    const names = useMemo(() => byKey(people), [people]);
    const join = useJoin(base);
    const [scheduling, setScheduling] = useState(false);
    const [calling, setCalling] = useState(false);
    const last = meetings.at(-1);

    useMeetingEvents(me, () => router.reload({ only: ['meetings', 'people'] }));

    const state = (meeting: Meeting) => {
        if (meeting.ended_at) {
            return <Badge variant="outline">{t('meetings.ended')}</Badge>;
        }
        if (meeting.started_at) {
            return <Badge>{t('meetings.running')}</Badge>;
        }
        return null;
    };

    return (
        <div className="grid gap-6">
            <PageHeader
                title={t('meetings.title')}
                description={t('meetings.description')}
                actions={
                    <div className="flex flex-wrap gap-2">
                        {abilities.includes('manage_recordings') && (
                            <Button asChild variant="ghost">
                                <Link href={api.recordingsUrl}>{t('meetings.kept.all')}</Link>
                            </Button>
                        )}
                        <Button type="button" variant="outline" onClick={() => setCalling(true)}>
                            {t('meetings.call.open')}
                        </Button>
                        {abilities.includes('schedule') && (
                            <Button type="button" onClick={() => setScheduling(true)}>
                                {t('meetings.schedule.open')}
                            </Button>
                        )}
                    </div>
                }
            />
            <nav aria-label={t('meetings.shelves.label')} className="flex flex-wrap gap-2">
                {SHELVES.map((each) => (
                    <Button key={each} asChild variant={each === shelf ? 'secondary' : 'ghost'} size="sm">
                        <Link
                            href={each === 'open' ? base : `${base}?shelf=${each}`}
                            aria-current={each === shelf ? 'page' : undefined}
                        >
                            {t(`meetings.shelves.${each}`)}
                        </Link>
                    </Button>
                ))}
            </nav>
            {meetings.length === 0 ? (
                <Empty>
                    <EmptyHeader>
                        <EmptyTitle>{t(`meetings.empty.${shelf}`)}</EmptyTitle>
                        <EmptyDescription>{t('meetings.empty.description')}</EmptyDescription>
                    </EmptyHeader>
                </Empty>
            ) : (
                <ul className="divide-y rounded-lg border">
                    {meetings.map((meeting) => (
                        <li key={meeting.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 p-3">
                            <div className="grid min-w-0 flex-1 gap-0.5">
                                <Link
                                    href={api.meetingUrl(meeting.id)}
                                    className="truncate font-medium hover:underline"
                                >
                                    {meetingName(t, meeting, names)}
                                </Link>
                                <span className="text-sm text-muted-foreground">
                                    {t(`meetings.kinds.${meeting.kind}`)}
                                    {' · '}
                                    {meeting.kind === 'scheduled'
                                        ? plannedTime(t, locale, meeting)
                                        : heldTime(locale, meeting)}
                                </span>
                            </div>
                            {state(meeting)}
                            {!meeting.ended_at && (meeting.started_at || meeting.kind !== 'call') && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={meeting.started_at ? 'default' : 'outline'}
                                    onClick={() => void join(meeting)}
                                >
                                    {t('meetings.join')}
                                </Button>
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {last && meetings.length >= PER_PAGE && (
                <div>
                    <Button asChild variant="outline">
                        <Link href={`${base}?shelf=${shelf}&before=${last.id}`}>{t('meetings.more')}</Link>
                    </Button>
                </div>
            )}
            <PlaceCall api={api} peopleUrl={people_url} open={calling} onOpenChange={setCalling} />
            {abilities.includes('schedule') && (
                <ScheduleMeeting
                    api={api}
                    peopleUrl={people_url}
                    mayInviteGuests={abilities.includes('invite_guests')}
                    mayRecord={abilities.includes('record')}
                    open={scheduling}
                    onOpenChange={setScheduling}
                />
            )}
        </div>
    );
}
