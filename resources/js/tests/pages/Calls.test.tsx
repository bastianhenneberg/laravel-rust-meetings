import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vite-plus/test';

import { type MeetingPlacedCall, type PageProps } from '@/wayfinder/pages';

import Calls from '../../pages/vendor/meetings/Calls';
import {
    ada,
    base,
    grace,
    hear,
    inLocale,
    meeting,
    people,
    peopleUrl,
    reloads,
    serve,
    text,
    toasts,
    visits,
} from '../meetings';

function call(id: number, change: Partial<MeetingPlacedCall> = {}): MeetingPlacedCall {
    return {
        meeting_id: id,
        direction: 'incoming',
        other: grace,
        outcome: 'accepted',
        called_at: '2026-12-16T08:00:00Z',
        is_unseen: false,
        ...change,
    };
}

function props(calls: MeetingPlacedCall[], more = false): PageProps<'vendor/meetings/Calls'> {
    return {
        me: ada,
        calls,
        people,
        more,
        settings: { ring_sound: true },
        people_url: peopleUrl,
        base,
    } as PageProps<'vendor/meetings/Calls'>;
}

describe.each(['de', 'en'])('the calls in %s', (locale) => {
    it('names the other one, says how each call went and when, and links to the older ones', () => {
        inLocale(locale);
        serve();
        render(
            <Calls
                {...props(
                    [
                        call(9, { outcome: 'missed' }),
                        call(8, { direction: 'outgoing', outcome: 'declined' }),
                        call(7, { direction: 'outgoing', other: null, outcome: null }),
                    ],
                    true,
                )}
            />,
        );

        const rows = screen.getAllByRole('listitem');
        const when = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' });
        expect(rows[0].textContent).toContain('Grace Hopper');
        expect(rows[0].textContent).toContain(text(locale, 'meetings.calls.incoming.missed'));
        expect(rows[0].textContent).toContain(when.format(new Date('2026-12-16T08:00:00Z')));
        expect(rows[1].textContent).toContain(text(locale, 'meetings.calls.outgoing.declined'));
        expect(rows[2].textContent).toContain(text(locale, 'meetings.someone'));
        expect(within(rows[2]).queryByRole('button')).toBeNull();
        expect(
            screen.getByRole('link', { name: text(locale, 'meetings.shelves.calls') }).getAttribute('aria-current'),
        ).toBe('page');
        expect(screen.getByRole('link', { name: text(locale, 'meetings.calls.older') }).getAttribute('href')).toBe(
            `${base}/calls?before=7`,
        );
    });

    it('calls back, but not while the call still rings', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 201, body: meeting(12, { kind: 'call', title: null }) }));
        render(<Calls {...props([call(9, { outcome: 'ringing' }), call(8)])} />);

        const callBack = screen.getAllByRole('button', {
            name: text(locale, 'meetings.calls.call', { name: 'Grace Hopper' }),
        });
        expect(callBack).toHaveLength(1);
        await userEvent.click(callBack[0]);

        expect(asked).toEqual([{ method: 'post', url: `${base}/calls`, data: { member: 'p:2' } }]);
        expect(visits()).toHaveBeenCalledWith(`${base}/12/room`);
    });

    it('tells the server once that the missed calls were seen, and still shows which are new', async () => {
        inLocale(locale);
        const asked = serve();
        const { rerender } = render(<Calls {...props([call(9, { outcome: 'missed', is_unseen: true }), call(8)])} />);
        rerender(<Calls {...props([call(9, { outcome: 'missed', is_unseen: true }), call(8)])} />);
        await hear('MissedCallsSeen', { member: ada });

        expect(asked).toEqual([{ method: 'post', url: `${base}/calls/seen`, data: undefined }]);
        expect(reloads()).not.toHaveBeenCalled();
        const [first, second] = screen.getAllByRole('listitem');
        expect(within(first).getByText(text(locale, 'meetings.calls.new'))).toBeTruthy();
        expect(within(second).queryByText(text(locale, 'meetings.calls.new'))).toBeNull();
        expect(toasts()).not.toHaveBeenCalled();
    });

    it('sees a call missed while the page is open, too', async () => {
        inLocale(locale);
        const asked = serve();
        const { rerender } = render(<Calls {...props([call(9, { outcome: 'ringing' })])} />);
        expect(asked).toEqual([]);

        await hear('CallAnswered', { meeting_id: 9, callee: ada, state: 'missed' });
        expect(reloads()).toHaveBeenCalledWith({ only: ['calls', 'people', 'more'] });
        rerender(<Calls {...props([call(9, { outcome: 'missed', is_unseen: true })])} />);

        expect(asked).toEqual([{ method: 'post', url: `${base}/calls/seen`, data: undefined }]);
    });

    it('says when there are none', () => {
        inLocale(locale);
        const asked = serve();
        render(<Calls {...props([])} />);

        expect(screen.getByText(text(locale, 'meetings.calls.none'))).toBeTruthy();
        expect(asked).toEqual([]);
    });
});
