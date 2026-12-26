import { onTestFinished, vi } from 'vite-plus/test';

/** Web Audio as far as the tones use it, keeping every context it made. */
export class FakeAudioContext {
    static made: FakeAudioContext[] = [];
    readonly currentTime = 0;
    readonly destination = {};
    readonly close = vi.fn(async () => undefined);
    readonly volume = { gain: { value: 0, setValueAtTime: vi.fn() }, connect: vi.fn() };
    readonly tone = { frequency: { setValueAtTime: vi.fn() }, connect: vi.fn(), start: vi.fn() };

    constructor() {
        FakeAudioContext.made.push(this);
    }

    createGain() {
        return this.volume;
    }

    createOscillator() {
        return this.tone;
    }
}

/** A browser that plays sound, once the reader acted on the page when `active`. */
export function playsSound(active: boolean) {
    FakeAudioContext.made = [];
    vi.stubGlobal('AudioContext', FakeAudioContext);
    Object.defineProperty(navigator, 'userActivation', { value: { hasBeenActive: active }, configurable: true });
    onTestFinished(() => {
        vi.unstubAllGlobals();
        Reflect.deleteProperty(navigator, 'userActivation');
    });
}

/** The browser's locks as far as the ringtone asks for them, shared by all that is rendered, as by all tabs. */
export function sharesLocks() {
    const held = new Set<string>();
    const request = async (name: string, _options: { ifAvailable: true }, use: (lock: object | null) => unknown) => {
        if (held.has(name)) {
            return use(null);
        }
        held.add(name);
        try {
            return await use({ name });
        } finally {
            held.delete(name);
        }
    };
    Object.defineProperty(navigator, 'locks', { value: { request }, configurable: true });
    onTestFinished(() => void Reflect.deleteProperty(navigator, 'locks'));
}
