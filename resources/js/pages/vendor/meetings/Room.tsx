import { router } from '@inertiajs/react';
import { useMemo } from 'react';

import { Button } from '@/components/ui/button';
import { type PageProps } from '@/wayfinder/pages';

import { meetingsApi, memberKey, toast } from '../../../vendor/meetings/api';
import { useTranslation } from '../../../vendor/meetings/i18n';
import { Guests, Participants } from '../../../vendor/meetings/people';
import { meetingOf, useMeetingEvents } from '../../../vendor/meetings/realtime';
import { MeetingRoom } from '../../../vendor/meetings/room';
import { byKey, meetingName, nameOf, useRefusalToast } from '../../../vendor/meetings/shown';
import { useMeetingSlots } from '../../../vendor/meetings/slots';

/** The room of a meeting, with its chat and its people beside the videos. */
export default function Room({ me, present, people, base, chat }: PageProps<'vendor/meetings/Room'>) {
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
    const toMeeting = () => router.visit(api.meetingUrl(meeting.id));

    useMeetingEvents(me, (event) => {
        if (meetingOf(event) !== meeting.id) {
            return;
        }
        if (event.name === 'MeetingEnded') {
            toast('success', 'meetings.toasts.ended_by_host');
            toMeeting();
            return;
        }
        reload();
    });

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
                panels={{
                    chat:
                        chat === undefined ? (
                            <p className="text-sm text-muted-foreground">{t('meetings.loading')}</p>
                        ) : chat && chatPanel ? (
                            chatPanel(chat)
                        ) : (
                            meeting.conversation_id !== null && (
                                <p className="text-sm text-muted-foreground">{t('meetings.room.no_chat')}</p>
                            )
                        ),
                    people: (
                        <div className="grid gap-4">
                            <Participants
                                present={present}
                                names={profiles}
                                me={me}
                                hosts={hosts}
                                api={api}
                                onChanged={reload}
                            />
                            {hosts && meeting.allows_guests && guests && (
                                <Guests meetingId={meeting.id} guests={guests} api={api} onChanged={reload} />
                            )}
                        </div>
                    ),
                }}
                hostActions={
                    hosts && (
                        <Button type="button" variant="outline" onClick={() => void end()}>
                            {t('meetings.show.end')}
                        </Button>
                    )
                }
            />
        </div>
    );
}
