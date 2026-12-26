import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';
import { type ChatMember, type ChatProfiled, type Meeting } from '@/wayfinder/pages';

import { meetingsApi, toast } from './api';
import { useTranslation } from './i18n';
import { PhoneIcon } from './icons';
import { type MeetingEvent, meetingOf, useMeetingEvents } from './realtime';
import { useRefusalToast } from './shown';
import { useRingtone } from './tones';

/** A call that rings for the reader, and who calls, as the application knows them. */
export type RingingCall = { meeting: Meeting; caller: ChatProfiled | null };

type Ringing = RingingCall & { until: number };

// How long a call rings, as the server's `RING_SECONDS`: the overlay goes then, should the event that ends it be lost.
const RINGS_FOR_MS = 45_000;

/**
 * The call that rings for the reader, over every page: who calls, and buttons to accept, which opens the room, or to
 * decline. It goes away when the call is answered elsewhere, rings out or the caller hangs up. `ringing` is the call
 * that already rang when the page opened. `onEvent` hears every event of the reader's meetings, for the application's
 * banner of running meetings.
 */
export function IncomingCall({
    me,
    base,
    ringing: rang = null,
    onEvent,
}: {
    me: ChatMember;
    base: string;
    ringing?: RingingCall | null;
    onEvent?: (event: MeetingEvent) => void;
}) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const [ringing, setRinging] = useState<Ringing | null>(() =>
        rang ? { ...rang, until: Date.parse(rang.meeting.created_at) + RINGS_FOR_MS } : null,
    );
    const api = meetingsApi(base);

    useMeetingEvents(me, (event) => {
        onEvent?.(event);
        if (event.name === 'MeetingCreated' && event.payload.meeting.kind === 'call') {
            setRinging({
                meeting: event.payload.meeting,
                caller: event.payload.by_profile ?? null,
                until: Date.now() + RINGS_FOR_MS,
            });
        } else if (
            ringing &&
            (event.name === 'CallAnswered' || event.name === 'MeetingEnded') &&
            meetingOf(event) === ringing.meeting.id
        ) {
            setRinging(null);
        }
    });

    useRingtone(ringing !== null, api);

    useEffect(() => {
        if (!ringing) {
            return;
        }
        const before = document.title;
        document.title = `☎ ${t('meetings.ringing.title')}`;
        navigator.vibrate?.([400, 200, 400]);
        const rangOut = setTimeout(() => setRinging(null), Math.max(0, ringing.until - Date.now()));
        return () => {
            clearTimeout(rangOut);
            document.title = before;
        };
    }, [ringing]);

    if (!ringing) {
        return null;
    }
    const id = ringing.meeting.id;
    const name = ringing.caller?.name ?? t('meetings.someone');

    const answer = async (accepted: boolean) => {
        setRinging(null);
        try {
            await api.answer(id, accepted ? 'accept' : 'decline');
            if (accepted) {
                router.visit(api.roomUrl(id));
            } else {
                toast('success', 'meetings.toasts.declined');
            }
        } catch (error) {
            refused(error);
        }
    };

    return (
        <div
            role="alertdialog"
            aria-modal="false"
            aria-labelledby="meetings-ringing-title"
            aria-describedby="meetings-ringing-from"
            className="fixed inset-x-3 top-3 z-50 mx-auto grid max-w-sm gap-3 rounded-lg border bg-background p-4 shadow-lg"
        >
            <div className="grid gap-1">
                <h2 id="meetings-ringing-title" className="font-medium">
                    {t('meetings.ringing.title')}
                </h2>
                <p id="meetings-ringing-from" className="text-sm text-muted-foreground">
                    {t('meetings.ringing.from', { name })}
                </p>
            </div>
            <div className="flex gap-2">
                <Button type="button" className="flex-1" onClick={() => void answer(true)}>
                    <PhoneIcon />
                    {t('meetings.ringing.accept')}
                </Button>
                <Button type="button" variant="destructive" className="flex-1" onClick={() => void answer(false)}>
                    <PhoneIcon hangUp />
                    {t('meetings.ringing.decline')}
                </Button>
            </div>
        </div>
    );
}
