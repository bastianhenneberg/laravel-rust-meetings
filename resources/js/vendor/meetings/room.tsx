import { type Participant, type RemoteTrack, Room, RoomEvent, Track, type TrackPublication } from 'livekit-client';
import { type ReactNode, useEffect, useReducer, useRef, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';

import { type MeetingJoined } from './answers';
import { chosenDevices } from './devices';
import { useTranslation } from './i18n';
import { CameraIcon, ChatIcon, CloseIcon, MicrophoneIcon, PeopleIcon, PhoneIcon, ScreenIcon } from './icons';

// The room of a meeting on the media server, with livekit-client: everyone's camera and screen, their sound, and the
// buttons for the reader's own. Only the room's page loads it, so no other page carries the client.

type Connection = 'connecting' | 'connected' | 'reconnecting' | 'failed';

/** What the room shows beside the videos: the meeting's chat, and its people with a host's controls. */
export type RoomPanels = { chat?: ReactNode; people: ReactNode };

/** The media server's room for one reader, connected while the component is shown. */
function useLiveRoom(join: () => Promise<MeetingJoined>, onDisconnected: () => void) {
    const [connection, setConnection] = useState<Connection>('connecting');
    const [attempt, retry] = useReducer((count: number) => count + 1, 0);
    const [, refresh] = useReducer((count: number) => count + 1, 0);
    const [room] = useState(() => new Room({ adaptiveStream: true, dynacast: true }));
    const leaving = useRef(false);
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
        ];
        changes.forEach((change) => room.on(change, refresh));
        const reconnecting = () => setConnection('reconnecting');
        const reconnected = () => setConnection('connected');
        const gone = () => {
            if (!leaving.current) {
                disconnected.current();
            }
        };
        room.on(RoomEvent.Reconnecting, reconnecting);
        room.on(RoomEvent.Reconnected, reconnected);
        room.on(RoomEvent.Disconnected, gone);

        let cancelled = false;
        setConnection('connecting');
        void (async () => {
            try {
                const joined = await join();
                if (cancelled) {
                    return;
                }
                await room.connect(joined.url, joined.token);
                if (cancelled) {
                    return;
                }
                setConnection('connected');
                const choice = chosenDevices();
                // A device the browser refuses leaves the reader in the room without it; the button says it is off.
                await room.localParticipant.setMicrophoneEnabled(choice.microphone).catch(() => undefined);
                await room.localParticipant.setCameraEnabled(choice.camera).catch(() => undefined);
                refresh();
            } catch {
                if (!cancelled) {
                    setConnection('failed');
                }
            }
        })();

        return () => {
            cancelled = true;
            leaving.current = true;
            changes.forEach((change) => room.off(change, refresh));
            room.off(RoomEvent.Reconnecting, reconnecting);
            room.off(RoomEvent.Reconnected, reconnected);
            room.off(RoomEvent.Disconnected, gone);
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

/** A track shown in its element while both are there. */
function Media({ track, kind, label }: { track: Track; kind: 'video' | 'audio'; label?: string }) {
    const element = useRef<HTMLVideoElement & HTMLAudioElement>(null);
    useEffect(() => {
        const shown = element.current;
        if (!shown) {
            return;
        }
        track.attach(shown);
        return () => {
            track.detach(shown);
        };
    }, [track]);
    return kind === 'video' ? (
        <video ref={element} aria-label={label} autoPlay playsInline muted className="size-full object-contain" />
    ) : (
        <audio ref={element} autoPlay />
    );
}

function shownTrack(publication: TrackPublication | undefined): Track | undefined {
    return publication && !publication.isMuted ? publication.track : undefined;
}

function Tile({
    participant,
    name,
    source,
    local,
}: {
    participant: Participant;
    name: string;
    source: Track.Source.Camera | Track.Source.ScreenShare;
    local: boolean;
}) {
    const { t } = useTranslation();
    const video = shownTrack(participant.getTrackPublication(source));
    const microphone = participant.getTrackPublication(Track.Source.Microphone);
    const muted = !microphone || microphone.isMuted;
    const screen = source === Track.Source.ScreenShare;
    const label = screen ? (local ? t('meetings.room.own_screen') : t('meetings.room.screen_of', { name })) : name;
    const identity = participant.identity;

    return (
        <figure
            aria-label={label}
            className={`relative grid aspect-video min-h-0 place-items-center overflow-hidden rounded-lg bg-muted ${
                participant.isSpeaking && !screen ? 'ring-2 ring-primary' : ''
            } ${screen ? 'sm:col-span-2' : ''}`}
        >
            {video ? (
                <div className={`size-full ${local && !screen ? '-scale-x-100' : ''}`}>
                    <Media track={video} kind="video" label={label} />
                </div>
            ) : (
                <span
                    aria-hidden
                    className="grid size-16 place-items-center rounded-full bg-background text-xl font-medium"
                >
                    {name.slice(0, 1).toUpperCase()}
                </span>
            )}
            <figcaption className="absolute bottom-2 left-2 flex max-w-[calc(100%-1rem)] items-center gap-1 rounded bg-background/80 px-2 py-0.5 text-sm">
                {!screen && muted && (
                    <span role="img" aria-label={t('meetings.room.muted', { name })}>
                        <MicrophoneIcon off />
                    </span>
                )}
                <span className="truncate">{label}</span>
                {identity.startsWith('g:') && <Badge variant="outline">{t('meetings.guest')}</Badge>}
                {identity.startsWith('a:') && <Badge variant="outline">{t('meetings.agent')}</Badge>}
            </figcaption>
        </figure>
    );
}

/**
 * The room: the videos of everyone in it, their screens first, the reader's own buttons below, and beside it the
 * meeting's chat or its people. `names` names members by their key; a guest is named as they gave it. `waiting` names
 * the guests a host could let in, who are shown above the videos until the people beside them are.
 */
export function MeetingRoom({
    title,
    join,
    names,
    panels,
    onLeft,
    hostActions,
    waiting = [],
}: {
    title: string;
    join: () => Promise<MeetingJoined>;
    names: Record<string, string>;
    panels: RoomPanels;
    onLeft: () => void;
    hostActions?: ReactNode;
    waiting?: string[];
}) {
    const { t } = useTranslation();
    const { room, connection, retry, refresh, leave } = useLiveRoom(join, onLeft);
    const [panel, setPanel] = useState<'chat' | 'people' | null>(null);
    const local = room.localParticipant;
    const everyone: Participant[] = [local, ...room.remoteParticipants.values()];
    const nameOf = (participant: Participant) =>
        participant === local
            ? t('meetings.you')
            : (names[participant.identity] ?? (participant.name || t('meetings.someone')));
    const screens = everyone.filter((participant) =>
        shownTrack(participant.getTrackPublication(Track.Source.ScreenShare)),
    );
    const sounds = [...room.remoteParticipants.values()].flatMap((participant) => {
        const sound = shownTrack(participant.getTrackPublication(Track.Source.Microphone));
        return sound ? [{ key: participant.identity, track: sound as RemoteTrack }] : [];
    });

    const toggle = async (device: 'microphone' | 'camera' | 'screen') => {
        try {
            if (device === 'microphone') {
                await local.setMicrophoneEnabled(!local.isMicrophoneEnabled);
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
            <div className="flex min-h-0 flex-1 gap-3">
                <div className="relative min-h-0 flex-1 overflow-y-auto">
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
                    {connection !== 'connected' && (
                        <div role="status" className="grid place-items-center gap-3 p-8 text-center">
                            <p>
                                {connection === 'failed'
                                    ? t('meetings.room.failed')
                                    : connection === 'reconnecting'
                                      ? t('meetings.room.reconnecting')
                                      : t('meetings.room.connecting')}
                            </p>
                            {connection === 'failed' && (
                                <Button type="button" onClick={retry}>
                                    {t('meetings.room.retry')}
                                </Button>
                            )}
                        </div>
                    )}
                    {connection !== 'failed' && (
                        <div className="grid auto-rows-fr grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
                            {screens.map((participant) => (
                                <Tile
                                    key={`${participant.identity}-screen`}
                                    participant={participant}
                                    name={nameOf(participant)}
                                    source={Track.Source.ScreenShare}
                                    local={participant === local}
                                />
                            ))}
                            {everyone.map((participant) => (
                                <Tile
                                    key={participant.identity || 'me'}
                                    participant={participant}
                                    name={nameOf(participant)}
                                    source={Track.Source.Camera}
                                    local={participant === local}
                                />
                            ))}
                        </div>
                    )}
                    {connection === 'connected' && room.remoteParticipants.size === 0 && (
                        <p className="mt-3 text-center text-sm text-muted-foreground">{t('meetings.room.alone')}</p>
                    )}
                    {sounds.map((sound) => (
                        <Media key={sound.key} track={sound.track} kind="audio" />
                    ))}
                </div>
                {shownPanel && (
                    <aside
                        aria-label={shownPanel === 'chat' ? t('meetings.room.chat') : t('meetings.room.people')}
                        className="fixed inset-0 z-40 flex min-h-0 flex-col gap-2 bg-background p-3 md:static md:z-auto md:w-96 md:rounded-lg md:border md:p-3"
                    >
                        <div className="flex items-center justify-between gap-2">
                            <h2 className="font-medium">
                                {shownPanel === 'chat' ? t('meetings.room.chat') : t('meetings.room.people')}
                            </h2>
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
                            {shownPanel === 'chat' ? panels.chat : panels.people}
                        </div>
                    </aside>
                )}
            </div>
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
                    <span className="@max-5xl:sr-only">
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
                    <span className="@max-5xl:sr-only">
                        {local.isCameraEnabled ? t('meetings.devices.camera_off') : t('meetings.devices.camera_on')}
                    </span>
                </Button>
                {typeof navigator !== 'undefined' && 'getDisplayMedia' in (navigator.mediaDevices ?? {}) && (
                    <Button
                        type="button"
                        variant={local.isScreenShareEnabled ? 'secondary' : 'outline'}
                        aria-pressed={local.isScreenShareEnabled}
                        disabled={connection !== 'connected'}
                        onClick={() => void toggle('screen')}
                    >
                        <ScreenIcon />
                        <span className="@max-5xl:sr-only">
                            {local.isScreenShareEnabled ? t('meetings.room.screen_off') : t('meetings.room.screen_on')}
                        </span>
                    </Button>
                )}
                {panels.chat && (
                    <Button
                        type="button"
                        variant={shownPanel === 'chat' ? 'secondary' : 'outline'}
                        aria-pressed={shownPanel === 'chat'}
                        onClick={() => setPanel(shownPanel === 'chat' ? null : 'chat')}
                    >
                        <ChatIcon />
                        <span className="@max-5xl:sr-only">{t('meetings.room.chat')}</span>
                    </Button>
                )}
                <Button
                    type="button"
                    variant={shownPanel === 'people' ? 'secondary' : 'outline'}
                    aria-pressed={shownPanel === 'people'}
                    onClick={() => setPanel(shownPanel === 'people' ? null : 'people')}
                >
                    <PeopleIcon />
                    <span className="@max-5xl:sr-only">{t('meetings.room.people')}</span>
                    {waiting.length > 0 && <Badge aria-hidden>{waiting.length}</Badge>}
                </Button>
                {hostActions}
                <Button
                    type="button"
                    variant="destructive"
                    onClick={() => {
                        void leave().then(onLeft);
                    }}
                >
                    <PhoneIcon hangUp />
                    {t('meetings.room.leave')}
                </Button>
            </div>
        </section>
    );
}
