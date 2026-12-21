import { useEffect, useRef, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { type MeetingConsentAnswer, type MeetingPresent, type MeetingRecords } from '@/wayfinder/pages';

import { type ConsentKind, MeetingRefusal, type MeetingsApi, toast } from './api';
import { errorText, type MessageKey, useTranslation } from './i18n';
import { RecordIcon } from './icons';

// Recording a meeting, as its people see it: that it is recorded, whether they agree to be, and who is; and the same of
// a transcript, which writes down what they say. The room hears it from the media server, so a guest, whom no event of
// the application reaches, sees it too.

/** How long the room says that the recording ended. */
const OVER_SHOWN_MS = 8000;

/** What the reader answered when asked whether they may be recorded or written down, and how they answer anew. */
export type RecordingConsent = {
    kind: ConsentKind;
    answer: MeetingConsentAnswer | null;
    onAnswer: (given: boolean) => Promise<void>;
    privacyNoticeUrl: string | null;
};

/** Beside someone in the list: the room records them now. */
export function RecordedBadge() {
    const { t } = useTranslation();
    return <Badge variant="destructive">{t('meetings.recording.recorded')}</Badge>;
}

/** Beside someone in the list: the room writes down what they say. */
export function TranscribedBadge() {
    const { t } = useTranslation();
    return <Badge variant="outline">{t('meetings.transcript.transcribed')}</Badge>;
}

/** What the reader's answer is after they agreed or not: who hadn't agreed declines, who had withdraws. */
export function answerAfter(before: MeetingConsentAnswer | null, given: boolean): MeetingConsentAnswer {
    if (given) {
        return 'given';
    }
    return before === 'given' || before === 'withdrawn' ? 'withdrawn' : 'declined';
}

const TOLD = {
    recording: {
        given: 'meetings.toasts.consent_given',
        declined: 'meetings.toasts.consent_declined',
        withdrawn: 'meetings.toasts.consent_withdrawn',
    },
    transcript: {
        given: 'meetings.toasts.transcript_given',
        declined: 'meetings.toasts.transcript_declined',
        withdrawn: 'meetings.toasts.transcript_withdrawn',
    },
} as const;

/** Sends a member's answer of `kind` and says so in a toast; a refusal it leaves to whoever asked. */
export function answers(api: MeetingsApi, present: MeetingPresent, kind: ConsentKind, onChanged: () => void) {
    const before = kind === 'recording' ? present.recording_answer : present.transcript_answer;
    return async (given: boolean) => {
        await api.consentTo(present.meeting.id, kind, given);
        toast('success', TOLD[kind][answerAfter(before, given)]);
        onChanged();
    };
}

/** What the room's recording keeps, as the server wrote it into the room; nothing while the room isn't recorded. */
export function recordsIn(metadata: string | undefined): MeetingRecords | null {
    try {
        const { recording } = JSON.parse(metadata ?? '') as { recording?: { records?: unknown } | null };
        if (!recording) {
            return null;
        }
        return recording.records === 'transcript' || recording.records === 'sound_and_transcript'
            ? recording.records
            : 'sound';
    } catch {
        return null;
    }
}

/** Whether a recording that keeps `records` asks for consent of `kind`; without a recording, nothing is asked. */
export function asks(records: MeetingRecords | null, kind: ConsentKind): boolean {
    switch (records) {
        case 'sound':
            return kind === 'recording';
        case 'transcript':
            return kind === 'transcript';
        case 'sound_and_transcript':
            return true;
        case null:
            return false;
    }
}

/** Whether the server wrote into the room that its recording is interrupted, such as while the media server is down. */
export function interruptedIn(metadata: string | undefined): boolean {
    try {
        const { recording } = JSON.parse(metadata ?? '') as { recording?: { interrupted?: unknown } | null };
        return recording?.interrupted === true;
    } catch {
        return false;
    }
}

/**
 * Who is recorded, or with `field` `transcribed` whose words are written down, by identity, from what the server wrote
 * into the room; nothing while the room isn't recorded.
 */
export function recordedIn(
    metadata: string | undefined,
    field: 'attendees' | 'transcribed' = 'attendees',
): string[] | null {
    try {
        const { recording } = JSON.parse(metadata ?? '') as { recording?: Record<string, unknown> | null };
        if (!recording) {
            return null;
        }
        const listed = recording[field];
        return Array.isArray(listed) ? listed.filter((attendee) => typeof attendee === 'string') : [];
    } catch {
        return null;
    }
}

export function PrivacyNoticeLink({ url }: { url: string | null }) {
    const { t } = useTranslation();
    return (
        url && (
            <a href={url} target="_blank" rel="noopener noreferrer" className="text-sm underline underline-offset-4">
                {t('meetings.recording.privacy_notice')}
            </a>
        )
    );
}

/** What the question of each kind says. */
const WORDING: Record<
    ConsentKind,
    Record<
        MeetingConsentAnswer | 'question' | 'explained' | 'agree' | 'decline' | 'unanswered' | 'withdraw' | 'change',
        MessageKey
    >
> = {
    recording: {
        question: 'meetings.recording.question',
        explained: 'meetings.recording.explained',
        agree: 'meetings.recording.agree',
        decline: 'meetings.recording.decline',
        given: 'meetings.recording.given',
        declined: 'meetings.recording.declined',
        withdrawn: 'meetings.recording.withdrawn',
        unanswered: 'meetings.recording.unanswered',
        withdraw: 'meetings.recording.withdraw',
        change: 'meetings.recording.change',
    },
    transcript: {
        question: 'meetings.transcript.question',
        explained: 'meetings.transcript.explained',
        agree: 'meetings.recording.agree',
        decline: 'meetings.recording.decline',
        given: 'meetings.transcript.given',
        declined: 'meetings.transcript.declined',
        withdrawn: 'meetings.transcript.withdrawn',
        unanswered: 'meetings.transcript.unanswered',
        withdraw: 'meetings.recording.withdraw',
        change: 'meetings.recording.change',
    },
};

/**
 * Asks the reader whether they may be recorded, or written down, with two buttons alike, and afterwards says what they
 * answered and lets them change it. Who doesn't answer isn't recorded. Of a meeting that is `over`, only withdrawing
 * is left.
 */
export function RecordingAnswer({ consent, over = false }: { consent: RecordingConsent; over?: boolean }) {
    const { t } = useTranslation();
    const [changing, setChanging] = useState(false);
    const [sending, setSending] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const { answer } = consent;

    const send = async (given: boolean) => {
        setSending(true);
        setError(null);
        try {
            await consent.onAnswer(given);
            setChanging(false);
        } catch (refused) {
            setError(errorText(t, refused instanceof MeetingRefusal ? refused : new MeetingRefusal(0, {}, '')));
        } finally {
            setSending(false);
        }
    };

    const words = WORDING[consent.kind];
    const asking = !over && (answer === null || changing);
    const answered = words[answer ?? 'unanswered'];

    return (
        <div className="grid gap-2 text-sm">
            {asking ? (
                <div role="group" aria-label={t(words.question)} className="grid gap-2">
                    <p className="font-medium">{t(words.question)}</p>
                    <p>{t(words.explained)}</p>
                    <PrivacyNoticeLink url={consent.privacyNoticeUrl} />
                    <div className="flex flex-wrap gap-2">
                        <Button type="button" variant="outline" disabled={sending} onClick={() => void send(true)}>
                            {t(words.agree)}
                        </Button>
                        <Button type="button" variant="outline" disabled={sending} onClick={() => void send(false)}>
                            {t(words.decline)}
                        </Button>
                    </div>
                </div>
            ) : (
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <p>{t(answered)}</p>
                    {answer === 'given' ? (
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={sending}
                            onClick={() => void send(false)}
                        >
                            {t(words.withdraw)}
                        </Button>
                    ) : (
                        !over && (
                            <Button type="button" size="sm" variant="outline" onClick={() => setChanging(true)}>
                                {t(words.change)}
                            </Button>
                        )
                    )}
                </div>
            )}
            {error && (
                <p role="alert" className="text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}

/** True for a while after `recorded` ends. */
function useJustOver(recorded: boolean): boolean {
    const [over, setOver] = useState(false);
    const was = useRef(recorded);
    useEffect(() => {
        const ended = was.current && !recorded;
        was.current = recorded;
        setOver(ended);
        if (!ended) {
            return;
        }
        const timer = setTimeout(() => setOver(false), OVER_SHOWN_MS);
        return () => clearTimeout(timer);
    }, [recorded]);
    return over;
}

const NOTICE = 'flex items-center gap-2 rounded-lg border border-destructive p-3 text-sm font-medium text-destructive';

/** What the notice says while the room's recording keeps each. */
const RUNNING: Record<MeetingRecords, MessageKey> = {
    sound: 'meetings.recording.running',
    transcript: 'meetings.transcript.running',
    sound_and_transcript: 'meetings.transcript.running_both',
};

/**
 * That the room is recorded, and what of it is kept, and for a moment, that it ended: for a place that never scrolls
 * away. It is always there, so a screen reader hears the recording begin and end.
 */
export function RecordingNotice({
    records,
    interrupted = false,
}: {
    records: MeetingRecords | null;
    interrupted?: boolean;
}) {
    const { t } = useTranslation();
    const recorded = records !== null;
    const over = useJustOver(recorded);

    return (
        <p aria-live="polite" className={recorded || over ? NOTICE : 'sr-only'}>
            {recorded && (
                <>
                    <RecordIcon />
                    {t(interrupted ? 'meetings.recording.interrupted' : RUNNING[records])}
                </>
            )}
            {over && t('meetings.recording.over')}
        </p>
    );
}

/** The same on top of a panel that covers the room on a phone, for the eyes alone: a screen reader has the notice. */
export function RecordingNoticeOnPanel({ records }: { records: MeetingRecords }) {
    const { t } = useTranslation();
    return (
        <p aria-hidden className={`${NOTICE} md:hidden`}>
            <RecordIcon />
            {t(RUNNING[records])}
        </p>
    );
}
