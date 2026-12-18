import { useEffect, useRef, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { type MeetingConsentAnswer, type MeetingPresent } from '@/wayfinder/pages';

import { MeetingRefusal, type MeetingsApi, toast } from './api';
import { errorText, type MessageKey, useTranslation } from './i18n';
import { RecordIcon } from './icons';

// Recording a meeting, as its people see it: that it is recorded, whether they agree to be, and who is. The room hears
// that it is recorded from the media server, so a guest, whom no event of the application reaches, sees it too.

/** How long the room says that the recording ended. */
const OVER_SHOWN_MS = 8000;

/** What the reader answered when asked whether they may be recorded, and how they answer anew. */
export type RecordingConsent = {
    answer: MeetingConsentAnswer | null;
    onAnswer: (given: boolean) => Promise<void>;
    privacyNoticeUrl: string | null;
};

/** Beside someone in the list: the room records them now. */
export function RecordedBadge() {
    const { t } = useTranslation();
    return <Badge variant="destructive">{t('meetings.recording.recorded')}</Badge>;
}

/** What the reader's answer is after they agreed or not: who hadn't agreed declines, who had withdraws. */
export function answerAfter(before: MeetingConsentAnswer | null, given: boolean): MeetingConsentAnswer {
    if (given) {
        return 'given';
    }
    return before === 'given' || before === 'withdrawn' ? 'withdrawn' : 'declined';
}

const TOLD = {
    given: 'meetings.toasts.consent_given',
    declined: 'meetings.toasts.consent_declined',
    withdrawn: 'meetings.toasts.consent_withdrawn',
} as const;

/** Sends a member's answer and says so in a toast; a refusal it leaves to whoever asked. */
export function answersRecording(api: MeetingsApi, present: MeetingPresent, onChanged: () => void) {
    return async (given: boolean) => {
        await api.consentToRecording(present.meeting.id, given);
        toast('success', TOLD[answerAfter(present.recording_answer, given)]);
        onChanged();
    };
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

/** Who is recorded, by identity, from what the server wrote into the room; nothing while the room isn't recorded. */
export function recordedIn(metadata: string | undefined): string[] | null {
    try {
        const { recording } = JSON.parse(metadata ?? '') as { recording?: { attendees?: unknown } | null };
        if (!recording) {
            return null;
        }
        return Array.isArray(recording.attendees)
            ? recording.attendees.filter((attendee) => typeof attendee === 'string')
            : [];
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

const ANSWERED: Record<MeetingConsentAnswer, MessageKey> = {
    given: 'meetings.recording.given',
    declined: 'meetings.recording.declined',
    withdrawn: 'meetings.recording.withdrawn',
};

/**
 * Asks the reader whether they may be recorded, with two buttons alike, and afterwards says what they answered and
 * lets them change it. Who doesn't answer isn't recorded. Of a meeting that is `over`, only withdrawing is left.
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

    const asking = !over && (answer === null || changing);
    const answered = answer === null ? 'meetings.recording.unanswered' : ANSWERED[answer];

    return (
        <div className="grid gap-2 text-sm">
            {asking ? (
                <div role="group" aria-label={t('meetings.recording.question')} className="grid gap-2">
                    <p className="font-medium">{t('meetings.recording.question')}</p>
                    <p>{t('meetings.recording.explained')}</p>
                    <PrivacyNoticeLink url={consent.privacyNoticeUrl} />
                    <div className="flex flex-wrap gap-2">
                        <Button type="button" variant="outline" disabled={sending} onClick={() => void send(true)}>
                            {t('meetings.recording.agree')}
                        </Button>
                        <Button type="button" variant="outline" disabled={sending} onClick={() => void send(false)}>
                            {t('meetings.recording.decline')}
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
                            {t('meetings.recording.withdraw')}
                        </Button>
                    ) : (
                        !over && (
                            <Button type="button" size="sm" variant="outline" onClick={() => setChanging(true)}>
                                {t('meetings.recording.change')}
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

/**
 * That the room is recorded, and for a moment, that it ended: for a place that never scrolls away. It is always there,
 * so a screen reader hears the recording begin and end.
 */
export function RecordingNotice({ recorded, interrupted = false }: { recorded: boolean; interrupted?: boolean }) {
    const { t } = useTranslation();
    const over = useJustOver(recorded);

    return (
        <p aria-live="polite" className={recorded || over ? NOTICE : 'sr-only'}>
            {recorded && (
                <>
                    <RecordIcon />
                    {t(interrupted ? 'meetings.recording.interrupted' : 'meetings.recording.running')}
                </>
            )}
            {over && t('meetings.recording.over')}
        </p>
    );
}

/** The same on top of a panel that covers the room on a phone, for the eyes alone: a screen reader has the notice. */
export function RecordingNoticeOnPanel() {
    const { t } = useTranslation();
    return (
        <p aria-hidden className={`${NOTICE} md:hidden`}>
            <RecordIcon />
            {t('meetings.recording.running')}
        </p>
    );
}
