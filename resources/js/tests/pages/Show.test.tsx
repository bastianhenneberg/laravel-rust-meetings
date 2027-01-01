import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { type MeetingCallState, type MeetingPresent, type PageProps } from '@/wayfinder/pages';

import Show from '../../pages/vendor/meetings/Show';
import {
    ada,
    base,
    grace,
    hear,
    inLocale,
    meeting,
    participant,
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

/** Ada's call to Grace once it is over, which stood for Grace as `state` says. */
function endedCall(state: MeetingCallState, role: 'host' | 'member' = 'host') {
    return present(5, role, {
        meeting: meeting(5, { kind: 'call', title: null, ended_at: '2026-12-16T09:01:00Z' }),
        participants: [
            { ...participant(ada, 'host'), call_state: 'accepted' },
            { ...participant(grace, 'member'), call_state: state },
        ],
    });
}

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

    it('lets a participant leave the meeting once they confirm, and leads to the meetings', async () => {
        inLocale(locale);
        const asked = serve();
        const visited = visits();
        render(<Show {...props({ me: grace, present: present(5, 'member') })} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.leave') }));
        const dialog = screen.getByRole('dialog', { name: text(locale, 'meetings.show.leave') });
        expect(dialog.textContent).toContain(text(locale, 'meetings.show.leave_confirm'));
        expect(asked).toEqual([]);
        await userEvent.click(within(dialog).getByRole('button', { name: text(locale, 'meetings.show.leave') }));

        expect(asked).toEqual([{ method: 'delete', url: `${base}/5/participants/p:2`, data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.left',
            replace: {},
        });
        expect(visited).toHaveBeenCalledWith(base);
    });

    it('offers to leave at the reader’s own name only', () => {
        inLocale(locale);
        serve();
        render(<Show {...props()} />);

        const own = screen.getByText(`Ada Lovelace (${text(locale, 'meetings.you')})`).closest('li')!;
        expect(within(own).getByRole('button', { name: text(locale, 'meetings.show.leave') })).toBeTruthy();
        expect(screen.getAllByRole('button', { name: text(locale, 'meetings.show.leave') })).toHaveLength(1);
    });

    const planned = present(5, 'host');
    it.each<[string, MeetingPresent]>([
        ['that ended', { ...planned, meeting: { ...planned.meeting, ended_at: '2026-12-16T10:00:00Z' } }],
        ['that is a huddle', { ...planned, meeting: { ...planned.meeting, kind: 'instant' } }],
        ['that is a call', { ...planned, meeting: { ...planned.meeting, kind: 'call' } }],
    ])('offers no way to leave a meeting %s', (_, shown) => {
        inLocale(locale);
        serve();
        render(<Show {...props({ present: shown })} />);

        expect(screen.getByText(`Ada Lovelace (${text(locale, 'meetings.you')})`)).toBeTruthy();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.show.leave') })).toBeNull();
    });

    const alone = { ...planned, participants: planned.participants.slice(0, 1), guests: [waiting] };

    it('asks a host who is alone whether to end the meeting or leave it open, and leaves it open', async () => {
        inLocale(locale);
        const asked = serve();
        const visited = visits();
        render(<Show {...props({ present: alone })} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.leave') }));
        const dialog = screen.getByRole('dialog', { name: text(locale, 'meetings.show.leave') });
        expect(dialog.textContent).toContain(text(locale, 'meetings.show.leave_alone'));
        expect(within(dialog).getByRole('button', { name: text(locale, 'meetings.show.end_meeting') })).toBeTruthy();
        await userEvent.click(within(dialog).getByRole('button', { name: text(locale, 'meetings.show.leave_open') }));

        expect(asked).toEqual([{ method: 'delete', url: `${base}/5/participants/p:1`, data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.left',
            replace: {},
        });
        expect(visited).toHaveBeenCalledWith(base);
    });

    it('lets a host who is alone end the meeting from the same question, and stays on it', async () => {
        inLocale(locale);
        const asked = serve();
        const visited = visits();
        render(<Show {...props({ present: alone })} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.leave') }));
        await userEvent.click(
            within(screen.getByRole('dialog')).getByRole('button', { name: text(locale, 'meetings.show.end_meeting') }),
        );

        expect(asked).toEqual([{ method: 'post', url: `${base}/5/end`, data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.ended',
            replace: {},
        });
        expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });
        expect(visited).not.toHaveBeenCalled();
    });

    it('tells no host that they are alone while a guest is in the room', async () => {
        inLocale(locale);
        serve();
        const inside = {
            ...waiting,
            id: 8,
            state: 'admitted' as const,
            joined_at: '2026-12-16T09:01:00Z',
            is_present: true,
        };
        render(<Show {...props({ present: { ...alone, guests: [waiting, inside] } })} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.leave') }));
        const dialog = screen.getByRole('dialog', { name: text(locale, 'meetings.show.leave') });
        expect(dialog.textContent).toContain(text(locale, 'meetings.show.leave_confirm'));
        expect(within(dialog).queryByRole('button', { name: text(locale, 'meetings.show.end_meeting') })).toBeNull();
    });

    it('offers one who is alone without hosting only to leave', async () => {
        inLocale(locale);
        const asked = serve();
        render(
            <Show
                {...props({
                    me: grace,
                    present: present(5, 'member', { participants: [participant(grace, 'member')] }),
                })}
            />,
        );

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.leave') }));
        const dialog = screen.getByRole('dialog', { name: text(locale, 'meetings.show.leave') });
        expect(dialog.textContent).toContain(text(locale, 'meetings.show.leave_confirm'));
        expect(within(dialog).queryByRole('button', { name: text(locale, 'meetings.show.end_meeting') })).toBeNull();
        await userEvent.click(within(dialog).getByRole('button', { name: text(locale, 'meetings.show.leave') }));

        expect(asked).toEqual([{ method: 'delete', url: `${base}/5/participants/p:2`, data: undefined }]);
    });

    it.each<['declined' | 'missed', 'meetings.call.declined' | 'meetings.call.missed']>([
        ['declined', 'meetings.call.declined'],
        ['missed', 'meetings.call.missed'],
    ])('tells who called that the one called %s, and calls again', async (state, said) => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/calls') ? { status: 201, body: meeting(9, { kind: 'call' }) } : { status: 204 },
        );
        const visited = visits();
        render(<Show {...props({ present: endedCall(state) })} />);

        const section = screen.getByRole('region', { name: text(locale, said, { name: 'Grace Hopper' }) });
        expect(section.textContent).toContain(text(locale, 'meetings.call.unanswered_description'));
        await userEvent.click(within(section).getByRole('button', { name: text(locale, 'meetings.call.again') }));

        expect(asked).toEqual([{ method: 'post', url: `${base}/calls`, data: { member: 'p:2' } }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.calling',
            replace: {},
        });
        expect(visited).toHaveBeenCalledWith(`${base}/9/room`);
    });

    it('tells who hung up a call that rang that they did, and calls again', () => {
        inLocale(locale);
        serve();
        sessionStorage.setItem('meetings.hung_up', '5');
        render(<Show {...props({ present: endedCall('missed') })} />);

        const section = screen.getByRole('region', {
            name: text(locale, 'meetings.call.hung_up', { name: 'Grace Hopper' }),
        });
        expect(within(section).getByRole('button', { name: text(locale, 'meetings.call.again') })).toBeTruthy();
        expect(screen.queryByText(text(locale, 'meetings.call.missed', { name: 'Grace Hopper' }))).toBeNull();
    });

    it.each<['declined' | 'missed', string, 'meetings.call.declined' | 'meetings.call.missed']>([
        ['missed', '4', 'meetings.call.missed'],
        ['declined', '5', 'meetings.call.declined'],
    ])('says the call was %s to who hung up call %s', (state, hungUp, said) => {
        inLocale(locale);
        serve();
        sessionStorage.setItem('meetings.hung_up', hungUp);
        render(<Show {...props({ present: endedCall(state) })} />);

        expect(screen.getByRole('region', { name: text(locale, said, { name: 'Grace Hopper' }) })).toBeTruthy();
        expect(screen.queryByText(text(locale, 'meetings.call.hung_up', { name: 'Grace Hopper' }))).toBeNull();
    });

    it('offers no call again to who was called, nor after a call that was answered', () => {
        inLocale(locale);
        serve();
        render(<Show {...props({ me: grace, present: endedCall('missed', 'member') })} />);
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.call.again') })).toBeNull();

        render(<Show {...props({ present: endedCall('accepted') })} />);
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.call.again') })).toBeNull();
    });

    it('tells the last host they may not leave, and stays on the meeting', async () => {
        inLocale(locale);
        // The server answers in the request's language.
        const reason = {
            de: 'Ein Meeting behält mindestens eine Person in der Leitung.',
            en: 'A meeting keeps at least one host.',
        };
        serve(() => ({ status: 403, body: { message: reason[locale as 'de' | 'en'] } }));
        const visited = visits();
        render(<Show {...props()} />);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.leave') }));
        await userEvent.click(
            within(screen.getByRole('dialog')).getByRole('button', { name: text(locale, 'meetings.show.leave') }),
        );

        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.last_host') },
        });
        expect(visited).not.toHaveBeenCalled();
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

    it('shows a participant no host buttons, and asks no consent to recordings while there are none', () => {
        inLocale(locale);
        render(<Show {...props({ me: grace, present: present(5, 'member'), abilities: [] })} />);

        expect(screen.queryByRole('button', { name: text(locale, 'meetings.show.end') })).toBeNull();
        expect(screen.queryByText(text(locale, 'meetings.show.guests'))).toBeNull();
        expect(screen.queryByRole('checkbox')).toBeNull();
    });

    it('breaks a long name of the meeting within its title, which a phone would show cut off otherwise', () => {
        inLocale(locale);
        const name = 'Quarterly-planning-of-the-infrastructure-team-with-every-department-head';
        render(<Show {...props({ present: present(5, 'host', { meeting: meeting(5, { title: name }) }) })} />);

        expect(screen.getByRole('heading', { level: 1, name }).classList).toContain('wrap-anywhere');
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
