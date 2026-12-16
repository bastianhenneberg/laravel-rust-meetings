import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { DeviceCheck } from '../vendor/meetings/devices';
import { inLocale, text } from './meetings';

// The camera and microphone check before a meeting: the reader sees themselves, chooses what starts on, and the
// devices are let go when they leave.

function camera(): { stream: MediaStream; stop: ReturnType<typeof vi.fn> } {
    const stop = vi.fn();
    const stream = Object.assign(new MediaStream(), {
        getTracks: () => [{ stop } as unknown as MediaStreamTrack],
        getAudioTracks: () => [],
    });
    return { stream, stop };
}

function browser(getUserMedia: (constraints: MediaStreamConstraints) => Promise<MediaStream>) {
    const before = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');
    const asked = vi.fn(getUserMedia);
    Object.defineProperty(navigator, 'mediaDevices', { value: { getUserMedia: asked }, configurable: true });
    onTestFinished(() => {
        sessionStorage.clear();
        if (before) {
            Object.defineProperty(navigator, 'mediaDevices', before);
        } else {
            Reflect.deleteProperty(navigator, 'mediaDevices');
        }
    });
    return asked;
}

describe.each(['de', 'en'])('the device check in %s', (locale) => {
    it('shows the reader their camera, and lets the devices go when they leave', async () => {
        inLocale(locale);
        const { stream, stop } = camera();
        browser(async () => stream);
        const { unmount } = render(<DeviceCheck />);

        const preview = await screen.findByLabelText<HTMLVideoElement>(text(locale, 'meetings.devices.preview'));

        expect(preview.srcObject).toBe(stream);
        unmount();
        expect(stop).toHaveBeenCalled();
    });

    it('asks for the camera no more once the reader turns it off, and keeps that for the room', async () => {
        inLocale(locale);
        const asked = browser(async () => camera().stream);
        render(<DeviceCheck />);
        await screen.findByLabelText(text(locale, 'meetings.devices.preview'));

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.devices.camera_off') }));

        expect(asked).toHaveBeenLastCalledWith({ video: false, audio: true });
        expect(await screen.findByRole('button', { name: text(locale, 'meetings.devices.camera_on') })).toBeTruthy();
        expect(screen.queryByLabelText(text(locale, 'meetings.devices.preview'))).toBeNull();
        expect(JSON.parse(sessionStorage.getItem('meetings.devices') ?? '')).toEqual({
            camera: false,
            microphone: true,
        });
    });

    it('asks for nothing once camera and microphone are both off, rather than say the browser may not', async () => {
        inLocale(locale);
        const asked = browser(async ({ video, audio }) => {
            if (!video && !audio) {
                throw new TypeError('At least one of audio and video must be requested');
            }
            return camera().stream;
        });
        sessionStorage.setItem('meetings.devices', JSON.stringify({ camera: false, microphone: true }));
        render(<DeviceCheck />);
        await vi.waitFor(() => expect(asked).toHaveBeenCalledTimes(1));

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.devices.microphone_off') }));

        expect(asked).toHaveBeenCalledTimes(1);
        expect(screen.queryByText(text(locale, 'meetings.devices.denied'))).toBeNull();
        expect(screen.queryByRole('meter')).toBeNull();
    });

    it('says when the browser may not use camera or microphone', async () => {
        inLocale(locale);
        browser(async () => Promise.reject(Object.assign(new Error('denied'), { name: 'NotAllowedError' })));
        render(<DeviceCheck />);

        expect(await screen.findByText(text(locale, 'meetings.devices.denied'))).toBeTruthy();
    });
});
