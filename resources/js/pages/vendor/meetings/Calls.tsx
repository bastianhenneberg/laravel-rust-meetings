import { Link, router } from '@inertiajs/react';
import { useEffect, useMemo, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty';
import { type MeetingPlacedCall, type PageProps } from '@/wayfinder/pages';

import { meetingsApi } from '../../../vendor/meetings/api';
import { PlaceCall, useCalling } from '../../../vendor/meetings/call';
import { PageHeader } from '../../../vendor/meetings/frame';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { useMeetingEvents } from '../../../vendor/meetings/realtime';
import { RingtoneSetting } from '../../../vendor/meetings/settings';
import { Shelves } from '../../../vendor/meetings/shelves';
import { byKey, nameOf, shownTime, useRefusalToast } from '../../../vendor/meetings/shown';

/** The reader's calls, the newest first, fifty at a time; those they missed are new until they opened this page. */
export default function Calls({
    me,
    calls,
    people,
    more,
    settings,
    people_url,
    base,
}: PageProps<'vendor/meetings/Calls'>) {
    const { t, locale } = useTranslation();
    const api = useMemo(() => meetingsApi(base), [base]);
    const names = useMemo(() => byKey(people), [people]);
    const [calling, setCalling] = useState(false);
    const callBack = useCalling(api);
    const refused = useRefusalToast();
    const last = calls.at(-1);
    const newest = calls.find((call) => call.is_unseen)?.meeting_id;

    // The page keeps showing which calls are new; the server only stops counting them.
    useEffect(() => {
        if (newest !== undefined) {
            api.seeCalls().catch(refused);
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps -- `refused` is made anew with every render.
    }, [api, newest]);

    useMeetingEvents(me, (event) => {
        if (event.name !== 'MissedCallsSeen') {
            router.reload({ only: ['calls', 'people', 'more'] });
        }
    });

    const nameIn = (call: MeetingPlacedCall) => (call.other ? nameOf(t, call.other, names) : t('meetings.someone'));

    return (
        <div className="grid gap-6">
            <PageHeader
                title={t('meetings.calls.title')}
                description={t('meetings.calls.description')}
                actions={
                    <>
                        <RingtoneSetting base={base} settings={settings} />
                        <Button type="button" variant="outline" onClick={() => setCalling(true)}>
                            {t('meetings.call.open')}
                        </Button>
                    </>
                }
            />
            <Shelves api={api} current="calls" />
            {calls.length === 0 ? (
                <Empty>
                    <EmptyHeader>
                        <EmptyTitle>{t('meetings.calls.none')}</EmptyTitle>
                        <EmptyDescription>{t('meetings.calls.none_description')}</EmptyDescription>
                    </EmptyHeader>
                </Empty>
            ) : (
                <ul className="divide-y rounded-lg border">
                    {calls.map((call) => {
                        const { other } = call;
                        return (
                            <li key={call.meeting_id} className="flex flex-wrap items-center gap-x-4 gap-y-2 p-3">
                                <div className="grid min-w-0 flex-1 gap-0.5">
                                    <Link
                                        href={api.meetingUrl(call.meeting_id)}
                                        className="truncate font-medium hover:underline"
                                    >
                                        {nameIn(call)}
                                    </Link>
                                    <span className="text-sm text-muted-foreground">
                                        {t(`meetings.calls.${call.direction}.${call.outcome ?? 'accepted'}`)}
                                        {' · '}
                                        {shownTime(locale, call.called_at)}
                                    </span>
                                </div>
                                {call.is_unseen && <Badge>{t('meetings.calls.new')}</Badge>}
                                {other && call.outcome !== 'ringing' && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        aria-label={t('meetings.calls.call', { name: nameIn(call) })}
                                        onClick={() => void callBack(other)}
                                    >
                                        {t('meetings.call.open')}
                                    </Button>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}
            {more && last && (
                <Button asChild variant="outline" className="justify-self-start">
                    <Link href={`${api.callsUrl}?before=${last.meeting_id}`}>{t('meetings.calls.older')}</Link>
                </Button>
            )}
            <PlaceCall api={api} peopleUrl={people_url} open={calling} onOpenChange={setCalling} />
        </div>
    );
}
