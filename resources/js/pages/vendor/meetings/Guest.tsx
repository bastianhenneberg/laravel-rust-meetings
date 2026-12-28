import { type FormEvent, lazy, type ReactNode, Suspense, useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { type MeetingConsentAnswer, type PageProps } from '@/wayfinder/pages';

import { type ConsentKind, guestApi, MeetingRefusal } from '../../../vendor/meetings/api';
import { type MeetingArrived } from '../../../vendor/meetings/answers';
import { DeviceCheck } from '../../../vendor/meetings/devices';
import { PageHeader } from '../../../vendor/meetings/frame';
import { errorText, type MessageKey, ReaderIsGuest, useTranslation } from '../../../vendor/meetings/i18n';
import {
    answerAfter,
    PrivacyNoticeLink,
    RecordedBadge,
    RecordingAnswer,
    type RecordingConsent,
    TranscribedBadge,
} from '../../../vendor/meetings/recording';

// The room comes with its media client only once a host let the guest in: the lobby stays small.
const MeetingRoom = lazy(() => import('../../../vendor/meetings/room').then((room) => ({ default: room.MeetingRoom })));

/** How often the lobby asks whether a host let the guest in. */
const ASK_EVERY_MS = 3000;

type Stage = 'arriving' | 'waiting' | 'admitted' | 'turned_away' | 'taken_out' | 'ended' | 'left' | 'expired';

/** What a refusal says about the meeting: the link ran out, or the meeting is over and gone with its last participant. */
function closedBy(error: unknown): Stage | null {
    const status = error instanceof MeetingRefusal ? error.status : 0;
    return status === 410 ? 'expired' : status === 404 ? 'ended' : null;
}

/** What the lobby says at each stage of a guest who isn't in the room. */
const SAID: Partial<Record<Stage, MessageKey>> = {
    waiting: 'meetings.lobby.waiting',
    turned_away: 'meetings.lobby.turned_away',
    taken_out: 'meetings.lobby.taken_out',
    ended: 'meetings.lobby.ended',
    left: 'meetings.lobby.left',
    expired: 'meetings.lobby.expired',
};

/** A guest sees nothing of the application around the meeting, so their page frames itself, as a sign-in page does. */
function GuestFrame({ children, fill = false }: { children: ReactNode; fill?: boolean }) {
    return <main className={`bg-background p-4 md:p-8 ${fill ? 'flex h-dvh flex-col' : 'min-h-svh'}`}>{children}</main>;
}

/** A guest's way into a meeting: their name, waiting until a host lets them in, then the room. */
export default function Guest(props: PageProps<'vendor/meetings/Guest'>) {
    return (
        <ReaderIsGuest.Provider value>
            <GuestLobby {...props} />
        </ReaderIsGuest.Provider>
    );
}

function GuestLobby({ meeting, arrive_url, closed, privacy_notice_url }: PageProps<'vendor/meetings/Guest'>) {
    const { t } = useTranslation();
    const [stage, setStage] = useState<Stage>(closed ?? 'arriving');
    const [arrived, setArrived] = useState<MeetingArrived | null>(null);
    const [name, setName] = useState('');
    const [consent, setConsent] = useState(false);
    const [mayRecord, setMayRecord] = useState(false);
    const [mayTranscribe, setMayTranscribe] = useState(false);
    const [answers, setAnswers] = useState<Record<ConsentKind, MeetingConsentAnswer | null>>({
        recording: null,
        transcript: null,
    });
    const [errors, setErrors] = useState<Record<string, string>>({});
    const asking = stage === 'arriving' || stage === 'waiting';
    const title = meeting?.title
        ? asking
            ? t('meetings.lobby.title', { title: meeting.title })
            : meeting.title
        : t('meetings.lobby.untitled');

    useEffect(() => {
        if (stage !== 'waiting' || !arrived) {
            return;
        }
        const timer = setInterval(() => {
            void guestApi
                .state(arrived.state_url)
                .then(({ state }) => {
                    if (state !== 'waiting') {
                        setStage(state);
                    }
                })
                .catch((error: unknown) => {
                    const over = closedBy(error);
                    if (over) {
                        setStage(over);
                    }
                });
        }, ASK_EVERY_MS);
        return () => clearInterval(timer);
    }, [stage, arrived]);

    const ask = async (event: FormEvent) => {
        event.preventDefault();
        try {
            const welcome = await guestApi.arrive(arrive_url, name, consent, mayRecord, mayTranscribe);
            setArrived(welcome);
            setAnswers({ recording: mayRecord ? 'given' : null, transcript: mayTranscribe ? 'given' : null });
            setStage(welcome.guest.state);
        } catch (error) {
            const over = closedBy(error);
            if (over) {
                setStage(over);
                return;
            }
            const refusal = error instanceof MeetingRefusal ? error : new MeetingRefusal(0, {}, '');
            const fields = Object.entries(refusal.errors);
            setErrors(
                fields.length > 0
                    ? Object.fromEntries(fields.map(([field, messages]) => [field, errorText(t, messages[0] ?? '')]))
                    : { name: errorText(t, refusal) },
            );
        }
    };

    const leftRoom = (state_url: string) => {
        void guestApi.state(state_url).then(
            ({ state }) => setStage(state === 'turned_away' ? 'taken_out' : state === 'ended' ? 'ended' : 'left'),
            (error: unknown) => setStage(closedBy(error) === 'ended' ? 'ended' : 'left'),
        );
    };

    // The room asks only while it is recorded, also when recording was allowed after the guest came.
    const consents: RecordingConsent[] = arrived
        ? (['recording', 'transcript'] as const).map((kind) => ({
              kind,
              answer: answers[kind],
              onAnswer: async (given: boolean) => {
                  await guestApi.consentTo(arrived.consents_url, kind, given);
                  setAnswers((before) => ({ ...before, [kind]: answerAfter(before[kind], given) }));
              },
              privacyNoticeUrl: privacy_notice_url,
          }))
        : [];
    // Withdrawing stays as easy as agreeing was, also for who isn't in the room any more.
    const withdrawable = consents.filter((each) => each.answer === 'given' || each.answer === 'withdrawn');

    if (stage === 'admitted' && arrived) {
        return (
            <GuestFrame fill>
                <h1 className="sr-only">{meeting?.title ?? t('meetings.lobby.untitled')}</h1>
                <div className="min-h-0 flex-1">
                    <Suspense fallback={<p role="status">{t('meetings.room.connecting')}</p>}>
                        <MeetingRoom
                            title={meeting?.title ?? t('meetings.lobby.untitled')}
                            join={() => guestApi.token(arrived.token_url)}
                            names={{}}
                            panels={{
                                people: (recorded, transcribed) => (
                                    <p className="flex items-center gap-2 text-sm">
                                        {arrived.guest.name}
                                        {recorded.includes(`g:${arrived.guest.id}`) && <RecordedBadge />}
                                        {transcribed.includes(`g:${arrived.guest.id}`) && <TranscribedBadge />}
                                    </p>
                                ),
                            }}
                            consents={consents}
                            onLeft={() => leftRoom(arrived.state_url)}
                            sharesScreens={false}
                        />
                    </Suspense>
                </div>
            </GuestFrame>
        );
    }

    const said = SAID[stage];
    const message = said ? t(said) : null;

    return (
        <GuestFrame>
            <div className="grid gap-6">
                <PageHeader title={title} description={asking ? t('meetings.lobby.description') : undefined} />
                <div className="grid gap-6 md:grid-cols-2">
                    {stage === 'arriving' || stage === 'waiting' ? <DeviceCheck /> : null}
                    {message ? (
                        <div className="grid content-center gap-4">
                            <p role="status">{message}</p>
                            {withdrawable.map((each) => (
                                <RecordingAnswer key={each.kind} consent={each} over />
                            ))}
                        </div>
                    ) : (
                        <form onSubmit={(event) => void ask(event)} className="grid content-start gap-4">
                            <FieldGroup>
                                <Field>
                                    <FieldLabel htmlFor="guest-name">{t('meetings.lobby.name')}</FieldLabel>
                                    <Input
                                        id="guest-name"
                                        required
                                        maxLength={80}
                                        autoComplete="name"
                                        value={name}
                                        aria-invalid={!!errors.name}
                                        aria-describedby={errors.name ? 'guest-name-error' : undefined}
                                        onChange={(event) => setName(event.target.value)}
                                    />
                                    <FieldError id="guest-name-error">{errors.name}</FieldError>
                                </Field>
                                <Field orientation="horizontal">
                                    <Checkbox
                                        id="guest-consent"
                                        checked={consent}
                                        aria-invalid={!!errors.consent}
                                        aria-describedby={errors.consent ? 'guest-consent-error' : undefined}
                                        onCheckedChange={(checked) => setConsent(checked === true)}
                                    />
                                    <FieldLabel htmlFor="guest-consent">
                                        {t(
                                            privacy_notice_url
                                                ? 'meetings.lobby.consent'
                                                : 'meetings.lobby.consent_without_notice',
                                        )}
                                    </FieldLabel>
                                </Field>
                                <FieldError id="guest-consent-error">{errors.consent}</FieldError>
                                {meeting?.allows_recording && (
                                    <Field orientation="horizontal">
                                        <Checkbox
                                            id="guest-recording"
                                            checked={mayRecord}
                                            onCheckedChange={(checked) => setMayRecord(checked === true)}
                                        />
                                        <FieldLabel htmlFor="guest-recording">
                                            {t('meetings.lobby.recording')}
                                        </FieldLabel>
                                    </Field>
                                )}
                                {meeting?.can_transcribe && (
                                    <Field orientation="horizontal">
                                        <Checkbox
                                            id="guest-transcript"
                                            checked={mayTranscribe}
                                            onCheckedChange={(checked) => setMayTranscribe(checked === true)}
                                        />
                                        <FieldLabel htmlFor="guest-transcript">
                                            {t('meetings.lobby.transcript')}
                                        </FieldLabel>
                                    </Field>
                                )}
                                <PrivacyNoticeLink url={privacy_notice_url} />
                            </FieldGroup>
                            <div>
                                <Button type="submit">{t('meetings.lobby.ask')}</Button>
                            </div>
                        </form>
                    )}
                </div>
            </div>
        </GuestFrame>
    );
}
