import { DisconnectReason, type Participant, Room, RoomEvent } from 'livekit-client';
import { lazy, type ReactNode, Suspense, useEffect, useReducer, useRef, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';

import { type MeetingJoined } from './answers';
import { chosenDevices } from './devices';
import { type MessageKey, useTranslation } from './i18n';
import {
    CameraIcon,
    ChatIcon,
    CloseIcon,
    DevicesIcon,
    HandIcon,
    MicrophoneIcon,
    PeopleIcon,
    PhoneIcon,
    ReactionIcon,
    ScreenIcon,
    SpeakerViewIcon,
} from './icons';
import {
    asks,
    interruptedIn,
    recordedIn,
    recordsIn,
    RecordingAnswer,
    type RecordingConsent,
    RecordingNotice,
    RecordingNoticeOnPanel,
} from './recording';
import { REACTIONS, useSignals } from './signals';
import { Sounds, Stage, type View } from './stage';

// The room of a meeting on the media server, with livekit-client: everyone's camera and screen, their sound, and the
// buttons for the reader's own. Only the room's page loads it, so no other page carries the client.

type Connection = 'connecting' | 'connected' | 'reconnecting' | 'failed' | 'blocked' | 'lost';

// Why the media server lets someone go for good: taken out, the room closed, or the same person joined elsewhere.
// Any other end, such as a connection the client could not win back, leaves them a way back in.
const SENT_OUT = [
    DisconnectReason.PARTICIPANT_REMOVED,
    DisconnectReason.ROOM_DELETED,
    DisconnectReason.ROOM_CLOSED,
    DisconnectReason.DUPLICATE_IDENTITY,
];

/** What the room says while it isn't connected. */
const SAYS: Record<Exclude<Connection, 'connected'>, MessageKey> = {
    connecting: 'meetings.room.connecting',
    reconnecting: 'meetings.room.reconnecting',
    failed: 'meetings.room.failed',
    blocked: 'meetings.room.blocked',
    lost: 'meetings.room.lost',
};

// Few open the devices while in the room, so their select comes only then, not with every room.
const RoomDevices = lazy(async () => ({ default: (await import('./room-devices')).RoomDevices }));

/** What the room shows beside the videos: the meeting's chat, and its people, of whom some are recorded, with a host's controls. */
export type RoomPanels = {
    chat?: ReactNode;
    /** Who is recorded, and whose words are written down, each by identity. */
    people: (recorded: string[], transcribed: string[]) => ReactNode;
};

/** The media server's room for one reader, connected while the component is shown. */
function useLiveRoom(join: () => Promise<MeetingJoined>, onDisconnected: () => void) {
    const [connection, setConnection] = useState<Connection>('connecting');
    const [attempt, retry] = useReducer((count: number) => count + 1, 0);
    const [, refresh] = useReducer((count: number) => count + 1, 0);
    const [room] = useState(
        () =>
            new Room({
                adaptiveStream: true,
                dynacast: true,
                // Without it, a microphone near a loudspeaker records the voice of someone who didn't agree to be.
                audioCaptureDefaults: { echoCancellation: true },
            }),
    );
    const leaving = useRef(false);
    // Only a room the reader was in can let them go; one that drops them while joining failed to join.
    const joined = useRef(false);
    const disconnected = useRef(onDisconnected);
    disconnected.current = onDisconnected;

    useEffect(() => {
        const changes = [
            RoomEvent.ParticipantConnected,
            RoomEvent.ParticipantDisconnected,
            RoomEvent.TrackSubscribed,
            RoomEvent.TrackUnsubscribed,
            RoomEvent.TrackMuted,
            RoomEvent.TrackUnmuted,
            RoomEvent.LocalTrackPublished,
            RoomEvent.LocalTrackUnpublished,
            RoomEvent.ActiveSpeakersChanged,
            RoomEvent.AudioPlaybackStatusChanged,
            RoomEvent.RoomMetadataChanged,
        ];
        changes.forEach((change) => room.on(change, refresh));
        const reconnecting = () => setConnection('reconnecting');
        const reconnected = () => setConnection('connected');
        const gone = (reason?: DisconnectReason) => {
            if (!joined.current || leaving.current) {
                return;
            }
            if (reason !== undefined && SENT_OUT.includes(reason)) {
                disconnected.current();
            } else {
                joined.current = false;
                setConnection('lost');
            }
        };
        // The media server took the token, so what failed afterwards is the way of sound and picture to it.
        let signalled = false;
        const signalConnected = () => {
            signalled = true;
        };
        room.on(RoomEvent.Reconnecting, reconnecting);
        room.on(RoomEvent.Reconnected, reconnected);
        room.on(RoomEvent.Disconnected, gone);
        room.on(RoomEvent.SignalConnected, signalConnected);

        let cancelled = false;
        setConnection('connecting');
        void (async () => {
            try {
                const token = await join();
                if (cancelled) {
                    return;
                }
                await room.connect(token.url, token.token);
                if (cancelled) {
                    return;
                }
                joined.current = true;
                setConnection('connected');
                const choice = chosenDevices();
                // A device the browser refuses leaves the reader in the room without it; the button says it is off.
                await room.localParticipant
                    .setMicrophoneEnabled(choice.microphone && (await hasMicrophone()))
                    .catch(() => undefined);
                await room.localParticipant.setCameraEnabled(choice.camera).catch(() => undefined);
                refresh();
            } catch {
                if (!cancelled) {
                    setConnection(signalled ? 'blocked' : 'failed');
                }
            }
        })();

        return () => {
            cancelled = true;
            joined.current = false;
            leaving.current = true;
            changes.forEach((change) => room.off(change, refresh));
            room.off(RoomEvent.Reconnecting, reconnecting);
            room.off(RoomEvent.Reconnected, reconnected);
            room.off(RoomEvent.Disconnected, gone);
            room.off(RoomEvent.SignalConnected, signalConnected);
            void room.disconnect();
            leaving.current = false;
        };
    }, [room, attempt]);

    const leave = async () => {
        leaving.current = true;
        await room.disconnect();
    };

    return { room, connection, retry, refresh, leave };
}

/**
 * Whether the browser has a microphone at all. livekit-client reserves the microphone's place on the media server before
 * it asks the browser for one; where there is none, it cancels that reservation and leaves the rejection unhandled.
 */
async function hasMicrophone(): Promise<boolean> {
    const microphones = await Room.getLocalDevices('audioinput', false).catch(() => []);
    return microphones.length > 0;
}

/** Keeps a phone's screen on while the reader is in the room; where the browser refuses, it may still go dark. */
function useScreenAwake(awake: boolean) {
    useEffect(() => {
        if (!awake || typeof navigator === 'undefined' || !('wakeLock' in navigator)) {
            return;
        }
        let lock: WakeLockSentinel | undefined;
        let done = false;
        const request = () => {
            if (document.visibilityState !== 'visible') {
                return;
            }
            navigator.wakeLock.request('screen').then(
                (granted) => {
                    if (done) {
                        void granted.release();
                    } else {
                        lock = granted;
                    }
                },
                () => undefined,
            );
        };
        request();
        document.addEventListener('visibilitychange', request);
        return () => {
            done = true;
            document.removeEventListener('visibilitychange', request);
            void lock?.release();
        };
    }, [awake]);
}

/** Who is shown large in the speaker view: who speaks now or spoke last, else the first other one, else the reader. */
function useSpeaker(room: Room): Participant {
    const last = useRef<string | null>(null);
    const talking = room.activeSpeakers.find((participant) => participant !== room.localParticipant);
    if (talking) {
        last.current = talking.identity;
    }
    const others = [...room.remoteParticipants.values()];
    return others.find((participant) => participant.identity === last.current) ?? others[0] ?? room.localParticipant;
}

/**
 * The room: the videos of everyone in it, a shared screen large, the reader's own buttons below, and beside it the
 * meeting's chat, its people or the reader's devices. `names` names members by their key; a guest is named as they gave it. `waiting` names
 * the guests a host could let in, who are shown above the videos until the people beside them are. Who may not share
 * a screen, as a guest, gets no button for it: `sharesScreens` is false. `consents` ask the reader whether they may
 * be recorded, and whether their words may be written down, while the room's recording keeps either. `calling` stands
 * where the room says that the reader is alone, and goes for good once anyone else comes in. Until someone does, leaving
 * runs `onHangUp` in place of `onLeft`, also before the reader's own connection stands, and the host's actions wait.
 * `onLeave` runs in place of `onLeft` once the reader left with the button, not when the media server let them go.
 */
export function MeetingRoom({
    title,
    join,
    names,
    panels,
    onLeft,
    actions,
    waiting = [],
    sharesScreens = true,
    consents = [],
    calling,
    onHangUp,
    onLeave = onLeft,
}: {
    title: string;
    join: () => Promise<MeetingJoined>;
    names: Record<string, string>;
    panels: RoomPanels;
    onLeft: () => void;
    /** What the reader may do with the meeting itself, such as end or record it, once nothing rings any more. */
    actions?: ReactNode;
    waiting?: string[];
    sharesScreens?: boolean;
    consents?: RecordingConsent[];
    calling?: ReactNode;
    onHangUp?: () => void;
    onLeave?: () => void;
}) {
    const { t } = useTranslation();
    const { room, connection, retry, refresh, leave } = useLiveRoom(join, onLeft);
    const alone = connection === 'connected' && room.remoteParticipants.size === 0;
    // Whom the call rings for came in once anyone did, whatever `calling` still says; until then it rings, also while
    // the reader's own connection isn't there yet or failed.
    const met = useRef(false);
    if (room.remoteParticipants.size > 0) {
        met.current = true;
    }
    const ringing = Boolean(calling) && !met.current;
    const signals = useSignals(room);
    const speaker = useSpeaker(room);
    useScreenAwake(connection === 'connected');
    const [panel, setPanel] = useState<'chat' | 'people' | 'devices' | null>(null);
    const [view, setView] = useState<View>('grid');
    const [reacting, setReacting] = useState(false);
    const local = room.localParticipant;
    const everyone: Participant[] = [local, ...room.remoteParticipants.values()];
    const nameOf = (participant: Participant) =>
        participant === local
            ? t('meetings.you')
            : (names[participant.identity] ?? (participant.name || t('meetings.someone')));
    const records = recordsIn(room.metadata);
    const recorded = recordedIn(room.metadata);
    const transcribed = recordedIn(room.metadata, 'transcribed');
    const asked = consents.filter((consent) => asks(records, consent.kind));
    const raised = signals.hands.flatMap((identity) => {
        const participant = everyone.find((someone) => someone.identity === identity);
        return participant ? [nameOf(participant)] : [];
    });
    const panelTitle = {
        chat: t('meetings.room.chat'),
        people: t('meetings.room.people'),
        devices: t('meetings.room.devices'),
    };

    const toggle = async (device: 'microphone' | 'camera' | 'screen') => {
        try {
            if (device === 'microphone') {
                const on = !local.isMicrophoneEnabled;
                if (!on || (await hasMicrophone())) {
                    await local.setMicrophoneEnabled(on);
                }
            } else if (device === 'camera') {
                await local.setCameraEnabled(!local.isCameraEnabled);
            } else {
                await local.setScreenShareEnabled(!local.isScreenShareEnabled);
            }
        } catch {
            // The browser refused, or the reader closed its picker: the button keeps saying what is on.
        }
        refresh();
    };

    const shownPanel = panel === 'chat' && !panels.chat ? null : panel;

    return (
        <section aria-label={t('meetings.room.label')} className="@container flex h-full min-h-0 flex-col gap-3">
            <RecordingNotice records={records} interrupted={interruptedIn(room.metadata)} />
            <div className="flex min-h-0 flex-1 gap-3">
                <div className="relative min-h-0 flex-1 overflow-y-auto">
                    {asked.length > 0 && (
                        <div className="mb-3 grid gap-3 rounded-lg border p-3">
                            {asked.map((consent) => (
                                <RecordingAnswer key={consent.kind} consent={consent} />
                            ))}
                        </div>
                    )}
                    {waiting.length > 0 && shownPanel !== 'people' && (
                        <div
                            role="status"
                            className="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted p-3 text-sm"
                        >
                            <span>{t('meetings.room.waiting', { names: waiting.join(', ') })}</span>
                            <Button type="button" size="sm" onClick={() => setPanel('people')}>
                                {t('meetings.room.show_waiting')}
                            </Button>
                        </div>
                    )}
                    {raised.length > 0 && (
                        <p role="status" className="mb-3 rounded-lg border p-3 text-sm">
                            {t('meetings.room.hands', { names: raised.join(', ') })}
                        </p>
                    )}
                    {connection === 'connected' && !room.canPlaybackAudio && (
                        <div
                            role="status"
                            className="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted p-3 text-sm"
                        >
                            <span>{t('meetings.room.audio_blocked')}</span>
                            <Button type="button" size="sm" onClick={() => void room.startAudio().then(refresh)}>
                                {t('meetings.room.start_audio')}
                            </Button>
                        </div>
                    )}
                    {connection !== 'connected' && (
                        <div role="status" className="grid place-items-center gap-3 p-8 text-center">
                            <p>{t(SAYS[connection])}</p>
                            {(connection === 'failed' || connection === 'blocked') && (
                                <Button type="button" onClick={retry}>
                                    {t('meetings.room.retry')}
                                </Button>
                            )}
                            {connection === 'lost' && (
                                <Button type="button" onClick={retry}>
                                    {t('meetings.room.reconnect')}
                                </Button>
                            )}
                        </div>
                    )}
                    {connection !== 'failed' && connection !== 'blocked' && connection !== 'lost' && (
                        <Stage
                            everyone={everyone}
                            local={local}
                            nameOf={nameOf}
                            view={view}
                            speaker={speaker}
                            signals={signals}
                        />
                    )}
                    {alone &&
                        (ringing ? (
                            calling
                        ) : (
                            <p className="mt-3 text-center text-sm text-muted-foreground">{t('meetings.room.alone')}</p>
                        ))}
                    <Sounds participants={[...room.remoteParticipants.values()]} />
                </div>
                {(shownPanel ?? panels.chat) && (
                    <aside
                        hidden={!shownPanel}
                        aria-label={shownPanel ? panelTitle[shownPanel] : undefined}
                        className="fixed inset-0 z-40 flex min-h-0 flex-col gap-2 bg-background p-3 md:static md:z-auto md:w-96 md:rounded-lg md:border md:p-3"
                    >
                        {records && <RecordingNoticeOnPanel records={records} />}
                        <div className="flex items-center justify-between gap-2">
                            <h2 className="font-medium">{shownPanel && panelTitle[shownPanel]}</h2>
                            <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                aria-label={t('meetings.room.hide_panel')}
                                onClick={() => setPanel(null)}
                            >
                                <CloseIcon />
                            </Button>
                        </div>
                        <div className="min-h-0 flex-1 overflow-y-auto">
                            {/* The chat stays while the room is open, so it hears what is written meanwhile; a column, so its
                                history scrolls and where to write stays in view. */}
                            {panels.chat && (
                                <div hidden={shownPanel !== 'chat'} className="flex h-full flex-col">
                                    {panels.chat}
                                </div>
                            )}
                            {shownPanel === 'people' && panels.people(recorded ?? [], transcribed ?? [])}
                            {shownPanel === 'devices' && (
                                <Suspense fallback={null}>
                                    <RoomDevices room={room} />
                                </Suspense>
                            )}
                        </div>
                    </aside>
                )}
            </div>
            {reacting && (
                <div
                    role="group"
                    aria-label={t('meetings.room.reactions')}
                    className="flex flex-wrap justify-center gap-1"
                >
                    {REACTIONS.map((reaction) => (
                        <Button
                            key={reaction}
                            type="button"
                            variant="ghost"
                            size="icon"
                            aria-label={t('meetings.room.react_with', { reaction })}
                            onClick={() => {
                                signals.react(reaction);
                                setReacting(false);
                            }}
                        >
                            <span className="text-xl">{reaction}</span>
                        </Button>
                    ))}
                </div>
            )}
            <div
                role="toolbar"
                aria-label={title}
                className="flex flex-wrap items-center justify-center gap-2 border-t pt-3"
            >
                <Button
                    type="button"
                    variant={local.isMicrophoneEnabled ? 'secondary' : 'outline'}
                    aria-pressed={local.isMicrophoneEnabled}
                    disabled={connection !== 'connected'}
                    onClick={() => void toggle('microphone')}
                >
                    <MicrophoneIcon off={!local.isMicrophoneEnabled} />
                    <span className="@max-7xl:sr-only">
                        {local.isMicrophoneEnabled
                            ? t('meetings.devices.microphone_off')
                            : t('meetings.devices.microphone_on')}
                    </span>
                </Button>
                <Button
                    type="button"
                    variant={local.isCameraEnabled ? 'secondary' : 'outline'}
                    aria-pressed={local.isCameraEnabled}
                    disabled={connection !== 'connected'}
                    onClick={() => void toggle('camera')}
                >
                    <CameraIcon off={!local.isCameraEnabled} />
                    <span className="@max-7xl:sr-only">
                        {local.isCameraEnabled ? t('meetings.devices.camera_off') : t('meetings.devices.camera_on')}
                    </span>
                </Button>
                {sharesScreens &&
                    typeof navigator !== 'undefined' &&
                    'getDisplayMedia' in (navigator.mediaDevices ?? {}) && (
                        <Button
                            type="button"
                            variant={local.isScreenShareEnabled ? 'secondary' : 'outline'}
                            aria-pressed={local.isScreenShareEnabled}
                            disabled={connection !== 'connected'}
                            onClick={() => void toggle('screen')}
                        >
                            <ScreenIcon />
                            <span className="@max-7xl:sr-only">
                                {local.isScreenShareEnabled
                                    ? t('meetings.room.screen_off')
                                    : t('meetings.room.screen_on')}
                            </span>
                        </Button>
                    )}
                <Button
                    type="button"
                    variant={signals.handUp ? 'secondary' : 'outline'}
                    aria-pressed={signals.handUp}
                    disabled={connection !== 'connected'}
                    onClick={() => void signals.raise(!signals.handUp)}
                >
                    <HandIcon />
                    <span className="@max-7xl:sr-only">
                        {signals.handUp ? t('meetings.room.lower_hand') : t('meetings.room.raise_hand')}
                    </span>
                </Button>
                <Button
                    type="button"
                    variant={reacting ? 'secondary' : 'outline'}
                    aria-expanded={reacting}
                    disabled={connection !== 'connected'}
                    onClick={() => setReacting(!reacting)}
                >
                    <ReactionIcon />
                    <span className="@max-7xl:sr-only">{t('meetings.room.react')}</span>
                </Button>
                <Button
                    type="button"
                    variant={view === 'speaker' ? 'secondary' : 'outline'}
                    aria-pressed={view === 'speaker'}
                    onClick={() => setView(view === 'speaker' ? 'grid' : 'speaker')}
                >
                    <SpeakerViewIcon />
                    <span className="@max-7xl:sr-only">{t('meetings.room.speaker_view')}</span>
                </Button>
                {panels.chat && (
                    <Button
                        type="button"
                        variant={shownPanel === 'chat' ? 'secondary' : 'outline'}
                        aria-pressed={shownPanel === 'chat'}
                        onClick={() => setPanel(shownPanel === 'chat' ? null : 'chat')}
                    >
                        <ChatIcon />
                        <span className="@max-7xl:sr-only">{t('meetings.room.chat')}</span>
                    </Button>
                )}
                <Button
                    type="button"
                    variant={shownPanel === 'people' ? 'secondary' : 'outline'}
                    aria-pressed={shownPanel === 'people'}
                    onClick={() => setPanel(shownPanel === 'people' ? null : 'people')}
                >
                    <PeopleIcon />
                    <span className="@max-7xl:sr-only">{t('meetings.room.people')}</span>
                    {waiting.length > 0 && <Badge aria-hidden>{waiting.length}</Badge>}
                </Button>
                <Button
                    type="button"
                    variant={shownPanel === 'devices' ? 'secondary' : 'outline'}
                    aria-pressed={shownPanel === 'devices'}
                    disabled={connection !== 'connected'}
                    onClick={() => setPanel(shownPanel === 'devices' ? null : 'devices')}
                >
                    <DevicesIcon />
                    <span className="@max-7xl:sr-only">{t('meetings.room.devices')}</span>
                </Button>
                {/* Leaving and a host's ending wrap together, so a narrow screen never shows leaving on a line of its own. */}
                <div className="flex flex-wrap items-center justify-center gap-2">
                    {!ringing && actions}
                    <Button
                        type="button"
                        variant="destructive"
                        onClick={() => {
                            // Hanging up may fail, and then the reader is still in the room; its end closes the room.
                            if (ringing && onHangUp) {
                                onHangUp();
                            } else {
                                void leave().then(onLeave);
                            }
                        }}
                    >
                        <PhoneIcon hangUp />
                        {t('meetings.room.leave')}
                    </Button>
                </div>
            </div>
        </section>
    );
}
