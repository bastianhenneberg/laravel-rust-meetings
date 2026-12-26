import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vite-plus/test';

import { IncomingCall } from '../vendor/meetings/ringing';
import { RingtoneSetting } from '../vendor/meetings/settings';
import { ada, base, grace, inLocale, meeting, serve, text, toasts } from './meetings';
import { FakeAudioContext, playsSound, sharesLocks } from './sound';

const caller = { member: ada, name: 'Ada Lovelace', avatar_url: null };

/** A page that opens while Ada's call rings for Grace, whose ringtone is on or off. */
function ringingPage() {
    const call = meeting(8, { kind: 'call', created_at: new Date().toISOString() });
    return render(<IncomingCall me={grace} base={base} ringing={{ meeting: call, caller }} />);
}

const settled = () => act(async () => undefined);

describe('the ringtone', () => {
    it('plays while a call rings, and stops with it', async () => {
        inLocale('en');
        playsSound(true);
        sharesLocks();
        const asked = serve(() => ({ status: 200, body: { ring_sound: true } }));
        ringingPage();
        await settled();

        expect(asked).toEqual([{ method: 'get', url: `${base}/settings`, data: undefined }]);
        expect(FakeAudioContext.made).toHaveLength(1);
        expect(FakeAudioContext.made[0].tone.start).toHaveBeenCalled();

        await userEvent.click(screen.getByRole('button', { name: text('en', 'meetings.ringing.decline') }));

        expect(FakeAudioContext.made[0].close).toHaveBeenCalledTimes(1);
    });

    it('stays silent for who turned it off, and where that can’t be asked', async () => {
        inLocale('en');
        playsSound(true);
        for (const answer of [{ status: 200, body: { ring_sound: false } }, { status: 500 }]) {
            serve(() => answer);
            ringingPage().unmount();
            const { unmount } = ringingPage();
            await settled();
            expect(screen.getByRole('alertdialog')).toBeTruthy();
            unmount();
        }

        expect(FakeAudioContext.made).toEqual([]);
    });

    it('stays silent, and asks nothing, where the reader did nothing on the page yet', async () => {
        inLocale('en');
        playsSound(false);
        const asked = serve(() => ({ status: 200, body: { ring_sound: true } }));
        ringingPage();
        await settled();

        expect(asked).toEqual([]);
        expect(FakeAudioContext.made).toEqual([]);
    });

    it('stays silent when the call was over before the setting arrived', async () => {
        inLocale('en');
        playsSound(true);
        serve(() => ({ status: 200, body: { ring_sound: true } }));
        ringingPage().unmount();
        await settled();

        expect(FakeAudioContext.made).toEqual([]);
    });

    it('rings in one tab only, and in the next one again after', async () => {
        inLocale('en');
        playsSound(true);
        sharesLocks();
        serve(() => ({ status: 200, body: { ring_sound: true } }));
        const first = ringingPage();
        const second = ringingPage();
        await settled();
        expect(FakeAudioContext.made).toHaveLength(1);

        first.unmount();
        second.unmount();
        await settled();
        ringingPage();
        await settled();

        expect(FakeAudioContext.made).toHaveLength(2);
    });
});

describe.each(['de', 'en'])('the switch of the ringtone in %s', (locale) => {
    it('saves at once and says so, and goes back when the server refuses', async () => {
        inLocale(locale);
        let refuse = false;
        const asked = serve(() => (refuse ? { status: 500 } : { status: 204 }));
        render(<RingtoneSetting base={base} settings={{ ring_sound: true }} />);
        const ringtone = screen.getByRole('switch', { name: text(locale, 'meetings.settings.ringtone') });
        expect(ringtone.getAttribute('aria-checked')).toBe('true');

        await userEvent.click(ringtone);

        expect(asked).toEqual([{ method: 'put', url: `${base}/settings`, data: { ring_sound: false } }]);
        expect(ringtone.getAttribute('aria-checked')).toBe('false');
        expect(toasts()).toHaveBeenLastCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.ringtone_off',
            replace: {},
        });

        refuse = true;
        await userEvent.click(ringtone);

        expect(ringtone.getAttribute('aria-checked')).toBe('false');
        expect(toasts()).toHaveBeenLastCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.unknown') },
        });
    });
});
