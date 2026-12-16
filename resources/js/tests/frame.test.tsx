import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { HuddleButton } from '../vendor/meetings/huddle';
import { IncomingCall } from '../vendor/meetings/ringing';
import { RunningBadge, RunningMeetings } from '../vendor/meetings/running';
import { ada, base, grace, hear, inLocale, meeting, serve, text, toasts, visits } from './meetings';

// What the application puts into its frame on every page: the call that rings, the banner of running meetings and
// its count, and the huddle button in a conversation's head.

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

    it('rings on a page that opens while the call rings, for the time it has left', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        onTestFinished(() => void vi.useRealTimers());
        inLocale(locale);
        serve();
        const call = meeting(8, { kind: 'call', created_at: new Date(Date.now() - 40_000).toISOString() });
        const caller = { member: ada, name: 'Ada Lovelace', avatar_url: null };

        render(<IncomingCall me={grace} base={base} ringing={{ meeting: call, caller }} />);
        expect(screen.getByRole('alertdialog').textContent).toContain(
            text(locale, 'meetings.ringing.from', { name: 'Ada Lovelace' }),
        );
        act(() => {
            vi.advanceTimersByTime(5_000);
        });

        expect(screen.queryByRole('alertdialog')).toBeNull();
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

        render(<RunningBadge count={2} />);
        expect(screen.getByLabelText(text(locale, 'meetings.badge_other', { count: 2 })).textContent).toBe('2');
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
