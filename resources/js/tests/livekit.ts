import { vi } from 'vite-plus/test';

// A stand-in for livekit-client: a room that connects at once and lets the test bring participants in and out, as
// the media server would. `vi.mock('livekit-client', () => livekit)` in a test file puts it in place.

type Listener = (...args: unknown[]) => void;

export class FakeParticipant {
    isSpeaking = false;
    isMicrophoneEnabled = false;
    isCameraEnabled = false;
    isScreenShareEnabled = false;

    constructor(
        readonly identity: string,
        readonly name = '',
    ) {}

    private readonly published = new Map<string, unknown>();

    getTrackPublication(source: string) {
        return this.published.get(source);
    }

    /** Shows the participant's screen, as a track the room may attach to its element. */
    shareScreen() {
        this.published.set('screen_share', { isMuted: false, track: { attach: vi.fn(), detach: vi.fn() } });
    }

    async setMicrophoneEnabled(on: boolean) {
        this.isMicrophoneEnabled = on;
    }

    async setCameraEnabled(on: boolean) {
        this.isCameraEnabled = on;
    }

    async setScreenShareEnabled(on: boolean) {
        this.isScreenShareEnabled = on;
    }

    readonly publishData = vi.fn(async (_payload: Uint8Array, _options: unknown) => undefined);
}

/** A device of the reader's browser, as the media devices list it. */
export function device(kind: string, deviceId: string, label: string) {
    return { kind, deviceId, label, groupId: '' };
}

export class FakeRoom {
    static last: FakeRoom;
    /** Whether the next connection fails before the media server answered: it disconnects, then throws. */
    static failNextConnect = false;
    /**
     * Whether the next connection fails as LiveKit's does when the media server answered but no way for sound and
     * picture is found: it says the signal connected, disconnects, then throws.
     */
    static failNextMedia = false;
    /** One device of each kind, unnamed, as a browser lists them before it may use any. */
    static readonly getLocalDevices = vi.fn(async (kind: string, _ask: boolean): Promise<unknown[]> => [
        device(kind, 'default', ''),
    ]);
    readonly localParticipant = new FakeParticipant('p:1');
    readonly remoteParticipants = new Map<string, FakeParticipant>();
    activeSpeakers: FakeParticipant[] = [];
    metadata: string | undefined = undefined;
    canPlaybackAudio = true;
    readonly startAudio = vi.fn(async () => {
        this.canPlaybackAudio = true;
    });
    readonly switchActiveDevice = vi.fn(async (_kind: string, _deviceId: string) => true);
    readonly getActiveDevice = vi.fn((_kind: string): string | undefined => undefined);
    private readonly listeners = new Map<string, Set<Listener>>();
    readonly connect = vi.fn(async (_url: string, _token: string) => {
        if (FakeRoom.failNextConnect) {
            FakeRoom.failNextConnect = false;
            this.emit('disconnected');
            throw new Error('could not establish signal connection');
        }
        if (FakeRoom.failNextMedia) {
            FakeRoom.failNextMedia = false;
            this.emit('signalConnected');
            this.emit('disconnected');
            throw new Error('could not establish pc connection');
        }
    });
    readonly disconnect = vi.fn(async () => this.emit('disconnected'));

    constructor(readonly options: { audioCaptureDefaults?: { echoCancellation?: boolean } } = {}) {
        FakeRoom.last = this;
    }

    on(event: string, listener: Listener) {
        this.listeners.set(event, (this.listeners.get(event) ?? new Set()).add(listener));
        return this;
    }

    off(event: string, listener: Listener) {
        this.listeners.get(event)?.delete(listener);
        return this;
    }

    emit(event: string, ...args: unknown[]) {
        this.listeners.get(event)?.forEach((listener) => listener(...args));
    }

    /** `identity` comes into the room, called `name` as their token says. */
    arrive(identity: string, name = '') {
        const participant = new FakeParticipant(identity, name);
        this.remoteParticipants.set(identity, participant);
        this.emit('participantConnected', participant);
    }

    /**
     * The server says who is recorded, or that nobody is any more, as it writes it into the room; with `records`, what
     * the recording keeps, and whose words it writes down.
     */
    record(attendees: string[] | null, interrupted = false, records?: string, transcribed: string[] = []) {
        this.metadata = JSON.stringify({
            recording: attendees && { attendees, interrupted, ...(records && { records, transcribed }) },
        });
        this.emit('roomMetadataChanged', this.metadata);
    }

    /** `identity` sends the others what the meetings send over the data channel. */
    signal(identity: string, signal: unknown, topic = 'meetings') {
        const payload = new TextEncoder().encode(JSON.stringify(signal));
        this.emit('dataReceived', payload, this.remoteParticipants.get(identity), undefined, topic);
    }
}

/** LiveKit's reasons for letting someone go, as many as the tests use. */
export const DisconnectReason = {
    CLIENT_INITIATED: 1,
    DUPLICATE_IDENTITY: 2,
    PARTICIPANT_REMOVED: 4,
    ROOM_DELETED: 5,
    SIGNAL_CLOSE: 9,
    ROOM_CLOSED: 10,
} as const;

export const livekit = {
    Room: FakeRoom,
    RoomEvent: {
        ParticipantConnected: 'participantConnected',
        ParticipantDisconnected: 'participantDisconnected',
        TrackSubscribed: 'trackSubscribed',
        TrackUnsubscribed: 'trackUnsubscribed',
        TrackMuted: 'trackMuted',
        TrackUnmuted: 'trackUnmuted',
        LocalTrackPublished: 'localTrackPublished',
        LocalTrackUnpublished: 'localTrackUnpublished',
        ActiveSpeakersChanged: 'activeSpeakersChanged',
        AudioPlaybackStatusChanged: 'audioPlaybackChanged',
        DataReceived: 'dataReceived',
        RoomMetadataChanged: 'roomMetadataChanged',
        MediaDevicesChanged: 'mediaDevicesChanged',
        Reconnecting: 'reconnecting',
        Reconnected: 'reconnected',
        SignalConnected: 'signalConnected',
        Disconnected: 'disconnected',
    },
    Track: { Source: { Camera: 'camera', Microphone: 'microphone', ScreenShare: 'screen_share' } },
    DisconnectReason,
};
