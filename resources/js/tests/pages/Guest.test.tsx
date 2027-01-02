import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import Guest from '../../pages/vendor/meetings/Guest';
import { DisconnectReason, FakeRoom } from '../livekit';
import { inLocale, meeting, serve, sharingScreens, text } from '../meetings';

vi.mock('livekit-client', async () => (await import('../livekit')).livekit);

const link = 'https://app.test/meetings/guests/5?expires=1&signature=x';
const own = { state_url: '/state?s', token_url: '/token?s', consents_url: '/consents?s' };
const charles = {
    id: 7,
    name: 'Charles',
    consent_at: '2026-12-16T09:00:00Z',
    arrived_at: '2026-12-16T09:00:00Z',
    joined_at: null,
    is_present: false,
};

describe.each(['de', 'en'])('a guest’s lobby in %s', (locale) => {
    it('asks to join with a name and a consent, waits, and joins the room once a host let them in, without sharing a screen', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        onTestFinished(sharingScreens());
        inLocale(locale);
        let state = 'waiting';
        const asked = serve((request) => {
            if (request.url === link) {
                return { status: 201, body: { guest: { ...charles, state: 'waiting' }, ...own } };
            }
            if (request.url === own.state_url) {
                return { status: 200, body: { state } };
            }
            return {
                status: 200,
                body: { meeting_id: 5, attendee: 'g:7', url: 'wss://media.test', token: 't', expires_at: '' },
            };
        });
        render(
            <Guest
                meeting={{ ...meeting(5), can_transcribe: false }}
                arrive_url={link}
                closed={null}
                privacy_notice_url={null}
            />,
        );

        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice')));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));

        expect(asked[0]).toEqual({
            method: 'post',
            url: link,
            data: { name: 'Charles', consent: true, recording: false, transcript: false },
        });
        expect(screen.getByRole('status').textContent).toBe(text(locale, 'meetings.lobby.waiting'));

        state = 'admitted';
        await act(async () => vi.advanceTimersByTime(3000));
        await vi.waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalledWith('wss://media.test', 't'));

        expect(asked.map((each) => each.url)).toEqual([link, own.state_url, own.token_url]);
        expect(screen.getByRole('region', { name: text(locale, 'meetings.room.label') })).toBeTruthy();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.screen_on') })).toBeNull();
    });

    it.each([
        ['turned_away', DisconnectReason.PARTICIPANT_REMOVED, 'meetings.lobby.taken_out'],
        ['ended', DisconnectReason.ROOM_DELETED, 'meetings.lobby.ended'],
        ['admitted', DisconnectReason.DUPLICATE_IDENTITY, 'meetings.lobby.left'],
    ] as const)('says why the room closed for a guest whose state is now %s', async (state, reason, says) => {
        inLocale(locale);
        const asked = serve((request) => {
            if (request.url === link) {
                return { status: 201, body: { guest: { ...charles, state: 'admitted' }, ...own } };
            }
            if (request.url === own.state_url) {
                return { status: 200, body: { state } };
            }
            return {
                status: 200,
                body: { meeting_id: 5, attendee: 'g:7', url: 'wss://media.test', token: 't', expires_at: '' },
            };
        });
        render(
            <Guest
                meeting={{ ...meeting(5), can_transcribe: false }}
                arrive_url={link}
                closed={null}
                privacy_notice_url={null}
            />,
        );
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice')));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));
        await vi.waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalled());

        await act(async () => FakeRoom.last?.emit('disconnected', reason));

        await vi.waitFor(() => expect(screen.getByRole('status').textContent).toBe(text(locale, says)));
        expect(asked.at(-1)?.url).toBe(own.state_url);
    });

    it('keeps a guest whose connection broke off in the room, with a way to reconnect', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url === link
                ? { status: 201, body: { guest: { ...charles, state: 'admitted' }, ...own } }
                : {
                      status: 200,
                      body: { meeting_id: 5, attendee: 'g:7', url: 'wss://media.test', token: 't', expires_at: '' },
                  },
        );
        render(
            <Guest
                meeting={{ ...meeting(5), can_transcribe: false }}
                arrive_url={link}
                closed={null}
                privacy_notice_url={null}
            />,
        );
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice')));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));
        await vi.waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalled());

        await act(async () => FakeRoom.last?.emit('disconnected', DisconnectReason.SIGNAL_CLOSE));

        expect(screen.getByText(text(locale, 'meetings.room.lost'))).toBeTruthy();
        expect(asked.some((request) => request.url === own.state_url)).toBe(false);
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.reconnect') }));
        await vi.waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalledTimes(2));
    });

    it('shows the field a refused arrival names, and that a turned-away guest wasn’t let in', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        inLocale(locale);
        let refuse = true;
        serve((request) => {
            if (request.url === link) {
                return refuse
                    ? {
                          status: 422,
                          body: {
                              message: 'x',
                              errors: {
                                  consent: ['Agree that your name, sound and picture are shared with the meeting.'],
                              },
                          },
                      }
                    : { status: 201, body: { guest: { ...charles, state: 'waiting' }, ...own } };
            }
            return { status: 200, body: { state: 'turned_away' } };
        });
        render(
            <Guest
                meeting={{ ...meeting(5), can_transcribe: false }}
                arrive_url={link}
                closed={null}
                privacy_notice_url={null}
            />,
        );

        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));
        expect(screen.getByRole('alert').textContent).toBe(text(locale, 'meetings.errors.guest_consent_required'));

        refuse = false;
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));
        await act(async () => vi.advanceTimersByTime(3000));

        expect(screen.getByRole('status').textContent).toBe(text(locale, 'meetings.lobby.turned_away'));
    });

    it.each(['asks', 'waits', 'left'])(
        'says that the meeting ended to a guest who %s once it is gone',
        async (when) => {
            vi.useFakeTimers({ shouldAdvanceTime: true });
            inLocale(locale);
            const gone = { status: 404, body: { message: 'Not Found' } };
            serve((request) => {
                if (request.url === link && when !== 'asks') {
                    const state = when === 'waits' ? 'waiting' : 'admitted';
                    return { status: 201, body: { guest: { ...charles, state }, ...own } };
                }
                return request.url === own.token_url
                    ? { status: 200, body: { meeting_id: 5, attendee: 'g:7', url: 'wss://media.test', token: 't' } }
                    : gone;
            });
            render(
                <Guest
                    meeting={{ ...meeting(5), can_transcribe: false }}
                    arrive_url={link}
                    closed={null}
                    privacy_notice_url={null}
                />,
            );

            await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
            await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice')));
            await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));
            if (when === 'left') {
                await waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalled());
                await act(async () => FakeRoom.last.emit('disconnected', DisconnectReason.ROOM_DELETED));
            }
            await act(async () => vi.advanceTimersByTime(3000));

            expect(await screen.findByText(text(locale, 'meetings.lobby.ended'))).toBeTruthy();
            expect(screen.queryByRole('button', { name: text(locale, 'meetings.lobby.ask') })).toBeNull();
        },
    );

    it('says when the link has run out', async () => {
        inLocale(locale);
        serve(() => ({ status: 410, body: { message: 'This link has expired. Ask the host for a new one.' } }));
        render(
            <Guest
                meeting={{ ...meeting(5), can_transcribe: false }}
                arrive_url={link}
                closed={null}
                privacy_notice_url={null}
            />,
        );

        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));

        expect(screen.getByRole('status').textContent).toBe(text(locale, 'meetings.lobby.expired'));
    });

    it('says the meeting ended, or the link ran out, to who comes by it later, and asks for no name', () => {
        inLocale(locale);
        const { unmount } = render(
            <Guest
                meeting={{ ...meeting(5, { title: 'Office hour' }), can_transcribe: false }}
                arrive_url={link}
                closed="ended"
                privacy_notice_url={null}
            />,
        );

        expect(screen.getByRole('status').textContent).toBe(text(locale, 'meetings.lobby.ended'));
        expect(screen.getByRole('heading', { name: 'Office hour' })).toBeTruthy();
        expect(screen.queryByLabelText(text(locale, 'meetings.lobby.name'))).toBeNull();
        expect(screen.queryByText(text(locale, 'meetings.lobby.description'))).toBeNull();
        unmount();

        render(<Guest meeting={null} arrive_url={link} closed="expired" privacy_notice_url={null} />);

        expect(screen.getByRole('status').textContent).toBe(text(locale, 'meetings.lobby.expired'));
        expect(screen.getByRole('heading', { name: text(locale, 'meetings.lobby.untitled') })).toBeTruthy();
        expect(screen.queryByLabelText(text(locale, 'meetings.lobby.name'))).toBeNull();
    });

    it('breaks a long name of the meeting within the lobby’s title, which a phone would show cut off otherwise', () => {
        inLocale(locale);
        const name = 'Quarterly-planning-of-the-infrastructure-team-with-every-department-head';
        render(
            <Guest
                meeting={{ ...meeting(5, { title: name }), can_transcribe: false }}
                arrive_url={link}
                closed={null}
                privacy_notice_url={null}
            />,
        );

        const title = text(locale, 'meetings.lobby.title', { title: name });
        expect(screen.getByRole('heading', { level: 1, name: title }).classList).toContain('wrap-anywhere');
    });
});
