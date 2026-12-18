import { router } from '@inertiajs/react';
import { type FormEvent, useMemo, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { type PageProps } from '@/wayfinder/pages';

import { type MeetingsApi, meetingsApi, memberKey, toast } from '../../../vendor/meetings/api';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { RecordIcon } from '../../../vendor/meetings/icons';
import { Guests, Participants } from '../../../vendor/meetings/people';
import { meetingOf, useMeetingEvents } from '../../../vendor/meetings/realtime';
import { answersRecording } from '../../../vendor/meetings/recording';
import { MeetingRoom } from '../../../vendor/meetings/room';
import { byKey, meetingName, nameOf, useRefusalToast } from '../../../vendor/meetings/shown';
import { useMeetingSlots } from '../../../vendor/meetings/slots';

/** Where the first message of a call is written: the call has no chat until then. */
function FirstMessage({ meetingId, api, onSent }: { meetingId: number; api: MeetingsApi; onSent: () => void }) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const [body, setBody] = useState('');
    const [sending, setSending] = useState(false);

    const send = async (event: FormEvent) => {
        event.preventDefault();
        setSending(true);
        try {
            await api.write(meetingId, body);
            onSent();
        } catch (error) {
            refused(error);
        } finally {
            setSending(false);
        }
    };

    return (
        <form className="grid gap-2" onSubmit={(event) => void send(event)}>
            <p className="text-sm text-muted-foreground">{t('meetings.room.first_message')}</p>
            <div className="flex gap-2">
                <Input
                    aria-label={t('meetings.room.message')}
                    value={body}
                    onChange={(event) => setBody(event.target.value)}
                />
                <Button type="submit" disabled={sending || body.trim() === ''}>
                    {t('meetings.room.send')}
                </Button>
            </div>
        </form>
    );
}

/** A host's button that ends the meeting for everyone, once they say so again beside it. */
function EndForEveryone({ onEnd }: { onEnd: () => void }) {
    const { t } = useTranslation();
    const [asking, setAsking] = useState(false);
    if (!asking) {
        return (
            <Button type="button" variant="outline" onClick={() => setAsking(true)}>
                {t('meetings.show.end')}
            </Button>
        );
    }
    return (
        <div
            role="group"
            aria-label={t('meetings.show.end_confirm')}
            className="flex w-full flex-wrap items-center justify-center gap-2 text-sm"
        >
            <span>{t('meetings.show.end_confirm')}</span>
            <Button
                type="button"
                variant="destructive"
                onClick={() => {
                    setAsking(false);
                    onEnd();
                }}
            >
                {t('meetings.show.end')}
            </Button>
            <Button type="button" variant="outline" onClick={() => setAsking(false)}>
                {t('meetings.cancel')}
            </Button>
        </div>
    );
}

/** A host's button that starts and stops the recording. */
function RecordMeeting({ running, onRecord }: { running: boolean; onRecord: (on: boolean) => Promise<void> }) {
    const { t } = useTranslation();
    const [sending, setSending] = useState(false);
    return (
        <Button
            type="button"
            variant="outline"
            disabled={sending}
            onClick={() => {
                setSending(true);
                void onRecord(!running).finally(() => setSending(false));
            }}
        >
            <RecordIcon />
            {running ? t('meetings.recording.stop') : t('meetings.recording.start')}
        </Button>
    );
}

/** The room of a meeting, with its chat and its people beside the videos. */
export default function Room({
    me,
    present,
    people,
    abilities,
    base,
    privacy_notice_url,
    chat,
}: PageProps<'vendor/meetings/Room'>) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const { chatPanel } = useMeetingSlots();
    const api = useMemo(() => meetingsApi(base), [base]);
    const profiles = useMemo(() => byKey(people), [people]);
    const names = useMemo(
        () =>
            Object.fromEntries(
                present.participants.map((each) => [memberKey(each.member), nameOf(t, each.member, profiles)]),
            ),
        [present.participants, profiles],
    );
    const { meeting, guests } = present;
    const hosts = guests !== null;
    const waiting = (guests ?? []).filter((guest) => guest.state === 'waiting').map((guest) => guest.name);
    const reload = () => router.reload({ only: ['present', 'people'] });
    const reloadChat = () => router.reload({ only: ['present', 'chat'] });
    const toMeeting = () => router.visit(api.meetingUrl(meeting.id));

    useMeetingEvents(me, (event) => {
        if (meetingOf(event) !== meeting.id) {
            return;
        }
        if (event.name === 'MeetingEnded') {
            // Who ended it was told and sent on already.
            if (event.payload.by && memberKey(event.payload.by) === memberKey(me)) {
                return;
            }
            toast('success', 'meetings.toasts.ended_by_host');
            toMeeting();
            return;
        }
        if (event.name === 'ChatOpened') {
            reloadChat();
            return;
        }
        if (event.name === 'RecordingUnavailable') {
            toast('error', 'meetings.toasts.recording_unavailable');
            return;
        }
        if (event.name === 'RecordingResumed') {
            toast('success', 'meetings.toasts.recording_resumed');
            return;
        }
        // The room itself tells everyone that it is recorded, so their pages needn't ask the server all at once.
        if (event.name === 'ConsentChanged' && event.payload.attendee !== memberKey(me)) {
            return;
        }
        if ((event.name === 'RecordingStarted' || event.name === 'RecordingEnded') && !hosts) {
            return;
        }
        reload();
    });

    const running = present.recording?.state === 'running';
    const record = async (on: boolean) => {
        try {
            await (on ? api.startRecording(meeting.id) : api.stopRecording(meeting.id));
            toast('success', on ? 'meetings.toasts.recording_started' : 'meetings.toasts.recording_stopped');
            reload();
        } catch (error) {
            refused(error);
        }
    };

    const end = async () => {
        try {
            await api.end(meeting.id);
            toast('success', 'meetings.toasts.ended');
            toMeeting();
        } catch (error) {
            refused(error);
        }
    };

    return (
        <div className="h-[calc(100dvh-8rem)] min-h-96">
            <h1 className="sr-only">{meetingName(t, meeting, profiles)}</h1>
            <MeetingRoom
                title={meetingName(t, meeting, profiles)}
                join={() => api.token(meeting.id)}
                names={names}
                onLeft={toMeeting}
                waiting={waiting}
                recording={{
                    answer: present.recording_answer,
                    onAnswer: answersRecording(api, present, reload),
                    privacyNoticeUrl: privacy_notice_url,
                }}
                panels={{
                    chat: !abilities.includes('chat') ? undefined : chat === undefined ? (
                        <p className="text-sm text-muted-foreground">{t('meetings.loading')}</p>
                    ) : chat && chatPanel ? (
                        chatPanel(chat)
                    ) : meeting.kind === 'call' && meeting.conversation_id === null ? (
                        <FirstMessage meetingId={meeting.id} api={api} onSent={reloadChat} />
                    ) : (
                        meeting.conversation_id !== null && (
                            <p className="text-sm text-muted-foreground">{t('meetings.room.no_chat')}</p>
                        )
                    ),
                    people: (recorded) => (
                        <div className="grid gap-4">
                            <Participants
                                present={present}
                                names={profiles}
                                me={me}
                                hosts={hosts}
                                api={api}
                                recorded={recorded}
                                onChanged={reload}
                            />
                            {hosts && meeting.allows_guests && guests && (
                                <Guests
                                    meetingId={meeting.id}
                                    guests={guests}
                                    api={api}
                                    recorded={recorded}
                                    onChanged={reload}
                                />
                            )}
                        </div>
                    ),
                }}
                hostActions={
                    hosts && (
                        <>
                            {/* Whoever hosts may stop a recording; starting one takes the right to record. */}
                            {(running || (meeting.allows_recording && abilities.includes('record'))) && (
                                <RecordMeeting running={running} onRecord={record} />
                            )}
                            <EndForEveryone onEnd={() => void end()} />
                        </>
                    )
                }
            />
        </div>
    );
}
