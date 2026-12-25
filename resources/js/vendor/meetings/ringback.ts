import { useEffect } from 'react';

// The ring a caller hears while the other side rings, as telephones in Germany sound it (ITU-T E.180, Supplement 2):
// 425 Hz, a second on, four off. Quiet, as it plays beside the room's own sound.
const TONE_HZ = 425;
const ON_SECONDS = 1;
const CYCLE_SECONDS = 5;
const VOLUME = 0.05;

/**
 * Plays the ringback tone while `ringing`, and stops it once nobody rings any more or the page goes. Browsers play
 * sound only after the reader did something on the page; who called did, by the click that placed the call. Without
 * that, or without Web Audio, it stays silent.
 */
export function useRingback(ringing: boolean) {
    useEffect(() => {
        if (!ringing || typeof AudioContext === 'undefined' || !navigator.userActivation?.hasBeenActive) {
            return;
        }
        const context = new AudioContext();
        const volume = context.createGain();
        volume.gain.value = 0;
        volume.connect(context.destination);
        const tone = context.createOscillator();
        tone.frequency.value = TONE_HZ;
        tone.connect(volume);
        tone.start();

        const ring = () => {
            const now = context.currentTime;
            volume.gain.setValueAtTime(VOLUME, now);
            volume.gain.setValueAtTime(0, now + ON_SECONDS);
        };
        ring();
        const rings = window.setInterval(ring, CYCLE_SECONDS * 1000);

        return () => {
            window.clearInterval(rings);
            void context.close();
        };
    }, [ringing]);
}
