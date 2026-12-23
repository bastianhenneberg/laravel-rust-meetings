import { useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { type MeetingKeptRecording, type MeetingKeptState } from '@/wayfinder/pages';

import { type MeetingsApi, toast } from './api';
import { type MessageKey, useTranslation } from './i18n';
import { useRefusalToast } from './shown';

// What a meeting keeps of its recordings, for whoever may listen to them: the sound itself, played by the browser
// from the route that checks the right on every request, and for a host, downloading, deleting, and deleting what was
// recorded of someone on their request.

const STATES: Record<MeetingKeptState, MessageKey> = {
    recording: 'meetings.kept.states.recording',
    processing: 'meetings.kept.states.processing',
    ready: 'meetings.kept.states.ready',
    empty: 'meetings.kept.states.empty',
};

/** `1:02:03` or `2:03`, as a player shows a length. */
export function duration(ms: number): string {
    const seconds = Math.round(ms / 1000);
    const [hours, minutes, rest] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
    const two = (value: number) => String(value).padStart(2, '0');
    return hours > 0 ? `${hours}:${two(minutes)}:${two(rest)}` : `${minutes}:${two(rest)}`;
}

/** What the reader is asked to confirm: deleting a recording, or what was recorded of someone. */
type Confirming = { recording: MeetingKeptRecording } | { attendee: string; name: string };

export function KeptRecordings({
    recordings,
    api,
    meetingId,
    nameOf,
    onChanged,
}: {
    recordings: MeetingKeptRecording[];
    api: MeetingsApi;
    /** The meeting of each recording, when the list is of one meeting; else each recording's own. */
    meetingId?: number;
    /** What the page calls an attendee such as `p:12` or `g:7`. */
    nameOf: (attendee: string) => string;
    onChanged: () => void;
}) {
    const { t, locale } = useTranslation();
    const refused = useRefusalToast();
    const [confirming, setConfirming] = useState<Confirming | null>(null);
    const when = (at: string) =>
        new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(at));
    const day = (at: string) => new Intl.DateTimeFormat(locale, { dateStyle: 'long' }).format(new Date(at));

    const confirm = async () => {
        const asked = confirming;
        setConfirming(null);
        if (!asked) {
            return;
        }
        try {
            if ('recording' in asked) {
                await api.deleteRecording(meetingId ?? asked.recording.meeting_id, asked.recording.id);
                toast('success', 'meetings.toasts.recording_deleted');
            } else if (meetingId !== undefined) {
                await api.withdrawOnRequest(meetingId, asked.attendee);
                toast('success', 'meetings.toasts.withdrawn_on_request');
            }
            onChanged();
        } catch (error) {
            refused(error);
        }
    };

    return (
        <>
            <ul className="grid gap-4">
                {recordings.map((recording) => {
                    const audio = api.audioUrl(meetingId ?? recording.meeting_id, recording.id);
                    const started = when(recording.started_at);
                    return (
                        <li key={recording.id} className="grid gap-3 rounded-lg border p-4 text-sm">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <p className="font-medium">
                                    {started}
                                    {recording.duration_ms !== null && (
                                        <span className="text-muted-foreground">
                                            {' · '}
                                            {duration(recording.duration_ms)}
                                        </span>
                                    )}
                                </p>
                                <Badge variant={recording.state === 'ready' ? 'secondary' : 'outline'}>
                                    {t(STATES[recording.state])}
                                </Badge>
                            </div>
                            {recording.state === 'ready' && (
                                // In a block of its own: as a grid item, Firefox gives the player's row a video's
                                // height of 150 pixels, an empty strip beside its 40.
                                <div>
                                    <audio
                                        controls
                                        preload="none"
                                        src={audio}
                                        aria-label={t('meetings.kept.listen', { when: started })}
                                        className="block w-full dark:scheme-dark"
                                    />
                                </div>
                            )}
                            {recording.state === 'empty' && (
                                <p className="text-muted-foreground">{t('meetings.kept.empty')}</p>
                            )}
                            {recording.missing_parts && (
                                <p className="text-destructive">{t('meetings.kept.missing_parts')}</p>
                            )}
                            {recording.recorded.length > 0 && (
                                <div className="grid gap-2">
                                    <p>
                                        {t('meetings.kept.recorded', {
                                            names: recording.recorded.map(nameOf).join(', '),
                                        })}
                                    </p>
                                    {recording.can_manage && meetingId !== undefined && (
                                        <div className="flex flex-wrap gap-2">
                                            {recording.recorded.map((attendee) => (
                                                <Button
                                                    key={attendee}
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    aria-label={t('meetings.kept.withdraw_for_label', {
                                                        name: nameOf(attendee),
                                                    })}
                                                    onClick={() => setConfirming({ attendee, name: nameOf(attendee) })}
                                                >
                                                    {`${t('meetings.kept.withdraw_for')}: ${nameOf(attendee)}`}
                                                </Button>
                                            ))}
                                        </div>
                                    )}
                                </div>
                            )}
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                {recording.deleted_at && (
                                    <p className="text-muted-foreground">
                                        {t('meetings.kept.deleted_at', { date: day(recording.deleted_at) })}
                                    </p>
                                )}
                                {recording.can_manage && recording.state !== 'recording' && (
                                    <div className="flex flex-wrap gap-2">
                                        {recording.state === 'ready' && (
                                            <Button asChild size="sm" variant="outline">
                                                <a href={`${audio}?download=1`} download>
                                                    {t('meetings.kept.download')}
                                                </a>
                                            </Button>
                                        )}
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            onClick={() => setConfirming({ recording })}
                                        >
                                            {t('meetings.kept.delete')}
                                        </Button>
                                    </div>
                                )}
                            </div>
                        </li>
                    );
                })}
            </ul>
            <Dialog open={confirming !== null} onOpenChange={(open) => !open && setConfirming(null)}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>
                            {confirming && 'recording' in confirming
                                ? t('meetings.kept.delete_title')
                                : t('meetings.kept.withdraw_for')}
                        </DialogTitle>
                        <DialogDescription>
                            {confirming &&
                                ('recording' in confirming
                                    ? t('meetings.kept.delete_confirm', { when: when(confirming.recording.started_at) })
                                    : t('meetings.kept.withdraw_for_confirm', { name: confirming.name }))}
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setConfirming(null)}>
                            {t('meetings.cancel')}
                        </Button>
                        <Button type="button" variant="destructive" onClick={() => void confirm()}>
                            {confirming && 'recording' in confirming
                                ? t('meetings.kept.delete_title')
                                : t('meetings.kept.withdraw_for')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}
