import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { toast as sonner } from 'sonner';

import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { type ChatMember, type ChatProfiled, type Meeting } from '@/wayfinder/pages';

import { meetingsApi, toast } from './api';
import { useTranslation } from './i18n';
import { PhoneIcon } from './icons';
import { type MeetingEvent, meetingOf, useMeetingEvents } from './realtime';
import { useRefusalToast } from './shown';
import { useRingtone } from './tones';

/** A call that rings for the reader, and who calls, as the application knows them. */
export type RingingCall = { meeting: Meeting; caller: ChatProfiled | null };

// How long a call rings, as the server's `RING_SECONDS`: it goes from the page then, should the event that ends it be
// lost. Counted from when the page shows it, as the reader's clock may differ from the server's.
const RINGS_FOR_MS = 45_000;

const VIBRATION = [400, 200, 400];
const VIBRATES_EVERY_MS = 2_000;

/**
 * The calls that ring for the reader, over every page: a window for the newest, with who calls and buttons to accept,
 * which opens the room, or to decline, and a toast with the same buttons for each. Closing the window leaves the
 * toast. A call goes away when it is answered elsewhere, rings out, the caller hangs up or takes the reader out.
 * `ringing` is the call that already rang when the page opened. `onEvent` hears every event of the reader's meetings,
 * for the application's banner of running meetings.
 */
export function IncomingCall({
    me,
    base,
    ringing = null,
    onEvent,
}: {
    me: ChatMember;
    base: string;
    ringing?: RingingCall | null;
    onEvent?: (event: MeetingEvent) => void;
}) {
    const refused = useRefusalToast();
    const [calls, setCalls] = useState<RingingCall[]>(ringing ? [ringing] : []);
    const [closed, setClosed] = useState<number[]>([]);
    const api = meetingsApi(base);

    const over = (id: number | undefined) => setCalls((calls) => calls.filter(({ meeting }) => meeting.id !== id));

    useMeetingEvents(me, (event) => {
        onEvent?.(event);
        if (event.name === 'MeetingCreated' && event.payload.meeting.kind === 'call') {
            const { meeting, by_profile: caller } = event.payload;
            setCalls((calls) => [{ meeting, caller }, ...calls.filter((call) => call.meeting.id !== meeting.id)]);
        } else if (endsRinging(event, me)) {
            over(meetingOf(event));
        }
    });

    useRingtone(calls.length > 0, api);
    useAttention(calls.length > 0);

    const answer = async (id: number, accepted: boolean) => {
        over(id);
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

    const shown = calls.find(({ meeting }) => !closed.includes(meeting.id));

    return (
        <>
            {calls.map((call) => (
                <RingingToast
                    key={call.meeting.id}
                    call={call}
                    onAnswer={(accepted) => void answer(call.meeting.id, accepted)}
                    onRangOut={() => over(call.meeting.id)}
                />
            ))}
            {shown && (
                <RingingWindow
                    key={shown.meeting.id}
                    call={shown}
                    onAnswer={(accepted) => void answer(shown.meeting.id, accepted)}
                    onClose={() => setClosed((closed) => [...closed, shown.meeting.id])}
                />
            )}
        </>
    );
}

/** Whether `event` says that its call no longer rings for `me`. */
function endsRinging(event: MeetingEvent, me: ChatMember): boolean {
    if (event.name === 'ParticipantRemoved') {
        const { member } = event.payload;
        return member.kind === me.kind && member.id === me.id;
    }
    return event.name === 'CallAnswered' || event.name === 'MeetingEnded';
}

type AnswerableCall = { call: RingingCall; onAnswer: (accepted: boolean) => void };

function RingingWindow({ call, onAnswer, onClose }: AnswerableCall & { onClose: () => void }) {
    const { t } = useTranslation();
    const name = call.caller?.name ?? t('meetings.someone');
    const picture = call.caller?.avatar_url;

    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent
                role="alertdialog"
                showCloseButton={false}
                // The window takes the focus, not a button: who is typing when it rings must not answer by it.
                onOpenAutoFocus={(event) => {
                    event.preventDefault();
                    (event.currentTarget as HTMLElement).focus();
                }}
                onInteractOutside={(event) => event.preventDefault()}
            >
                <DialogHeader className="items-center text-center">
                    <Avatar className="mb-3 size-24">
                        {picture && <AvatarImage src={picture} alt="" />}
                        <AvatarFallback aria-hidden className="text-3xl">
                            {Array.from(name)[0]?.toUpperCase()}
                        </AvatarFallback>
                    </Avatar>
                    <DialogTitle className="text-xl">{t('meetings.ringing.from', { name })}</DialogTitle>
                    <DialogDescription>{t('meetings.ringing.title')}</DialogDescription>
                </DialogHeader>
                <DialogFooter className="flex-row sm:justify-center">
                    <AnswerButtons className="h-12 flex-1" onAnswer={onAnswer} />
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}

/** Shows the call's toast for as long as it rings; the application's toaster draws it. */
function RingingToast({ call, onAnswer, onRangOut }: AnswerableCall & { onRangOut: () => void }) {
    const { t } = useTranslation();
    const name = call.caller?.name ?? t('meetings.someone');
    const toastId = `meetings-call-${call.meeting.id}`;

    useEffect(() => {
        sonner(t('meetings.ringing.from', { name }), {
            id: toastId,
            duration: Infinity,
            dismissible: false,
            // The open window takes the clicks from everything beside it, but not from its own toast.
            className: 'pointer-events-auto flex-wrap',
            action: (
                <div className="flex w-full gap-2">
                    <AnswerButtons className="flex-1" onAnswer={onAnswer} />
                </div>
            ),
        });
        return () => void sonner.dismiss(toastId);
    }, [toastId, name]);

    useEffect(() => {
        const rangOut = setTimeout(onRangOut, RINGS_FOR_MS);
        return () => clearTimeout(rangOut);
    }, [toastId]);

    return null;
}

function AnswerButtons({ className, onAnswer }: { className: string; onAnswer: (accepted: boolean) => void }) {
    const { t } = useTranslation();

    return (
        <>
            <Button type="button" className={className} onClick={() => onAnswer(true)}>
                <PhoneIcon />
                {t('meetings.ringing.accept')}
            </Button>
            <Button type="button" variant="destructive" className={className} onClick={() => onAnswer(false)}>
                <PhoneIcon hangUp />
                {t('meetings.ringing.decline')}
            </Button>
        </>
    );
}

/** Says in the tab's title that a call rings, and vibrates where the device can, while `rings`. */
function useAttention(rings: boolean) {
    const { t } = useTranslation();

    useEffect(() => {
        if (!rings) {
            return;
        }
        const before = document.title;
        document.title = `☎ ${t('meetings.ringing.title')}`;
        const vibrate = () => navigator.vibrate?.(VIBRATION);
        vibrate();
        const repeats = setInterval(vibrate, VIBRATES_EVERY_MS);
        return () => {
            clearInterval(repeats);
            navigator.vibrate?.(0);
            document.title = before;
        };
    }, [rings]);
}
