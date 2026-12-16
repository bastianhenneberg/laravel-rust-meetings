import { Room, RoomEvent } from 'livekit-client';
import { useEffect, useId, useReducer, useState } from 'react';

import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';

import { type MessageKey, useTranslation } from './i18n';

type Kind = 'audioinput' | 'videoinput' | 'audiooutput';

const KINDS: [Kind, MessageKey][] = [
    ['audioinput', 'meetings.devices.microphone'],
    ['videoinput', 'meetings.devices.camera'],
    ['audiooutput', 'meetings.devices.speaker'],
];

/** The kinds this browser lets a page choose: where the sound comes out only where it can, which Safari can't. */
function choosable(): [Kind, MessageKey][] {
    const output = typeof HTMLMediaElement !== 'undefined' && 'setSinkId' in HTMLMediaElement.prototype;
    return KINDS.filter(([kind]) => kind !== 'audiooutput' || output);
}

/** The microphone, camera and speaker the reader uses in the room, switched while they stay in it. */
export function RoomDevices({ room }: { room: Room }) {
    const { t } = useTranslation();
    const id = useId();
    const [devices, setDevices] = useState<Partial<Record<Kind, MediaDeviceInfo[]>>>({});
    const [, refresh] = useReducer((count: number) => count + 1, 0);
    const [failed, setFailed] = useState(false);
    const kinds = choosable();

    useEffect(() => {
        let gone = false;
        const load = async () => {
            const found = await Promise.all(
                choosable().map(async ([kind]) => [kind, await Room.getLocalDevices(kind, false)] as const),
            );
            if (!gone) {
                setDevices(Object.fromEntries(found));
            }
        };
        const reload = () => void load().catch(() => undefined);
        reload();
        room.on(RoomEvent.MediaDevicesChanged, reload);
        return () => {
            gone = true;
            room.off(RoomEvent.MediaDevicesChanged, reload);
        };
    }, [room]);

    const choose = async (kind: Kind, device: string) => {
        setFailed(!(await room.switchActiveDevice(kind, device).catch(() => false)));
        refresh();
    };

    return (
        <div className="grid gap-4">
            {kinds.map(([kind, label]) => (
                <div key={kind} className="grid gap-1.5">
                    <label htmlFor={`${id}-${kind}`} className="text-sm font-medium">
                        {t(label)}
                    </label>
                    <Select
                        value={room.getActiveDevice(kind) ?? ''}
                        onValueChange={(device) => void choose(kind, device)}
                        disabled={!devices[kind]?.length}
                    >
                        <SelectTrigger id={`${id}-${kind}`} className="w-full">
                            <SelectValue placeholder={t('meetings.devices.none_of_kind')} />
                        </SelectTrigger>
                        <SelectContent>
                            {(devices[kind] ?? []).map((device, index) => (
                                <SelectItem key={device.deviceId} value={device.deviceId}>
                                    {device.label || t('meetings.devices.unnamed', { number: String(index + 1) })}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                </div>
            ))}
            {failed && (
                <p role="alert" className="text-sm text-destructive">
                    {t('meetings.devices.switch_failed')}
                </p>
            )}
        </div>
    );
}
