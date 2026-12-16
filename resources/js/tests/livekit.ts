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
}

export class FakeRoom {
    static last: FakeRoom;
    readonly localParticipant = new FakeParticipant('p:1');
    readonly remoteParticipants = new Map<string, FakeParticipant>();
    private readonly listeners = new Map<string, Set<Listener>>();
    readonly connect = vi.fn(async (_url: string, _token: string) => undefined);
    readonly disconnect = vi.fn(async () => this.emit('disconnected'));

    constructor() {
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
        this.remoteParticipants.set(identity, new FakeParticipant(identity, name));
        this.emit('participantConnected');
    }
}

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
        Reconnecting: 'reconnecting',
        Reconnected: 'reconnected',
        Disconnected: 'disconnected',
    },
    Track: { Source: { Camera: 'camera', Microphone: 'microphone', ScreenShare: 'screen_share' } },
};
