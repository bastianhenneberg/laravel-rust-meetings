import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { type PageProps } from '@/wayfinder/pages';

import Show from '../../pages/vendor/meetings/Show';
import {
    ada,
    base,
    grace,
    hear,
    inLocale,
    people,
    peopleUrl,
    present,
    reloads,
    serve,
    text,
    toasts,
    visits,
} from '../meetings';

const waiting = {
    id: 7,
    name: 'Charles',
    state: 'waiting' as const,
    consent_at: '2026-12-16T09:00:00Z',
    arrived_at: '2026-12-16T09:00:00Z',
    joined_at: null,
    is_present: false,
};

function props(change: Partial<PageProps<'vendor/meetings/Show'>> = {}): PageProps<'vendor/meetings/Show'> {
    return {
        me: ada,
        present: present(5, 'host', { guests: [waiting] }),
        people,
        abilities: ['invite_guests'],
        people_url: peopleUrl,
        base,
        ...change,
    } as PageProps<'vendor/meetings/Show'>;
}

describe.each(['de', 'en'])('a meeting before its room in %s', (locale) => {
    it('lets a host take a participant out, let a guest in and copy a guest link', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/guest-link')
                ? { status: 200, body: { url: 'https://app.test/meetings/guests/5?signature=x', expires_at: '' } }
                : { status: 204 },
        );
        const clipboard = vi.fn(async () => undefined);
        Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: clipboard } });
        render(<Show {...props()} />);

        await userEvent.click(
            screen.getByRole('button', { name: text(locale, 'meetings.show.remove', { name: 'Grace Hopper' }) }),
        );
        await userEvent.click(
            screen.getByRole('button', { name: text(locale, 'meetings.guests.admit', { name: 'Charles' }) }),
        );
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.guest_link') }));

        expect(asked).toEqual([
            { method: 'delete', url: `${base}/5/participants/p:2`, data: undefined },
            { method: 'put', url: `${base}/5/guests/7/admission`, data: undefined },
            { method: 'post', url: `${base}/5/guest-link`, data: { valid_for_hours: 24 } },
        ]);
        expect(clipboard).toHaveBeenCalledWith('https://app.test/meetings/guests/5?signature=x');
        for (const message of ['meetings.toasts.removed', 'meetings.toasts.admitted', 'meetings.toasts.link_copied']) {
            expect(toasts()).toHaveBeenCalledWith('toast', { type: 'success', message, replace: {} });
        }
        expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });
    });

    it('copies a guest link within the click, as Safari wants, and shows it when the clipboard refuses', async () => {
        inLocale(locale);
        const url = 'https://app.test/meetings/guests/5?signature=x';
        serve(() => ({ status: 200, body: { url, expires_at: '' } }));
        const items: Record<string, Promise<Blob>>[] = [];
        let refuse = false;
        vi.stubGlobal(
            'ClipboardItem',
            class {
                constructor(readonly parts: Record<string, Promise<Blob>>) {
                    items.push(parts);
                }
            },
        );
        onTestFinished(() => void vi.unstubAllGlobals());
        const write = vi.fn(async () => {
            if (refuse) {
                throw Object.assign(new Error('not allowed'), { name: 'NotAllowedError' });
            }
        });
        Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { write } });
        render(<Show {...props()} />);
        const copy = () =>
            userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.guest_link') }));

        await copy();
        expect(write).toHaveBeenCalledTimes(1);
        expect(await (await items[0]['text/plain']).text()).toBe(url);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.link_copied',
            replace: {},
        });

        refuse = true;
        await copy();
        expect(
            await screen.findByLabelText<HTMLInputElement>(text(locale, 'meetings.show.guest_link_made')),
        ).toHaveProperty('value', url);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.link_made',
            replace: {},
        });
        expect(toasts()).not.toHaveBeenCalledWith('toast', expect.objectContaining({ type: 'error' }));
    });

    it('asks before a host ends the meeting for everyone', async () => {
        inLocale(locale);
        const asked = serve();
        render(<Show {...props()} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.end') }));
        const dialog = screen.getByRole('dialog');
        expect(dialog.textContent).toContain(text(locale, 'meetings.show.end_confirm'));
        await userEvent.click(within(dialog).getByRole('button', { name: text(locale, 'meetings.show.end') }));

        expect(asked).toEqual([{ method: 'post', url: `${base}/5/end`, data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.ended',
            replace: {},
        });
    });

    it('shows a participant no host buttons, gives a consent, and says why a refused one failed', async () => {
        inLocale(locale);
        let refuse = false;
        const asked = serve(() =>
            refuse ? { status: 404, body: { message: 'This meeting has ended.' } } : { status: 204 },
        );
        render(<Show {...props({ me: grace, present: present(5, 'member'), abilities: [] })} />);

        expect(screen.queryByRole('button', { name: text(locale, 'meetings.show.end') })).toBeNull();
        expect(screen.queryByText(text(locale, 'meetings.show.guests'))).toBeNull();

        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.consents.recording')));
        expect(asked).toEqual([{ method: 'put', url: `${base}/5/consents/recording`, data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.consent_given',
            replace: {},
        });

        refuse = true;
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.consents.transcript')));
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.meeting_ended') },
        });
    });

    it('reads the meeting again when it changes, and leaves when the reader was taken out', async () => {
        inLocale(locale);
        render(<Show {...props({ me: grace, present: present(5, 'member') })} />);

        await hear('GuestWaiting', { meeting_id: 5, guest: waiting });
        expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });

        await hear('ParticipantRemoved', { meeting_id: 5, member: grace, by: ada });
        expect(visits()).toHaveBeenCalledWith(base);
    });
});
