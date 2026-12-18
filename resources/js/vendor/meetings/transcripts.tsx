import { type FormEvent, useState } from 'react';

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
import { Input } from '@/components/ui/input';
import { type MeetingTranscript, type MeetingTranscriptLine } from '@/wayfinder/pages';

import { type MeetingsApi, toast } from './api';
import { useTranslation } from './i18n';
import { useRefusalToast } from './shown';

// What a meeting wrote down of its recordings, for whoever was in the room while it ran and for its hosts: the lines
// under each speaker's name at their time from the start, a search in them, the text to download, and for a host,
// deleting it. Nothing of it leaves the server but to the reader's browser.

/** `01:02:03`, the time of a line from the start of its recording. */
export function clock(ms: number): string {
    const seconds = Math.floor(ms / 1000);
    const two = (value: number) => String(value).padStart(2, '0');
    return `${two(Math.floor(seconds / 3600))}:${two(Math.floor(seconds / 60) % 60)}:${two(seconds % 60)}`;
}

/** The lines of one transcript, all or those with the words the reader searched for. */
function Lines({ transcript, api }: { transcript: MeetingTranscript; api: MeetingsApi }) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const [query, setQuery] = useState('');
    const [lines, setLines] = useState<MeetingTranscriptLine[] | null>(null);
    const [searched, setSearched] = useState('');
    const speakers = Object.fromEntries(transcript.speakers.map((speaker) => [speaker.id, speaker.name]));

    const read = async (words: string) => {
        try {
            setLines(await api.transcriptLines(transcript.meeting_id, transcript.id, words));
            setSearched(words.trim());
        } catch (error) {
            refused(error);
        }
    };
    const search = (event: FormEvent) => {
        event.preventDefault();
        void read(query);
    };

    if (lines === null) {
        return (
            <Button type="button" size="sm" variant="outline" onClick={() => void read('')}>
                {t('meetings.transcript.read')}
            </Button>
        );
    }
    return (
        <div className="grid gap-3">
            <form role="search" onSubmit={search} className="flex flex-wrap gap-2">
                <Input
                    type="search"
                    value={query}
                    maxLength={200}
                    aria-label={t('meetings.transcript.search_in')}
                    placeholder={t('meetings.transcript.search_in')}
                    onChange={(event) => setQuery(event.target.value)}
                    className="min-w-0 flex-1"
                />
                <Button type="submit" size="sm" variant="outline" className="self-center">
                    {t('meetings.transcript.search')}
                </Button>
            </form>
            {lines.length === 0 ? (
                <p className="text-muted-foreground">
                    {searched ? t('meetings.transcript.nothing_found') : t('meetings.transcript.no_lines')}
                </p>
            ) : (
                <ol className="grid max-h-96 gap-2 overflow-y-auto rounded-md border p-3" aria-live="polite">
                    {lines.map((line) => (
                        <li key={line.id} className="grid gap-0.5">
                            <p className="text-muted-foreground">
                                <time className="tabular-nums">{clock(line.start_ms)}</time>
                                {' · '}
                                <span className="font-medium text-foreground">
                                    {speakers[line.speaker_id] ?? t('meetings.someone')}
                                </span>
                            </p>
                            <p>{line.text}</p>
                        </li>
                    ))}
                </ol>
            )}
        </div>
    );
}

/** The transcripts of a meeting, or of several, each with its state, who speaks in it, and what the reader may do. */
export function KeptTranscripts({
    transcripts,
    api,
    onChanged,
}: {
    transcripts: MeetingTranscript[];
    api: MeetingsApi;
    onChanged: () => void;
}) {
    const { t, tc, locale } = useTranslation();
    const refused = useRefusalToast();
    const [deleting, setDeleting] = useState<MeetingTranscript | null>(null);
    const when = (at: string) =>
        new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(at));
    const day = (at: string) => new Intl.DateTimeFormat(locale, { dateStyle: 'long' }).format(new Date(at));

    if (transcripts.length === 0) {
        return <p className="text-sm text-muted-foreground">{t('meetings.transcript.none_to_read')}</p>;
    }

    const remove = async () => {
        const transcript = deleting;
        setDeleting(null);
        if (!transcript) {
            return;
        }
        try {
            await api.deleteTranscript(transcript.meeting_id, transcript.id);
            toast('success', 'meetings.toasts.transcript_deleted');
            onChanged();
        } catch (error) {
            refused(error);
        }
    };

    return (
        <>
            <ul className="grid gap-4">
                {transcripts.map((transcript) => (
                    <li key={transcript.id} className="grid gap-3 rounded-lg border p-4 text-sm">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <p className="font-medium">{when(transcript.started_at)}</p>
                            <Badge variant={transcript.state === 'ready' ? 'secondary' : 'outline'}>
                                {t(`meetings.transcript.states.${transcript.state}`)}
                            </Badge>
                        </div>
                        {transcript.state === 'writing' && transcript.waiting_parts > 0 && (
                            <p className="text-muted-foreground">
                                {tc('meetings.transcript.waiting', transcript.waiting_parts)}
                            </p>
                        )}
                        {transcript.missing_parts > 0 && (
                            <p className="text-destructive">
                                {tc('meetings.transcript.missing', transcript.missing_parts)}
                            </p>
                        )}
                        {transcript.speakers.length > 0 && (
                            <p>
                                {t('meetings.transcript.speakers', {
                                    names: transcript.speakers.map((speaker) => speaker.name).join(', '),
                                })}
                            </p>
                        )}
                        <Lines transcript={transcript} api={api} />
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            {transcript.deleted_at && (
                                <p className="text-muted-foreground">
                                    {t('meetings.kept.deleted_at', { date: day(transcript.deleted_at) })}
                                </p>
                            )}
                            <div className="flex flex-wrap gap-2">
                                <Button asChild size="sm" variant="outline">
                                    <a href={api.transcriptTextUrl(transcript.meeting_id, transcript.id)} download>
                                        {t('meetings.kept.download')}
                                    </a>
                                </Button>
                                {transcript.can_manage && transcript.ended_at !== null && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => setDeleting(transcript)}
                                    >
                                        {t('meetings.kept.delete')}
                                    </Button>
                                )}
                            </div>
                        </div>
                    </li>
                ))}
            </ul>
            <Dialog open={deleting !== null} onOpenChange={(open) => !open && setDeleting(null)}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('meetings.transcript.delete')}</DialogTitle>
                        <DialogDescription>
                            {deleting && t('meetings.transcript.delete_confirm', { when: when(deleting.started_at) })}
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setDeleting(null)}>
                            {t('meetings.cancel')}
                        </Button>
                        <Button type="button" variant="destructive" onClick={() => void remove()}>
                            {t('meetings.transcript.delete')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}
