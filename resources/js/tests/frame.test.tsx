import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { Toaster } from 'sonner';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { HuddleButton } from '../vendor/meetings/huddle';
import { IncomingCall } from '../vendor/meetings/ringing';
import { RunningMeetings } from '../vendor/meetings/running';
import { ada, base, grace, hear, inLocale, meeting, serve, text, toasts, visits } from './meetings';

// What the application puts into its frame on every page: the call that rings, the banner of running meetings and
// its count, and the huddle button in a conversation's head.

const caller = (name: string) => ({ member: ada, name, avatar_url: null });

/** What the server says when Ada calls the reader. */
const ringing = (id: number, name: string) => ({
    meeting: meeting(id, { kind: 'call', title: null }),
    by: ada,
    by_profile: caller(name),
});

/** The toast that says `title`, in the application's toaster. */
const shownToast = async (title: string) =>
    (await screen.findByText(title, { selector: '[data-title]' })).closest<HTMLElement>('[data-sonner-toast]')!;

describe.each(['de', 'en'])('the meetings in the application’s frame in %s', (locale) => {
    it('rings with the caller’s name, opens the room on accept, and goes away when the call is answered elsewhere', async () => {
        inLocale(locale);
        const asked = serve();
        render(<IncomingCall me={grace} base={base} />);
        const call = meeting(8, { kind: 'call', title: null });

        await hear('MeetingCreated', {
            meeting: call,
            by: ada,
            by_profile: { member: ada, name: 'Ada Lovelace', avatar_url: null },
        });
        expect(screen.getByRole('alertdialog').textContent).toContain(
            text(locale, 'meetings.ringing.from', { name: 'Ada Lovelace' }),
        );

        await hear('CallAnswered', { meeting_id: 8, callee: grace, state: 'accepted' });
        expect(screen.queryByRole('alertdialog')).toBeNull();

        await hear('MeetingCreated', { meeting: call, by: ada, by_profile: null });
        expect(screen.getByRole('alertdialog').textContent).toContain(
            text(locale, 'meetings.ringing.from', { name: text(locale, 'meetings.someone') }),
        );
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.ringing.accept') }));

        expect(asked).toEqual([{ method: 'put', url: `${base}/8/answer`, data: { answer: 'accept' } }]);
        expect(visits()).toHaveBeenCalledWith(`${base}/8/room`);
    });

    it('declines with a toast, and leaves a scheduled meeting to the banner', async () => {
        inLocale(locale);
        const asked = serve();
        render(<IncomingCall me={grace} base={base} />);

        await hear('MeetingCreated', { meeting: meeting(9), by: ada, by_profile: null });
        expect(screen.queryByRole('alertdialog')).toBeNull();

        await hear('MeetingCreated', { meeting: meeting(8, { kind: 'call' }), by: ada, by_profile: null });
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.ringing.decline') }));

        expect(asked).toEqual([{ method: 'put', url: `${base}/8/answer`, data: { answer: 'decline' } }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.declined',
            replace: {},
        });
    });

    it('stops ringing once the call rang out, should the event that ends it be lost', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        onTestFinished(() => void vi.useRealTimers());
        inLocale(locale);
        serve();
        render(<IncomingCall me={grace} base={base} />);

        await hear('MeetingCreated', { meeting: meeting(8, { kind: 'call' }), by: ada, by_profile: null });
        act(() => {
            vi.advanceTimersByTime(44_000);
        });
        expect(screen.getByRole('alertdialog')).toBeTruthy();
        act(() => {
            vi.advanceTimersByTime(1_000);
        });

        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('rings on a page that opens while the call rings, however the reader’s clock is set', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        onTestFinished(() => void vi.useRealTimers());
        inLocale(locale);
        serve();
        const call = meeting(8, { kind: 'call', created_at: new Date(Date.now() - 600_000).toISOString() });

        render(<IncomingCall me={grace} base={base} ringing={{ meeting: call, caller: caller('Ada Lovelace') }} />);
        expect(screen.getByRole('alertdialog').textContent).toContain(
            text(locale, 'meetings.ringing.from', { name: 'Ada Lovelace' }),
        );
        act(() => {
            vi.advanceTimersByTime(45_000);
        });

        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('keeps a toast with the same buttons when Escape closes the window, and answers nothing by it', async () => {
        inLocale(locale);
        const asked = serve();
        render(
            <>
                <Toaster />
                <IncomingCall me={grace} base={base} />
            </>,
        );
        await hear('MeetingCreated', ringing(8, 'Ada Lovelace'));
        expect(document.activeElement).toBe(screen.getByRole('alertdialog'));

        await userEvent.keyboard('{Escape}');

        expect(screen.queryByRole('alertdialog')).toBeNull();
        expect(asked).toEqual([]);
        const toast = await shownToast(text(locale, 'meetings.ringing.from', { name: 'Ada Lovelace' }));
        await userEvent.click(within(toast).getByRole('button', { name: text(locale, 'meetings.ringing.decline') }));

        expect(asked).toEqual([{ method: 'put', url: `${base}/8/answer`, data: { answer: 'decline' } }]);
        await waitFor(() => expect(document.querySelector('[data-sonner-toast]')).toBeNull());
    });

    it('shows the newest of two calls, and the other again once that one is over', async () => {
        inLocale(locale);
        serve();
        render(<IncomingCall me={grace} base={base} />);
        const from = (name: string) => text(locale, 'meetings.ringing.from', { name });

        await hear('MeetingCreated', ringing(8, 'Ada Lovelace'));
        await hear('MeetingCreated', ringing(9, 'Alan Turing'));
        expect(screen.getByRole('alertdialog').textContent).toContain(from('Alan Turing'));

        await hear('MeetingEnded', { meeting_id: 9, by: null });

        expect(screen.getByRole('alertdialog').textContent).toContain(from('Ada Lovelace'));
    });

    it('stops ringing for who is taken out of the call, not when someone else is', async () => {
        inLocale(locale);
        serve();
        render(<IncomingCall me={grace} base={base} />);
        await hear('MeetingCreated', ringing(8, 'Ada Lovelace'));

        await hear('ParticipantRemoved', { meeting_id: 8, member: { kind: 'agent', id: grace.id }, by: ada });
        expect(screen.getByRole('alertdialog')).toBeTruthy();

        await hear('ParticipantRemoved', { meeting_id: 8, member: grace, by: ada });
        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('says in the tab’s title that a call rings and vibrates again and again, until it is over', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        const vibrate = vi.fn();
        Object.defineProperty(navigator, 'vibrate', { value: vibrate, configurable: true });
        onTestFinished(() => {
            vi.useRealTimers();
            Reflect.deleteProperty(navigator, 'vibrate');
        });
        inLocale(locale);
        serve();
        document.title = 'Contacts';
        render(<IncomingCall me={grace} base={base} />);

        await hear('MeetingCreated', ringing(8, 'Ada Lovelace'));
        act(() => {
            vi.advanceTimersByTime(4_000);
        });
        expect(document.title).toContain(text(locale, 'meetings.ringing.title'));
        expect(vibrate.mock.calls).toEqual([[[400, 200, 400]], [[400, 200, 400]], [[400, 200, 400]]]);

        await hear('MeetingEnded', { meeting_id: 8, by: ada });

        expect(document.title).toBe('Contacts');
        expect(vibrate).toHaveBeenLastCalledWith(0);
    });

    it('names the one running meeting, counts several, and joins the newest', async () => {
        inLocale(locale);
        serve();
        const names = (shown: { title: string | null }) => shown.title ?? '';
        const { rerender } = render(<RunningMeetings running={[]} base={base} names={names} />);
        expect(screen.queryByRole('complementary')).toBeNull();

        rerender(<RunningMeetings running={[meeting(3)]} base={base} names={names} />);
        expect(screen.getByRole('complementary').textContent).toContain(
            text(locale, 'meetings.banner.one', { title: 'Sprint review' }),
        );

        rerender(<RunningMeetings running={[meeting(4), meeting(3)]} base={base} names={names} />);
        expect(screen.getByRole('complementary').textContent).toContain(
            text(locale, 'meetings.banner.other', { count: 2 }),
        );
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.join') }));
        expect(visits()).toHaveBeenCalledWith(`${base}/4/room`);
    });

    it('starts a huddle in a conversation and opens its room', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 201, body: { meeting: meeting(11, { kind: 'instant' }), is_new: true } }));
        render(<HuddleButton conversation={7} base={base} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.huddle.start') }));

        expect(asked).toEqual([{ method: 'post', url: `${base}/huddles`, data: { conversation: 7 } }]);
        expect(visits()).toHaveBeenCalledWith(`${base}/11/room`);
    });
});
