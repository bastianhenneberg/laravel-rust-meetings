import { router } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { type PageProps } from '@/wayfinder/pages';

import { meetingsApi, memberKey, toast } from '../../../vendor/meetings/api';
import { hungUp, useCalling } from '../../../vendor/meetings/call';
import { DeviceCheck } from '../../../vendor/meetings/devices';
import { PageHeader, Section } from '../../../vendor/meetings/frame';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { LinkIcon } from '../../../vendor/meetings/icons';
import { KeptRecordings } from '../../../vendor/meetings/kept';
import { Guests, Participants } from '../../../vendor/meetings/people';
import { meetingOf, useMeetingEvents } from '../../../vendor/meetings/realtime';
import { answers, RecordingAnswer } from '../../../vendor/meetings/recording';
import { useJoin } from '../../../vendor/meetings/running';
import { byKey, meetingName, nameOf, plannedTime, useRefusalToast } from '../../../vendor/meetings/shown';
import { KeptTranscripts } from '../../../vendor/meetings/transcripts';

const LINK_HOURS = [1, 8, 24, 72, 168];

/** A meeting before its room: the reader checks camera and microphone; a host invites, lets guests in and ends it. */
/**
 * Copies what `text` comes to. Handed the promise, the clipboard writes within the click: Safari forgets the click
 * across an `await` and refuses then.
 */
async function copy(text: Promise<string>) {
    if (typeof ClipboardItem !== 'undefined' && navigator.clipboard?.write) {
        const blob = text.then((each) => new Blob([each], { type: 'text/plain' }));
        await navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob })]);
    } else {
        await navigator.clipboard.writeText(await text);
    }
}

export default function Show({
    me,
    present,
    people,
    abilities,
    people_url,
    base,
    privacy_notice_url,
    recordings,
    transcripts,
    can_transcribe,
}: PageProps<'vendor/meetings/Show'>) {
    const { t, tc, locale } = useTranslation();
    const refused = useRefusalToast();
    const api = useMemo(() => meetingsApi(base), [base]);
    const names = useMemo(() => byKey(people), [people]);
    const join = useJoin(base);
    const [ending, setEnding] = useState(false);
    const [hours, setHours] = useState('24');
    const { meeting, guests } = present;
    const hosts = guests !== null;
    const ended = meeting.ended_at !== null;
    // Who called hears, once the call is over, that it wasn't answered, and may call again.
    const unanswered =
        meeting.kind === 'call' && ended
            ? present.participants.find(
                  (each) =>
                      memberKey(each.member) !== memberKey(me) &&
                      (each.call_state === 'declined' || each.call_state === 'missed'),
              )
            : undefined;
    const callAgain = useCalling(api);
    const reload = () => router.reload({ only: ['present', 'people'] });
    const reloadRecordings = () => router.reload({ only: ['recordings', 'present'] });
    const reloadTranscripts = () => router.reload({ only: ['transcripts', 'present'] });
    // Before the end of a scheduled meeting the reader may answer ahead; after it, and in a call or a huddle, the meeting
    // speaks only of what they answered or were asked in the room, also once the application has no transcriber any more.
    const answersAhead = meeting.kind === 'scheduled' && !ended;
    const showsRecording = answersAhead || present.recording_answer !== null || present.asked_recording;
    const showsTranscript =
        (answersAhead && can_transcribe) || present.transcript_answer !== null || present.asked_transcript;
    // The lists come after the page: while they load, a meeting that was recorded keeps their place; once here, an
    // empty one goes.
    const showsList = (kept: unknown[] | undefined) =>
        kept === undefined ? present.recording !== null : kept.length > 0;
    const attendeeName = (attendee: string) =>
        attendee.startsWith('g:')
            ? (guests?.find((guest) => `g:${guest.id}` === attendee)?.name ?? t('meetings.guest'))
            : (names[attendee]?.name ?? t('meetings.someone'));

    useMeetingEvents(me, (event) => {
        if (meetingOf(event) !== meeting.id) {
            return;
        }
        if (event.name === 'ParticipantRemoved' && memberKey(event.payload.member) === memberKey(me)) {
            router.visit(base);
            return;
        }
        reload();
    });

    const end = async () => {
        setEnding(false);
        try {
            await api.end(meeting.id);
            toast('success', 'meetings.toasts.ended');
            reload();
        } catch (error) {
            refused(error);
        }
    };

    const [allowing, setAllowing] = useState(false);

    const allowRecording = async (allowed: boolean) => {
        setAllowing(true);
        try {
            await api.allowRecording(meeting.id, allowed);
            toast('success', allowed ? 'meetings.toasts.recording_allowed' : 'meetings.toasts.recording_disallowed');
            reload();
        } catch (error) {
            refused(error);
        } finally {
            setAllowing(false);
        }
    };

    const [madeLink, setMadeLink] = useState<string | null>(null);

    const copyLink = async () => {
        setMadeLink(null);
        const made = api.guestLink(meeting.id, Number(hours));
        try {
            await copy(made.then((link) => link.url));
            toast('success', 'meetings.toasts.link_copied');
        } catch {
            try {
                setMadeLink((await made).url);
                toast('success', 'meetings.toasts.link_made');
            } catch (error) {
                refused(error);
            }
        }
    };

    return (
        <div className="grid gap-6">
            <PageHeader
                title={meetingName(t, meeting, names)}
                description={`${t(`meetings.kinds.${meeting.kind}`)}${
                    meeting.kind === 'scheduled' ? ` · ${plannedTime(t, locale, meeting)}` : ''
                }${ended ? ` · ${t('meetings.ended')}` : ''}`}
                actions={
                    !ended && (
                        <>
                            {hosts && (
                                <Button type="button" variant="outline" onClick={() => setEnding(true)}>
                                    {t('meetings.show.end')}
                                </Button>
                            )}
                            <Button type="button" onClick={() => void join(meeting)}>
                                {t('meetings.join')}
                            </Button>
                        </>
                    )
                }
            />
            {unanswered && (
                <Section
                    title={t(
                        unanswered.call_state === 'declined'
                            ? 'meetings.call.declined'
                            : hungUp(meeting.id)
                              ? 'meetings.call.hung_up'
                              : 'meetings.call.missed',
                        { name: nameOf(t, unanswered.member, names) },
                    )}
                    description={t('meetings.call.unanswered_description')}
                >
                    <div>
                        <Button type="button" onClick={() => void callAgain(unanswered.member)}>
                            {t('meetings.call.again')}
                        </Button>
                    </div>
                </Section>
            )}
            {!ended && (
                <Section title={t('meetings.show.devices')} description={t('meetings.show.devices_description')}>
                    <DeviceCheck />
                </Section>
            )}
            <Section title={t('meetings.show.participants')} description={t('meetings.show.participants_description')}>
                <Participants
                    present={present}
                    names={names}
                    me={me}
                    hosts={hosts}
                    api={api}
                    peopleUrl={people_url}
                    onChanged={reload}
                    onLeft={() => router.visit(base)}
                />
            </Section>
            {hosts && meeting.kind === 'scheduled' && !ended && abilities.includes('record') && (
                <Section title={t('meetings.show.allows')} description={t('meetings.show.allows_description')}>
                    <Field orientation="horizontal">
                        <Checkbox
                            id="meeting-allows-recording"
                            checked={meeting.allows_recording}
                            disabled={allowing}
                            onCheckedChange={(checked) => void allowRecording(checked === true)}
                        />
                        <FieldLabel htmlFor="meeting-allows-recording">
                            {t('meetings.schedule.allows_recording')}
                        </FieldLabel>
                    </Field>
                </Section>
            )}
            {meeting.allows_recording && (showsRecording || showsTranscript) && (
                <Section title={t('meetings.show.recording')} description={t('meetings.show.recording_description')}>
                    <div className="grid gap-4">
                        {showsRecording && (
                            <RecordingAnswer
                                over={ended}
                                consent={{
                                    kind: 'recording',
                                    answer: present.recording_answer,
                                    onAnswer: answers(api, present, 'recording', reload),
                                    privacyNoticeUrl: privacy_notice_url,
                                }}
                            />
                        )}
                        {showsTranscript && (
                            <RecordingAnswer
                                over={ended}
                                consent={{
                                    kind: 'transcript',
                                    answer: present.transcript_answer,
                                    onAnswer: answers(api, present, 'transcript', reloadTranscripts),
                                    privacyNoticeUrl: privacy_notice_url,
                                }}
                            />
                        )}
                    </div>
                </Section>
            )}
            {meeting.allows_recording && showsList(recordings) && (
                <Section title={t('meetings.kept.title')} description={t('meetings.kept.description')}>
                    {recordings === undefined ? (
                        <p className="text-sm text-muted-foreground">{t('meetings.loading')}</p>
                    ) : (
                        <KeptRecordings
                            recordings={recordings}
                            api={api}
                            meetingId={meeting.id}
                            nameOf={attendeeName}
                            onChanged={reloadRecordings}
                        />
                    )}
                </Section>
            )}
            {meeting.allows_recording && showsList(transcripts) && (
                <Section title={t('meetings.transcript.title')} description={t('meetings.transcript.description')}>
                    {transcripts === undefined ? (
                        <p className="text-sm text-muted-foreground">{t('meetings.loading')}</p>
                    ) : (
                        <KeptTranscripts transcripts={transcripts} api={api} onChanged={reloadTranscripts} />
                    )}
                </Section>
            )}
            {hosts && meeting.allows_guests && (
                <Section title={t('meetings.show.guests')} description={t('meetings.show.guests_description')}>
                    {!ended && abilities.includes('invite_guests') && (
                        <div className="flex flex-wrap items-center gap-2">
                            <Select value={hours} onValueChange={setHours}>
                                <SelectTrigger
                                    id="guest-link-hours"
                                    aria-label={t('meetings.show.guest_link_hours')}
                                    className="w-40"
                                >
                                    <SelectValue />
                                </SelectTrigger>
                                <SelectContent>
                                    {LINK_HOURS.map((each) => (
                                        <SelectItem key={each} value={String(each)}>
                                            {tc('meetings.show.hours', each)}
                                        </SelectItem>
                                    ))}
                                </SelectContent>
                            </Select>
                            <Button type="button" variant="outline" onClick={() => void copyLink()}>
                                <LinkIcon />
                                {t('meetings.show.guest_link')}
                            </Button>
                            {madeLink && (
                                <Input
                                    readOnly
                                    value={madeLink}
                                    aria-label={t('meetings.show.guest_link_made')}
                                    onFocus={(event) => event.currentTarget.select()}
                                />
                            )}
                        </div>
                    )}
                    <Guests meetingId={meeting.id} guests={guests} api={api} onChanged={reload} />
                </Section>
            )}
            <Dialog open={ending} onOpenChange={setEnding}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('meetings.show.end')}</DialogTitle>
                        <DialogDescription>{t('meetings.show.end_confirm')}</DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setEnding(false)}>
                            {t('meetings.cancel')}
                        </Button>
                        <Button type="button" variant="destructive" onClick={() => void end()}>
                            {t('meetings.show.end')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </div>
    );
}
