import { router } from '@inertiajs/react';
import { type FormEvent, useMemo, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { type ChatMember, type MeetingRecords, type PageProps } from '@/wayfinder/pages';

import { type MeetingsApi, meetingsApi, memberKey, toast } from '../../../vendor/meetings/api';
import { rememberHangUp } from '../../../vendor/meetings/call';
import { type MessageKey, useTranslation } from '../../../vendor/meetings/i18n';
import { RecordIcon } from '../../../vendor/meetings/icons';
import { Guests, Participants } from '../../../vendor/meetings/people';
import { meetingOf, useMeetingEvents } from '../../../vendor/meetings/realtime';
import { answers } from '../../../vendor/meetings/recording';
import { MeetingRoom } from '../../../vendor/meetings/room';
import { byKey, meetingName, nameOf, useRefusalToast } from '../../../vendor/meetings/shown';
import { useMeetingSlots } from '../../../vendor/meetings/slots';
import { useRingback } from '../../../vendor/meetings/tones';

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

const RECORDS: { records: MeetingRecords; label: MessageKey; explained: MessageKey }[] = [
    {
        records: 'sound',
        label: 'meetings.recording.records.sound',
        explained: 'meetings.recording.records.sound_explained',
    },
    {
        records: 'transcript',
        label: 'meetings.recording.records.transcript',
        explained: 'meetings.recording.records.transcript_explained',
    },
    {
        records: 'sound_and_transcript',
        label: 'meetings.recording.records.sound_and_transcript',
        explained: 'meetings.recording.records.sound_and_transcript_explained',
    },
];

/**
 * The button that starts and stops the recording. Where transcripts are possible, the reader first chooses what it
 * keeps: the sound, a transcript, or both; everyone is asked only about that.
 */
function RecordMeeting({
    running,
    canTranscribe,
    onRecord,
}: {
    running: boolean;
    canTranscribe: boolean;
    onRecord: (records: MeetingRecords | null) => Promise<void>;
}) {
    const { t } = useTranslation();
    const [sending, setSending] = useState(false);
    const [choosing, setChoosing] = useState(false);
    const send = (chosen: MeetingRecords | null) => {
        setSending(true);
        setChoosing(false);
        void onRecord(chosen).finally(() => setSending(false));
    };
    return (
        <>
            <Button
                type="button"
                variant="outline"
                disabled={sending}
                onClick={() => (running ? send(null) : canTranscribe ? setChoosing(true) : send('sound'))}
            >
                <RecordIcon />
                {running ? t('meetings.recording.stop') : t('meetings.recording.start')}
            </Button>
            <Dialog open={choosing} onOpenChange={setChoosing}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('meetings.recording.records.title')}</DialogTitle>
                        <DialogDescription>{t('meetings.recording.records.description')}</DialogDescription>
                    </DialogHeader>
                    <div className="grid gap-2">
                        {RECORDS.map((each) => (
                            <Button
                                key={each.records}
                                type="button"
                                variant="outline"
                                className="h-auto flex-col items-start gap-1 py-3 text-left whitespace-normal"
                                onClick={() => send(each.records)}
                            >
                                <span className="font-medium">{t(each.label)}</span>
                                <span className="font-normal text-muted-foreground">{t(each.explained)}</span>
                            </Button>
                        ))}
                    </div>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setChoosing(false)}>
                            {t('meetings.cancel')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}

/**
 * The button that starts the recording of a meeting scheduled without one: it first asks the host whether the meeting may
 * be recorded at all.
 */
function AllowRecording({ onAllow }: { onAllow: () => Promise<void> }) {
    const { t } = useTranslation();
    const [asking, setAsking] = useState(false);
    const [sending, setSending] = useState(false);
    const allow = () => {
        setSending(true);
        void onAllow().finally(() => {
            setSending(false);
            setAsking(false);
        });
    };
    return (
        <>
            <Button type="button" variant="outline" onClick={() => setAsking(true)}>
                <RecordIcon />
                {t('meetings.recording.start')}
            </Button>
            <Dialog open={asking} onOpenChange={setAsking}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('meetings.recording.allow_question')}</DialogTitle>
                        <DialogDescription>{t('meetings.recording.allow_explained')}</DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setAsking(false)}>
                            {t('meetings.cancel')}
                        </Button>
                        <Button type="button" disabled={sending} onClick={allow}>
                            {t('meetings.recording.allow')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}

/** Where a recording runs that someone else started: it says who did, and stops it once the reader says so again. */
function RunningRecording({ starter, onStop }: { starter: string; onStop: () => Promise<void> }) {
    const { t } = useTranslation();
    const [shown, setShown] = useState(false);
    const [sending, setSending] = useState(false);
    const stop = () => {
        setSending(true);
        void onStop().finally(() => {
            setSending(false);
            setShown(false);
        });
    };
    return (
        <>
            <Button type="button" variant="outline" onClick={() => setShown(true)}>
                <RecordIcon />
                {t('meetings.recording.runs')}
            </Button>
            <Dialog open={shown} onOpenChange={setShown}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('meetings.recording.runs')}</DialogTitle>
                        <DialogDescription>
                            {t('meetings.recording.runs_explained', { name: starter })}
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setShown(false)}>
                            {t('meetings.cancel')}
                        </Button>
                        <Button type="button" variant="destructive" disabled={sending} onClick={stop}>
                            {t('meetings.recording.stop')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}

/** Says whom the call rings for, with the ringback while it is shown, and hangs up. */
function Ringing({ name, onHangUp }: { name: string; onHangUp: () => void }) {
    const { t } = useTranslation();
    useRingback();
    return (
        <div className="mt-3 flex flex-col items-center gap-2">
            <p className="text-center text-sm text-muted-foreground">{t('meetings.room.ringing', { name })}</p>
            <Button type="button" variant="destructive" onClick={onHangUp}>
                {t('meetings.room.hang_up')}
            </Button>
        </div>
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
    can_transcribe,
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
    const mayRecord = abilities.includes('record');
    // Whoever hosts may stop a recording; starting one takes the right to record. In a call or a huddle, the right alone
    // is enough for both.
    const recording = hosts || (meeting.kind !== 'scheduled' && mayRecord);
    const ringing =
        meeting.kind === 'call'
            ? present.participants.find(
                  (each) => each.call_state === 'ringing' && memberKey(each.member) !== memberKey(me),
              )
            : undefined;
    const waiting = (guests ?? []).filter((guest) => guest.state === 'waiting').map((guest) => guest.name);
    // The way to the meeting's page is taken once: the end of a meeting closes its room on the media server too, and the
    // events of its recording follow right after. A second visit would cancel the first, a reload ask for a room that
    // is gone.
    const leaving = useRef(false);
    // A call nobody answered says so when it is; its end then needs no second word.
    const toldUnanswered = useRef(false);
    const reloadOnly = (only: string[]) => {
        if (!leaving.current) {
            router.reload({ only });
        }
    };
    const reload = () => reloadOnly(['present', 'people']);
    const reloadChat = () => reloadOnly(['present', 'chat']);
    const toMeeting = () => {
        if (leaving.current) {
            return;
        }
        leaving.current = true;
        router.visit(api.meetingUrl(meeting.id));
    };

    const tellEnd = (by: ChatMember | null) => {
        if (meeting.kind !== 'call') {
            toast('success', 'meetings.toasts.ended_by_host');
        } else if (by) {
            toast('success', 'meetings.toasts.call_ended_by', { name: names[memberKey(by)] ?? t('meetings.someone') });
        } else {
            toast('success', 'meetings.toasts.call_ended');
        }
    };

    useMeetingEvents(me, (event) => {
        if (meetingOf(event) !== meeting.id || leaving.current) {
            return;
        }
        if (event.name === 'MeetingEnded') {
            // Who ended it was told and sent on already.
            if (event.payload.by && memberKey(event.payload.by) === memberKey(me)) {
                return;
            }
            if (!toldUnanswered.current) {
                tellEnd(event.payload.by);
            }
            toMeeting();
            return;
        }
        if (
            event.name === 'CallAnswered' &&
            meeting.kind === 'call' &&
            memberKey(event.payload.callee) !== memberKey(me) &&
            (event.payload.state === 'declined' || event.payload.state === 'missed')
        ) {
            toldUnanswered.current = true;
            const said =
                event.payload.state === 'declined' ? 'meetings.toasts.call_declined' : 'meetings.toasts.call_missed';
            toast('error', said, {
                name: names[memberKey(event.payload.callee)] ?? t('meetings.someone'),
            });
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
        if ((event.name === 'RecordingStarted' || event.name === 'RecordingEnded') && !recording) {
            return;
        }
        reload();
    });

    const running = present.recording?.state === 'running';
    const starter = present.recording?.started_by;
    const othersRecording =
        recording && running && starter && memberKey(starter) !== memberKey(me) ? starter : undefined;
    const allowRecording = async () => {
        try {
            await api.allowRecording(meeting.id, true);
            toast('success', 'meetings.toasts.recording_allowed');
            reload();
        } catch (error) {
            refused(error);
        }
    };
    const record = async (records: MeetingRecords | null) => {
        try {
            await (records ? api.startRecording(meeting.id, records) : api.stopRecording(meeting.id));
            toast('success', records ? 'meetings.toasts.recording_started' : 'meetings.toasts.recording_stopped');
            reload();
        } catch (error) {
            refused(error);
        }
    };

    const end = async (said: 'meetings.toasts.ended' | 'meetings.toasts.call_ended', ended?: () => void) => {
        try {
            await api.end(meeting.id);
            ended?.();
            toast('success', said);
            toMeeting();
        } catch (error) {
            refused(error);
        }
    };
    // Leaving a call that still rings hangs it up: nobody would be left in it to answer.
    const hangUp = () => void end('meetings.toasts.call_ended', () => rememberHangUp(meeting.id));
    // Leaving a call between two ends it for both. The server knows how many take part; the reader is out of the room
    // before it answers, so that nobody hears them any more, even if it doesn't.
    const leaveCall = async () => {
        try {
            const { ended } = await api.hangUp(meeting.id);
            if (ended && !leaving.current) {
                toast('success', 'meetings.toasts.call_ended');
            }
        } catch (error) {
            refused(error);
        }
        toMeeting();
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
                calling={ringing && <Ringing name={names[memberKey(ringing.member)]} onHangUp={hangUp} />}
                onHangUp={hangUp}
                onLeave={meeting.kind === 'call' ? () => void leaveCall() : toMeeting}
                // The room asks only while it is recorded, also when recording was allowed after the reader came.
                consents={[
                    {
                        kind: 'recording',
                        answer: present.recording_answer,
                        onAnswer: answers(api, present, 'recording', reload),
                        privacyNoticeUrl: privacy_notice_url,
                    },
                    {
                        kind: 'transcript',
                        answer: present.transcript_answer,
                        onAnswer: answers(api, present, 'transcript', reload),
                        privacyNoticeUrl: privacy_notice_url,
                    },
                ]}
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
                    people: (recorded, transcribed) => (
                        <div className="grid gap-4">
                            <Participants
                                present={present}
                                names={profiles}
                                me={me}
                                hosts={hosts}
                                api={api}
                                recorded={recorded}
                                transcribed={transcribed}
                                onChanged={reload}
                            />
                            {hosts && meeting.allows_guests && guests && (
                                <Guests
                                    meetingId={meeting.id}
                                    guests={guests}
                                    api={api}
                                    recorded={recorded}
                                    transcribed={transcribed}
                                    onChanged={reload}
                                />
                            )}
                        </div>
                    ),
                }}
                actions={
                    <>
                        {othersRecording ? (
                            <RunningRecording
                                starter={names[memberKey(othersRecording)] ?? t('meetings.someone')}
                                onStop={() => record(null)}
                            />
                        ) : (
                            recording &&
                            (running || (meeting.allows_recording && mayRecord)) && (
                                <RecordMeeting running={running} canTranscribe={can_transcribe} onRecord={record} />
                            )
                        )}
                        {hosts && meeting.kind === 'scheduled' && !meeting.allows_recording && mayRecord && (
                            <AllowRecording onAllow={allowRecording} />
                        )}
                        {hosts && <EndForEveryone onEnd={() => void end('meetings.toasts.ended')} />}
                    </>
                }
            />
        </div>
    );
}
