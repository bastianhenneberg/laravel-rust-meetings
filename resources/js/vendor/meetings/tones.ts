import { useEffect } from 'react';

import { type MeetingsApi } from './api';

/** A tone that repeats: its notes, when each starts and how long it sounds, in seconds, and when it starts over. */
type Tone = { notes: { hz: number; at: number; lasts: number }[]; every: number; volume: number };

// The ring a caller hears while the other side rings, as telephones in Germany sound it (ITU-T E.180, Supplement 2):
// 425 Hz, a second on, four off. Quiet, as it plays beside the room's own sound.
const RINGBACK: Tone = { notes: [{ hz: 425, at: 0, lasts: 1 }], every: 5, volume: 0.05 };

const RINGTONE: Tone = {
    notes: [
        { hz: 659, at: 0, lasts: 0.2 },
        { hz: 880, at: 0.25, lasts: 0.2 },
        { hz: 659, at: 0.5, lasts: 0.2 },
        { hz: 880, at: 0.75, lasts: 0.4 },
    ],
    every: 3,
    volume: 0.15,
};

// The tabs of the application share it, so that a call rings in one of them only.
const RINGTONE_LOCK = 'meetings.ringtone';

/**
 * Browsers play sound only after the reader did something on the page. Without that, or without Web Audio, a tone
 * stays silent.
 */
function mayPlay(): boolean {
    return typeof AudioContext !== 'undefined' && Boolean(navigator.userActivation?.hasBeenActive);
}

/** Plays `tone` until the function it returns is called. */
function play(tone: Tone): () => void {
    const context = new AudioContext();
    const volume = context.createGain();
    volume.gain.value = 0;
    volume.connect(context.destination);
    const oscillator = context.createOscillator();
    oscillator.connect(volume);
    oscillator.start();

    const sound = () => {
        const now = context.currentTime;
        for (const { hz, at, lasts } of tone.notes) {
            oscillator.frequency.setValueAtTime(hz, now + at);
            volume.gain.setValueAtTime(tone.volume, now + at);
            volume.gain.setValueAtTime(0, now + at + lasts);
        }
    };
    sound();
    const repeats = window.setInterval(sound, tone.every * 1000);

    return () => {
        window.clearInterval(repeats);
        void context.close();
    };
}

/** Plays the ringback tone for as long as the component that uses it is shown. */
export function useRingback() {
    useEffect(() => (mayPlay() ? play(RINGBACK) : undefined), []);
}

/**
 * Plays the ringtone while `rings`, in one of the reader's tabs, unless they turned it off. Whether they did is asked
 * when it rings, so no page has to load it before; without an answer it stays silent, as the call is shown anyway.
 */
export function useRingtone(rings: boolean, api: MeetingsApi) {
    const { base } = api;
    useEffect(() => {
        if (!rings || !mayPlay()) {
            return;
        }
        const over = new AbortController();
        const ring = async () => {
            const wanted = await api.settings().then(
                (settings) => settings.ring_sound,
                () => false,
            );
            if (!wanted || over.signal.aborted) {
                return;
            }
            const silence = play(RINGTONE);
            await new Promise((ended) => over.signal.addEventListener('abort', ended, { once: true }));
            silence();
        };
        // Browsers offer locks only on a secure page.
        if (navigator.locks) {
            void navigator.locks.request(RINGTONE_LOCK, { ifAvailable: true }, (lock) => (lock ? ring() : undefined));
        } else {
            void ring();
        }
        return () => over.abort();
        // eslint-disable-next-line react-hooks/exhaustive-deps -- the api is made anew with every render, for one base.
    }, [rings, base]);
}
