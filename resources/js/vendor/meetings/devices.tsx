import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';

import { useTranslation } from './i18n';
import { CameraIcon, MicrophoneIcon } from './icons';

/** Whether camera and microphone start on in the room: what the reader chose before it, for this tab. */
export type DeviceChoice = { camera: boolean; microphone: boolean };

const KEY = 'meetings.devices';

export function chosenDevices(): DeviceChoice {
    try {
        const kept = JSON.parse(sessionStorage.getItem(KEY) ?? '') as Partial<DeviceChoice>;
        return { camera: kept.camera !== false, microphone: kept.microphone !== false };
    } catch {
        return { camera: true, microphone: true };
    }
}

function choose(choice: DeviceChoice) {
    sessionStorage.setItem(KEY, JSON.stringify(choice));
}

type Access = 'asking' | 'granted' | 'denied' | 'missing' | 'off';

/**
 * The reader's camera and microphone before the room: a picture of themselves, how loud the microphone hears them, and
 * whether each starts on. It lets them go when it is left, so the room can take them.
 */
export function DeviceCheck() {
    const { t } = useTranslation();
    const [choice, setChoice] = useState(chosenDevices);
    const [access, setAccess] = useState<Access>('asking');
    const [level, setLevel] = useState(0);
    const [shown, setShown] = useState<MediaStream | null>(null);

    useEffect(() => {
        if (!navigator.mediaDevices?.getUserMedia) {
            setAccess('missing');
            return;
        }
        // A browser asked for neither refuses the request, which would read as being denied.
        if (!choice.camera && !choice.microphone) {
            setAccess('off');
            return;
        }
        let stream: MediaStream | undefined;
        let context: AudioContext | undefined;
        let frame = 0;
        let left = false;
        navigator.mediaDevices
            .getUserMedia({ video: choice.camera, audio: choice.microphone })
            .then((granted) => {
                stream = granted;
                if (left) {
                    granted.getTracks().forEach((track) => track.stop());
                    return;
                }
                setAccess('granted');
                setShown(granted);
                if (granted.getAudioTracks().length > 0 && typeof AudioContext !== 'undefined') {
                    context = new AudioContext();
                    const analyser = context.createAnalyser();
                    analyser.fftSize = 256;
                    context.createMediaStreamSource(granted).connect(analyser);
                    const samples = new Uint8Array(analyser.frequencyBinCount);
                    const listen = () => {
                        analyser.getByteFrequencyData(samples);
                        setLevel(Math.min(1, samples.reduce((sum, sample) => sum + sample, 0) / samples.length / 64));
                        frame = requestAnimationFrame(listen);
                    };
                    listen();
                }
            })
            .catch((error: unknown) => {
                const name = (error as { name?: string }).name;
                setAccess(name === 'NotFoundError' || name === 'OverconstrainedError' ? 'missing' : 'denied');
            });
        return () => {
            left = true;
            cancelAnimationFrame(frame);
            void context?.close();
            stream?.getTracks().forEach((track) => track.stop());
            setShown(null);
        };
    }, [choice.camera, choice.microphone]);

    const toggle = (device: keyof DeviceChoice) => {
        const next = { ...choice, [device]: !choice[device] };
        choose(next);
        setChoice(next);
    };

    return (
        <div className="grid gap-3">
            <div className="relative aspect-video w-full overflow-hidden rounded-lg bg-muted">
                {choice.camera && access === 'granted' && shown ? (
                    <video
                        ref={(element) => {
                            if (element && element.srcObject !== shown) {
                                element.srcObject = shown;
                            }
                        }}
                        aria-label={t('meetings.devices.preview')}
                        autoPlay
                        muted
                        playsInline
                        className="size-full -scale-x-100 object-cover"
                    />
                ) : (
                    <div className="grid size-full place-items-center p-4 text-center text-sm text-muted-foreground">
                        {access === 'denied'
                            ? t('meetings.devices.denied')
                            : access === 'missing'
                              ? t('meetings.devices.none')
                              : !choice.camera
                                ? t('meetings.devices.camera_on')
                                : t('meetings.loading')}
                    </div>
                )}
            </div>
            {choice.microphone && access === 'granted' && (
                <div
                    role="meter"
                    aria-label={t('meetings.devices.level')}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(level * 100)}
                    className="h-1.5 overflow-hidden rounded-full bg-muted"
                >
                    <div className="h-full bg-primary transition-[width]" style={{ width: `${level * 100}%` }} />
                </div>
            )}
            <div className="flex flex-wrap gap-2">
                <Button
                    type="button"
                    variant={choice.microphone ? 'secondary' : 'outline'}
                    aria-pressed={choice.microphone}
                    onClick={() => toggle('microphone')}
                >
                    <MicrophoneIcon off={!choice.microphone} />
                    {choice.microphone ? t('meetings.devices.microphone_off') : t('meetings.devices.microphone_on')}
                </Button>
                <Button
                    type="button"
                    variant={choice.camera ? 'secondary' : 'outline'}
                    aria-pressed={choice.camera}
                    onClick={() => toggle('camera')}
                >
                    <CameraIcon off={!choice.camera} />
                    {choice.camera ? t('meetings.devices.camera_off') : t('meetings.devices.camera_on')}
                </Button>
            </div>
        </div>
    );
}
