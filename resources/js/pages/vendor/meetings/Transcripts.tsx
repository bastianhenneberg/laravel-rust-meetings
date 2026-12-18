import { Link, router } from '@inertiajs/react';
import { type FormEvent, useMemo, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { type PageProps } from '@/wayfinder/pages';

import { meetingsApi } from '../../../vendor/meetings/api';
import { PageHeader } from '../../../vendor/meetings/frame';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { clock, KeptTranscripts } from '../../../vendor/meetings/transcripts';

/**
 * The transcripts of every meeting the reader may read, the newest first, and a search through all of them: what was
 * said, by whom, when, in which meeting, fifty lines at a time.
 */
export default function Transcripts({
    query,
    hits,
    more,
    transcripts,
    meetings,
    base,
}: PageProps<'vendor/meetings/Transcripts'>) {
    const { t, locale } = useTranslation();
    const api = useMemo(() => meetingsApi(base), [base]);
    const [words, setWords] = useState(query);
    const older = query
        ? hits.length > 0 && `?q=${encodeURIComponent(query)}&before=${hits[hits.length - 1].line.id}`
        : transcripts.length > 0 && `?before=${transcripts[transcripts.length - 1].id}`;
    const titleOf = (id: number) => {
        const meeting = meetings.find((each) => each.id === id);
        return meeting?.title ?? (meeting ? t(`meetings.kinds.${meeting.kind}`) : `#${id}`);
    };
    const when = (at: string) =>
        new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(at));
    const search = (event: FormEvent) => {
        event.preventDefault();
        router.get(api.transcriptsUrl, words.trim() ? { q: words.trim() } : {});
    };

    return (
        <div className="grid gap-6">
            <PageHeader title={t('meetings.transcript.all')} description={t('meetings.transcript.all_description')} />
            <form role="search" onSubmit={search} className="flex flex-wrap gap-2">
                <Input
                    type="search"
                    value={words}
                    maxLength={200}
                    aria-label={t('meetings.transcript.search_all')}
                    placeholder={t('meetings.transcript.search_all')}
                    onChange={(event) => setWords(event.target.value)}
                    className="min-w-0 flex-1"
                />
                <Button type="submit">{t('meetings.transcript.search')}</Button>
            </form>
            {query ? (
                hits.length === 0 ? (
                    <p className="text-sm text-muted-foreground">{t('meetings.transcript.nothing_found')}</p>
                ) : (
                    <ul className="grid gap-3">
                        {hits.map((hit) => (
                            <li key={hit.line.id} className="grid gap-1 rounded-lg border p-4 text-sm">
                                <p className="text-muted-foreground">
                                    <Link
                                        href={api.meetingUrl(hit.meeting_id)}
                                        className="font-medium text-foreground underline underline-offset-4"
                                    >
                                        {hit.title ?? titleOf(hit.meeting_id)}
                                    </Link>
                                    {' · '}
                                    {when(hit.started_at)}
                                    {' · '}
                                    <time className="tabular-nums">{clock(hit.line.start_ms)}</time>
                                </p>
                                <p>
                                    <span className="font-medium">{hit.speaker}:</span> {hit.line.text}
                                </p>
                            </li>
                        ))}
                    </ul>
                )
            ) : (
                <div className="grid gap-6">
                    {transcripts.length === 0 ? (
                        <p className="text-sm text-muted-foreground">{t('meetings.transcript.none')}</p>
                    ) : (
                        transcripts.map((transcript) => (
                            <section key={transcript.id} className="grid gap-2">
                                <h2 className="font-medium">
                                    <Link
                                        href={api.meetingUrl(transcript.meeting_id)}
                                        className="underline underline-offset-4"
                                    >
                                        {t('meetings.kept.meeting', { name: titleOf(transcript.meeting_id) })}
                                    </Link>
                                </h2>
                                <KeptTranscripts
                                    transcripts={[transcript]}
                                    api={api}
                                    onChanged={() => router.reload()}
                                />
                            </section>
                        ))
                    )}
                </div>
            )}
            {more && older && (
                <Button asChild variant="outline" className="justify-self-start">
                    <Link href={`${api.transcriptsUrl}${older}`}>
                        {t(query ? 'meetings.transcript.more' : 'meetings.transcript.older')}
                    </Link>
                </Button>
            )}
        </div>
    );
}
