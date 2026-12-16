import { router } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { type MeetingConsentKind, type PageProps } from '@/wayfinder/pages';

import { meetingsApi, memberKey, toast } from '../../../vendor/meetings/api';
import { DeviceCheck } from '../../../vendor/meetings/devices';
import { PageHeader, Section } from '../../../vendor/meetings/frame';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { LinkIcon } from '../../../vendor/meetings/icons';
import { Guests, Participants } from '../../../vendor/meetings/people';
import { meetingOf, useMeetingEvents } from '../../../vendor/meetings/realtime';
import { useJoin } from '../../../vendor/meetings/running';
import { byKey, meetingName, plannedTime, useRefusalToast } from '../../../vendor/meetings/shown';

const LINK_HOURS = [1, 8, 24, 72, 168];
const CONSENTS: MeetingConsentKind[] = ['recording', 'transcript'];

/** A meeting before its room: the reader checks camera and microphone; a host invites, lets guests in and ends it. */
export default function Show({ me, present, people, abilities, people_url, base }: PageProps<'vendor/meetings/Show'>) {
    const { t, tc, locale } = useTranslation();
    const refused = useRefusalToast();
    const api = useMemo(() => meetingsApi(base), [base]);
    const names = useMemo(() => byKey(people), [people]);
    const join = useJoin(base);
    const [ending, setEnding] = useState(false);
    const [hours, setHours] = useState('24');
    const { meeting, guests, consents } = present;
    const hosts = guests !== null;
    const ended = meeting.ended_at !== null;
    const reload = () => router.reload({ only: ['present', 'people'] });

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

    const copyLink = async () => {
        try {
            const link = await api.guestLink(meeting.id, Number(hours));
            await navigator.clipboard.writeText(link.url);
            toast('success', 'meetings.toasts.link_copied');
        } catch (error) {
            refused(error);
        }
    };

    const consentTo = async (kind: MeetingConsentKind, given: boolean) => {
        try {
            await api.consent(meeting.id, kind, given);
            toast('success', given ? 'meetings.toasts.consent_given' : 'meetings.toasts.consent_withdrawn');
            reload();
        } catch (error) {
            refused(error);
        }
    };
    const given = (kind: MeetingConsentKind) =>
        consents.some((consent) => consent.attendee === memberKey(me) && consent.kind === kind);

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
                />
            </Section>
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
                        </div>
                    )}
                    <Guests meetingId={meeting.id} guests={guests} api={api} onChanged={reload} />
                </Section>
            )}
            {!ended && (
                <Section title={t('meetings.show.consents')} description={t('meetings.show.consents_description')}>
                    {CONSENTS.map((kind) => (
                        <label key={kind} className="flex items-center gap-2 text-sm">
                            <Checkbox
                                checked={given(kind)}
                                onCheckedChange={(checked) => void consentTo(kind, checked === true)}
                            />
                            {t(`meetings.consents.${kind}`)}
                        </label>
                    ))}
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
