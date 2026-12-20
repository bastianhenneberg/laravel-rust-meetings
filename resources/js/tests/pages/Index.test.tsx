import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type PageProps } from '@/wayfinder/pages';

import Index from '../../pages/vendor/meetings/Index';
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

function props(change: Partial<PageProps<'vendor/meetings/Index'>> = {}): PageProps<'vendor/meetings/Index'> {
    return {
        me: ada,
        shelf: 'open',
        meetings: [
            meeting(3, {
                kind: 'instant',
                title: null,
                conversation_id: 7,
                created_by: grace,
                started_at: '2026-12-16T08:00:00Z',
            }),
            meeting(2),
        ],
        people,
        abilities: ['schedule'],
        people_url: peopleUrl,
        base,
        ...change,
    } as PageProps<'vendor/meetings/Index'>;
}

describe.each(['de', 'en'])('the list in %s', (locale) => {
    it('names each meeting, says which runs, and joins a huddle through its conversation', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: { meeting: meeting(3), is_new: false } }));
        render(<Index {...props()} />);

        const rows = screen.getAllByRole('listitem');
        expect(rows[0].textContent).toContain(text(locale, 'meetings.untitled_huddle', { name: 'Grace Hopper' }));
        const started = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' });
        expect(rows[0].textContent).toContain(started.format(new Date('2026-12-16T08:00:00Z')));
        expect(within(rows[0]).getByText(text(locale, 'meetings.running'))).toBeTruthy();
        expect(rows[1].textContent).toContain('Sprint review');
        expect(
            screen.getByRole('link', { name: text(locale, 'meetings.shelves.open') }).getAttribute('aria-current'),
        ).toBe('page');

        await userEvent.click(within(rows[0]).getByRole('button', { name: text(locale, 'meetings.join') }));

        expect(asked).toEqual([{ method: 'post', url: `${base}/huddles`, data: { conversation: 7 } }]);
        expect(visits()).toHaveBeenCalledWith(`${base}/3/room`);
    });

    it('says when a shelf is empty, and offers scheduling only to who may', () => {
        inLocale(locale);
        render(<Index {...props({ meetings: [], shelf: 'past', abilities: [] })} />);

        expect(screen.getByText(text(locale, 'meetings.empty.past'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.schedule.open') })).toBeNull();
    });

    it('schedules a meeting, tells so and opens it; a title the server refuses is shown at its field', async () => {
        inLocale(locale);
        let refuse = true;
        const asked = serve(() =>
            refuse
                ? { status: 422, body: { message: 'x', errors: { title: ['Choose an end after the start.'] } } }
                : { status: 201, body: meeting(9) },
        );
        render(<Index {...props()} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.schedule.open') }));
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.schedule.name')), 'Retro');
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.schedule.submit') }));

        expect(screen.getByRole('alert').textContent).toContain(text(locale, 'meetings.errors.ends_before_start'));
        expect(visits()).not.toHaveBeenCalled();

        refuse = false;
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.schedule.submit') }));

        expect(asked.at(-1)).toEqual({
            method: 'post',
            url: base,
            data: { title: 'Retro', members: [], allows_guests: false, allows_recording: false },
        });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.scheduled',
            replace: {},
        });
        expect(visits()).toHaveBeenCalledWith(`${base}/9`);
    });

    it('shows a time beyond the limits at the field the server names, in the reader’s language', async () => {
        inLocale(locale);
        serve(() => ({
            status: 422,
            body: {
                message: 'x',
                errors: {
                    starts_at: ['Choose a start at most 12 months from now.'],
                    ends_at: ['Choose an end at most 24 hours after the start.'],
                },
            },
        }));
        render(<Index {...props()} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.schedule.open') }));
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.schedule.name')), 'Retro');
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.schedule.starts_at')), '2207-01-01T10:00');
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.schedule.submit') }));

        const starts = screen.getByLabelText(text(locale, 'meetings.schedule.starts_at'));
        const ends = screen.getByLabelText(text(locale, 'meetings.schedule.ends_at'));
        expect(starts.getAttribute('aria-invalid')).toBe('true');
        expect(document.getElementById(starts.getAttribute('aria-describedby') ?? '')?.textContent).toBe(
            text(locale, 'meetings.errors.starts_too_late'),
        );
        expect(document.getElementById(ends.getAttribute('aria-describedby') ?? '')?.textContent).toBe(
            text(locale, 'meetings.errors.lasts_too_long'),
        );
        expect(visits()).not.toHaveBeenCalled();
    });

    it('offers no time beyond the limits, a day as twenty-four hours, and leaves the refusal to the server', async () => {
        inLocale(locale);
        const zone = process.env.TZ;
        process.env.TZ = 'Europe/Berlin';
        vi.useFakeTimers({ shouldAdvanceTime: true, now: new Date('2027-01-15T12:00:00Z') });
        try {
            render(<Index {...props()} />);
            await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.schedule.open') }));
            const starts = screen.getByLabelText(text(locale, 'meetings.schedule.starts_at'));
            const ends = screen.getByLabelText(text(locale, 'meetings.schedule.ends_at'));

            expect(starts.getAttribute('max')).toBe('2028-01-15T13:00');
            expect(starts.closest('form')?.noValidate).toBe(true);
            await userEvent.type(starts, '2027-10-30T10:00');
            expect(ends.getAttribute('min')).toBe('2027-10-30T10:00');
            expect(ends.getAttribute('max')).toBe('2027-10-31T09:00');
        } finally {
            vi.useRealTimers();
            process.env.TZ = zone;
        }
    });

    it('calls the one the reader picks, says it rings and waits in the call’s room; a refusal is told', async () => {
        inLocale(locale);
        let refuse = true;
        const asked = serve((request) => {
            if (request.url.startsWith(peopleUrl)) {
                return { status: 200, body: [people[1]] };
            }
            return refuse
                ? { status: 422, body: { message: 'x', errors: { member: ['Choose someone else to call.'] } } }
                : { status: 201, body: meeting(5, { kind: 'call', title: null }) };
        });
        render(<Index {...props({ abilities: [] })} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.call.open') }));
        const dialog = screen.getByRole('dialog', { name: text(locale, 'meetings.call.title') });
        await userEvent.type(within(dialog).getByLabelText(text(locale, 'meetings.call.whom')), 'Gr');
        await userEvent.click(await within(dialog).findByRole('button', { name: 'Grace Hopper' }));

        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/calls`, data: { member: 'p:2' } });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.call_to_oneself') },
        });
        expect(visits()).not.toHaveBeenCalled();

        refuse = false;
        await userEvent.type(within(dialog).getByLabelText(text(locale, 'meetings.call.whom')), 'Gr');
        await userEvent.click(await within(dialog).findByRole('button', { name: 'Grace Hopper' }));

        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.calling',
            replace: {},
        });
        expect(visits()).toHaveBeenCalledWith(`${base}/5/room`);
    });

    it('reads the list again when one of the reader’s meetings changes', async () => {
        inLocale(locale);
        render(<Index {...props()} />);

        await hear('MeetingEnded', { meeting_id: 3, by: grace });

        expect(reloads()).toHaveBeenCalledWith({ only: ['meetings', 'people'] });
    });
});
