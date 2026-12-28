import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useEffect } from 'react';
import { describe, expect, it, onTestFinished, vi } from 'vite-plus/test';

import { type ChatEmbedded, type MeetingCallState, type PageProps } from '@/wayfinder/pages';

import Room from '../../pages/vendor/meetings/Room';
import { MeetingSlots } from '../../vendor/meetings/slots';
import { device, DisconnectReason, FakeRoom } from '../livekit';
import {
    ada,
    base,
    grace,
    hear,
    inLocale,
    meeting,
    participant,
    people,
    present,
    reloads,
    serve,
    sharingScreens,
    text,
    toasts,
    visits,
} from '../meetings';
import { FakeAudioContext, playsSound } from '../sound';

vi.mock('livekit-client', async () => (await import('../livekit')).livekit);

const joined = { meeting_id: 5, attendee: 'p:1', url: 'wss://media.test', token: 'secret', expires_at: '' };

function props(change: Partial<PageProps<'vendor/meetings/Room'>> = {}): PageProps<'vendor/meetings/Room'> {
    return {
        me: ada,
        present: present(5, 'host'),
        people,
        abilities: ['chat'],
        base,
        chat: null,
        ...change,
    } as PageProps<'vendor/meetings/Room'>;
}

/** Ada's call to Grace, which stands for Grace as `state` says. */
function call(state: MeetingCallState) {
    return present(5, 'host', {
        meeting: meeting(5, { kind: 'call', title: null }),
        participants: [
            { ...participant(ada, 'host'), call_state: 'accepted' },
            { ...participant(grace, 'member'), call_state: state },
        ],
    });
}

async function connected() {
    await waitFor(() => expect(FakeRoom.last.connect).toHaveBeenCalled());
    await act(async () => undefined);
}

describe.each(['de', 'en'])('the room in %s', (locale) => {
    it('joins with a fresh token, turns on what the reader chose, and names who comes in', async () => {
        inLocale(locale);
        sessionStorage.setItem('meetings.devices', JSON.stringify({ camera: false, microphone: true }));
        const asked = serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();

        expect(asked).toEqual([{ method: 'post', url: `${base}/5/token`, data: undefined }]);
        expect(FakeRoom.last.connect).toHaveBeenCalledWith('wss://media.test', 'secret');
        expect(FakeRoom.last.options.audioCaptureDefaults?.echoCancellation).toBe(true);
        expect(
            screen
                .getByRole('button', { name: text(locale, 'meetings.devices.microphone_off') })
                .getAttribute('aria-pressed'),
        ).toBe('true');
        expect(screen.getByRole('button', { name: text(locale, 'meetings.devices.camera_on') })).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.room.alone'))).toBeTruthy();

        act(() => {
            FakeRoom.last.arrive('p:2');
            FakeRoom.last.arrive('g:7', 'Charles');
        });

        expect(screen.getByRole('figure', { name: 'Grace Hopper' })).toBeTruthy();
        expect(screen.getByRole('figure', { name: 'Charles' }).textContent).toContain(text(locale, 'meetings.guest'));
        expect(screen.queryByText(text(locale, 'meetings.room.alone'))).toBeNull();
    });

    it('leaves the microphone off where the browser has none, rather than ask livekit for one', async () => {
        inLocale(locale);
        sessionStorage.setItem('meetings.devices', JSON.stringify({ camera: false, microphone: true }));
        FakeRoom.getLocalDevices.mockImplementation(async (kind) =>
            kind === 'audioinput' ? [] : [device(kind, 'default', '')],
        );
        onTestFinished(() => {
            FakeRoom.getLocalDevices.mockReset();
        });
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();
        const asked = vi.spyOn(FakeRoom.last.localParticipant, 'setMicrophoneEnabled');

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.devices.microphone_on') }));

        expect(asked).not.toHaveBeenCalledWith(true);
        expect(FakeRoom.last.localParticipant.isMicrophoneEnabled).toBe(false);
        expect(
            screen
                .getByRole('button', { name: text(locale, 'meetings.devices.microphone_on') })
                .getAttribute('aria-pressed'),
        ).toBe('false');
    });

    it('names the reader’s own screen as theirs, and another’s by their name', async () => {
        inLocale(locale);
        onTestFinished(sharingScreens());
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();

        act(() => {
            FakeRoom.last.arrive('p:2');
            FakeRoom.last.localParticipant.shareScreen();
            FakeRoom.last.remoteParticipants.get('p:2')?.shareScreen();
            FakeRoom.last.emit('trackSubscribed');
        });

        expect(screen.getByRole('button', { name: text(locale, 'meetings.room.screen_on') })).toBeTruthy();
        expect(screen.getByRole('figure', { name: text(locale, 'meetings.room.own_screen') })).toBeTruthy();
        expect(
            screen.getByRole('figure', { name: text(locale, 'meetings.room.screen_of', { name: 'Grace Hopper' }) }),
        ).toBeTruthy();
    });

    it('goes back to the meeting when the reader leaves, or the media server lets them go', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') }));
        expect(visits()).toHaveBeenCalledWith(`${base}/5`);
        expect(asked.map((request) => request.url)).toEqual([`${base}/5/token`]);

        visits().mockClear();
        render(<Room {...props()} />);
        await connected();
        act(() => FakeRoom.last.emit('disconnected', DisconnectReason.PARTICIPANT_REMOVED));
        expect(visits()).toHaveBeenCalledWith(`${base}/5`);
    });

    it('says the connection broke off, and reconnects on request, when the reader wasn’t sent out', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();
        visits().mockClear();

        act(() => FakeRoom.last.emit('disconnected', DisconnectReason.SIGNAL_CLOSE));

        expect(screen.getByRole('status').textContent).toContain(text(locale, 'meetings.room.lost'));
        expect(visits()).not.toHaveBeenCalled();
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.reconnect') }));
        await vi.waitFor(() => expect(FakeRoom.last.connect).toHaveBeenCalledTimes(2));
        expect(screen.queryByText(text(locale, 'meetings.room.lost'))).toBeNull();
    });

    it('says when the room can’t be joined and tries again on request, staying on the page', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        FakeRoom.failNextConnect = true;
        render(<Room {...props()} />);

        await screen.findByText(text(locale, 'meetings.room.failed'));
        expect(screen.queryByText(text(locale, 'meetings.room.blocked'))).toBeNull();
        expect(visits()).not.toHaveBeenCalled();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.retry') }));

        await waitFor(() => expect(FakeRoom.last.connect).toHaveBeenCalledTimes(2));
        await waitFor(() => expect(screen.queryByText(text(locale, 'meetings.room.failed'))).toBeNull());
        expect(screen.getByText(text(locale, 'meetings.room.alone'))).toBeTruthy();
        expect(visits()).not.toHaveBeenCalled();
    });

    it('says when the media server answered but sound and picture didn’t get through, and tries again', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        FakeRoom.failNextMedia = true;
        render(<Room {...props()} />);

        await screen.findByText(text(locale, 'meetings.room.blocked'));
        expect(screen.queryByText(text(locale, 'meetings.room.failed'))).toBeNull();
        expect(visits()).not.toHaveBeenCalled();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.retry') }));

        await waitFor(() => expect(FakeRoom.last.connect).toHaveBeenCalledTimes(2));
        await waitFor(() => expect(screen.queryByText(text(locale, 'meetings.room.blocked'))).toBeNull());
        expect(screen.getByText(text(locale, 'meetings.room.alone'))).toBeTruthy();
    });

    it('keeps the meeting’s chat listening while its panel is closed, so it opens with what came meanwhile', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const chat = { base: '/chat' } as unknown as ChatEmbedded;
        const mounted = vi.fn();
        function Panel() {
            useEffect(mounted, []);
            return <p>the chat</p>;
        }
        render(
            <MeetingSlots.Provider value={{ chatPanel: () => <Panel /> }}>
                <Room {...props({ chat })} />
            </MeetingSlots.Provider>,
        );
        await connected();

        expect(mounted).toHaveBeenCalledTimes(1);
        expect(screen.queryByRole('complementary')).toBeNull();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.chat') }));
        expect(screen.getByRole('complementary', { name: text(locale, 'meetings.room.chat') }).textContent).toContain(
            'the chat',
        );
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.people') }));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.chat') }));

        expect(mounted).toHaveBeenCalledTimes(1);
    });

    it('says when a host ended the meeting, and lets a host end it once they confirm, saying so once', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.end') }));
        const confirm = () => screen.getByRole('group', { name: text(locale, 'meetings.show.end_confirm') });
        expect(confirm().textContent).toContain(text(locale, 'meetings.show.end_confirm'));
        await userEvent.click(within(confirm()).getByRole('button', { name: text(locale, 'meetings.cancel') }));
        expect(asked.map((each) => each.url)).not.toContain(`${base}/5/end`);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.show.end') }));
        await userEvent.click(within(confirm()).getByRole('button', { name: text(locale, 'meetings.show.end') }));
        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/end`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.ended',
            replace: {},
        });
        toasts().mockClear();
        visits().mockClear();
        await hear('MeetingEnded', { meeting_id: 5, by: ada });
        expect(toasts()).not.toHaveBeenCalled();
        expect(visits()).not.toHaveBeenCalled();

        render(<Room {...props()} />);
        await connected();
        await hear('MeetingEnded', { meeting_id: 5, by: grace });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.ended_by_host',
            replace: {},
        });
    });

    it('goes to the meeting once when it ends, and asks for nothing the events of its end bring after', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props({ me: grace, present: present(5, 'member') })} />);
        await connected();
        const reloaded = reloads();
        visits().mockClear();
        toasts().mockClear();

        await hear('MeetingEnded', { meeting_id: 5, by: ada });
        act(() => FakeRoom.last.emit('disconnected', DisconnectReason.ROOM_DELETED));
        await hear('RecordingEnded', { meeting_id: 5, recording_id: 3, by: null });
        await hear('ConsentChanged', { meeting_id: 5, attendee: 'p:2', kind: 'recording', given: false });
        await hear('MeetingEnded', { meeting_id: 5, by: ada });

        expect(visits()).toHaveBeenCalledTimes(1);
        expect(visits()).toHaveBeenCalledWith(`${base}/5`);
        expect(toasts()).toHaveBeenCalledTimes(1);
        expect(reloaded).not.toHaveBeenCalled();
    });

    it('shows no chat to who may not write in it', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const call = present(5, 'member', {
            meeting: meeting(5, { kind: 'call', title: null, conversation_id: null }),
        });
        render(<Room {...props({ present: call, abilities: [] })} />);
        await connected();

        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.chat') })).toBeNull();
    });

    it('opens a call’s chat with the first message, and loads it when another wrote first', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        const reloaded = reloads();
        const call = present(5, 'member', {
            meeting: meeting(5, { kind: 'call', title: null, conversation_id: null }),
        });
        render(<Room {...props({ present: call })} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.chat') }));
        const chat = screen.getByRole('complementary', { name: text(locale, 'meetings.room.chat') });
        expect(chat.textContent).toContain(text(locale, 'meetings.room.first_message'));
        const send = within(chat).getByRole('button', { name: text(locale, 'meetings.room.send') });
        expect(send).toHaveProperty('disabled', true);
        await userEvent.type(within(chat).getByRole('textbox', { name: text(locale, 'meetings.room.message') }), 'Hi!');
        await userEvent.click(send);

        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/messages`, data: { body: 'Hi!' } });
        expect(reloaded).toHaveBeenLastCalledWith({ only: ['present', 'chat'] });

        reloaded.mockClear();
        await hear('ChatOpened', { meeting_id: 5, conversation_id: 9, by: grace });
        expect(reloaded).toHaveBeenCalledWith({ only: ['present', 'chat'] });
    });

    it('shows a host who waits in the lobby above the videos, and lets them in from the people', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        const knocked = present(5, 'host');
        knocked.guests = [
            {
                id: 3,
                name: 'Charles',
                state: 'waiting',
                consent_at: '2026-12-16T10:00:00Z',
                arrived_at: '2026-12-16T10:00:00Z',
                joined_at: null,
                is_present: false,
            },
        ];
        render(<Room {...props({ present: knocked })} />);
        await connected();

        expect(screen.getByRole('status').textContent).toContain(
            text(locale, 'meetings.room.waiting', { names: 'Charles' }),
        );
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.show_waiting') }));
        expect(screen.queryByText(text(locale, 'meetings.room.waiting', { names: 'Charles' }))).toBeNull();

        const people = screen.getByRole('complementary', { name: text(locale, 'meetings.room.people') });
        const admit = within(people).getByRole('button', {
            name: text(locale, 'meetings.guests.admit', { name: 'Charles' }),
        });
        expect(admit.textContent).toBe(text(locale, 'meetings.guests.let_in'));
        await userEvent.click(admit);
        expect(asked.at(-1)).toEqual({ method: 'put', url: `${base}/5/guests/3/admission`, data: undefined });
    });

    it('names a guest a host took out apart from one never let in', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const after = present(5, 'host');
        const guest = {
            consent_at: '2026-12-16T10:00:00Z',
            arrived_at: '2026-12-16T10:00:00Z',
            is_present: false,
            state: 'turned_away' as const,
        };
        after.guests = [
            { ...guest, id: 3, name: 'Charles', joined_at: '2026-12-16T10:01:00Z' },
            { ...guest, id: 4, name: 'Dora', joined_at: null },
        ];
        render(<Room {...props({ present: after })} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.people') }));
        const people = screen.getByRole('complementary', { name: text(locale, 'meetings.room.people') });
        const [charles, dora] = within(people).getAllByRole('listitem').slice(-2);
        expect(charles?.textContent).toBe(`Charles${text(locale, 'meetings.guests.taken_out')}`);
        expect(dora?.textContent).toBe(`Dora${text(locale, 'meetings.guests.turned_away')}`);
    });

    it('lets a host take a guest who is in the room out of it', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        const inside = present(5, 'host');
        inside.guests = [
            {
                id: 3,
                name: 'Charles',
                state: 'admitted',
                consent_at: '2026-12-16T10:00:00Z',
                arrived_at: '2026-12-16T10:00:00Z',
                joined_at: '2026-12-16T10:01:00Z',
                is_present: true,
            },
        ];
        render(<Room {...props({ present: inside })} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.people') }));
        const people = screen.getByRole('complementary', { name: text(locale, 'meetings.room.people') });
        await userEvent.click(
            within(people).getByRole('button', { name: text(locale, 'meetings.show.remove', { name: 'Charles' }) }),
        );

        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/guests/3/admission`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.removed',
            replace: {},
        });
    });

    it('shows no lobby to a member', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props({ present: present(5, 'member') })} />);
        await connected();

        expect(screen.queryByRole('status')).toBeNull();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.show_waiting') })).toBeNull();
    });

    it('leaves the call from the room, and offers no way there to leave the meeting itself', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props({ present: present(5, 'member') })} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.people') }));

        const people = screen.getByRole('complementary', { name: text(locale, 'meetings.room.people') });
        expect(within(people).getByText(/Grace Hopper/)).toBeTruthy();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.show.leave') })).toBeNull();
        expect(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') })).toBeTruthy();
    });

    it('shows the meeting’s chat with the application’s panel, and a member sees no host buttons', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const chat = { base: '/chat' } as unknown as ChatEmbedded;
        render(
            <MeetingSlots.Provider value={{ chatPanel: (embedded) => <p>panel of {embedded.base}</p> }}>
                <Room {...props({ chat, present: present(5, 'member') })} />
            </MeetingSlots.Provider>,
        );
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.chat') }));

        expect(screen.getByRole('complementary', { name: text(locale, 'meetings.room.chat') }).textContent).toContain(
            'panel of /chat',
        );
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.show.end') })).toBeNull();
    });

    it('raises the reader’s hand for everyone, lists the hands in order, and tells who comes in later', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();
        const me = FakeRoom.last.localParticipant;
        const sent = () =>
            me.publishData.mock.calls.map(([payload, options]) => [new TextDecoder().decode(payload), options]);
        act(() => FakeRoom.last.arrive('p:2'));

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.raise_hand') }));
        act(() => FakeRoom.last.signal('p:2', { hand: true }));

        expect(sent()).toEqual([
            ['{"hand":true}', { reliable: true, topic: 'meetings', destinationIdentities: undefined }],
        ]);
        expect(
            screen.getByRole('button', { name: text(locale, 'meetings.room.lower_hand') }).getAttribute('aria-pressed'),
        ).toBe('true');
        expect(
            screen.getByText(
                text(locale, 'meetings.room.hands', { names: `${text(locale, 'meetings.you')}, Grace Hopper` }),
            ),
        ).toBeTruthy();
        const grace = screen.getByRole('figure', { name: 'Grace Hopper' });
        expect(
            within(grace).getByRole('img', {
                name: text(locale, 'meetings.room.hand_raised', { name: 'Grace Hopper' }),
            }),
        ).toBeTruthy();

        act(() => FakeRoom.last.arrive('p:3', 'Barbara'));
        act(() => {
            FakeRoom.last.signal('p:2', { hand: 'up' });
            FakeRoom.last.signal('p:3', { hand: true }, 'elsewhere');
        });

        expect(sent()[1]).toEqual([
            '{"hand":true}',
            { reliable: true, topic: 'meetings', destinationIdentities: ['p:3'] },
        ]);
        expect(
            screen.queryByRole('img', { name: text(locale, 'meetings.room.hand_raised', { name: 'Barbara' }) }),
        ).toBeNull();

        act(() => FakeRoom.last.signal('p:2', { hand: false }));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.lower_hand') }));

        expect(sent()[2][0]).toBe('{"hand":false}');
        expect(screen.queryByText(text(locale, 'meetings.room.hands', { names: 'Grace Hopper' }))).toBeNull();
        expect(
            within(grace).queryByRole('img', {
                name: text(locale, 'meetings.room.hand_raised', { name: 'Grace Hopper' }),
            }),
        ).toBeNull();
    });

    it('puts the hand down again when the others never heard of it', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();
        FakeRoom.last.localParticipant.publishData.mockRejectedValueOnce(new Error('closed'));

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.raise_hand') }));

        expect(
            screen.getByRole('button', { name: text(locale, 'meetings.room.raise_hand') }).getAttribute('aria-pressed'),
        ).toBe('false');
    });

    it('shows a reaction on the tile of who sent it for a moment, and sends the reader’s own', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        try {
            inLocale(locale);
            serve(() => ({ status: 200, body: joined }));
            render(<Room {...props()} />);
            await connected();
            act(() => FakeRoom.last.arrive('p:2'));
            const reacted = (name: string, reaction: string) =>
                screen.queryByRole('img', { name: text(locale, 'meetings.room.reacted', { name, reaction }) });

            act(() => {
                FakeRoom.last.signal('p:2', { reaction: '👍' });
                FakeRoom.last.signal('p:2', { reaction: '<b>hi</b>' });
            });
            await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.react') }));
            await userEvent.click(
                within(screen.getByRole('group', { name: text(locale, 'meetings.room.reactions') })).getByRole(
                    'button',
                    {
                        name: text(locale, 'meetings.room.react_with', { reaction: '🎉' }),
                    },
                ),
            );

            expect(reacted('Grace Hopper', '👍')).toBeTruthy();
            expect(screen.queryByText('<b>hi</b>')).toBeNull();
            expect(reacted(text(locale, 'meetings.you'), '🎉')).toBeTruthy();
            expect(new TextDecoder().decode(FakeRoom.last.localParticipant.publishData.mock.calls[0][0])).toBe(
                '{"reaction":"🎉"}',
            );
            expect(screen.queryByRole('group', { name: text(locale, 'meetings.room.reactions') })).toBeNull();

            act(() => {
                vi.advanceTimersByTime(4000);
            });

            expect(reacted('Grace Hopper', '👍')).toBeNull();
            expect(reacted(text(locale, 'meetings.you'), '🎉')).toBeNull();
        } finally {
            vi.useRealTimers();
        }
    });

    it('shows nine tiles a page, and in the speaker view who speaks large with four beside', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();
        act(() => {
            for (let number = 10; number < 20; number++) {
                FakeRoom.last.arrive(`p:${number}`, `Person ${number}`);
            }
        });
        const tiles = () => screen.getAllByRole('figure').map((tile) => tile.getAttribute('aria-label'));
        const pages = () => screen.getByRole('navigation', { name: text(locale, 'meetings.room.pages') });

        expect(tiles()).toHaveLength(9);
        expect(pages().textContent).toContain(text(locale, 'meetings.room.page', { page: 1, pages: 2 }));
        expect(
            (
                within(pages()).getByRole('button', {
                    name: text(locale, 'meetings.room.previous_page'),
                }) as HTMLButtonElement
            ).disabled,
        ).toBe(true);

        await userEvent.click(within(pages()).getByRole('button', { name: text(locale, 'meetings.room.next_page') }));

        expect(tiles()).toEqual(['Person 18', 'Person 19']);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.speaker_view') }));
        act(() => {
            FakeRoom.last.activeSpeakers = [FakeRoom.last.remoteParticipants.get('p:15')!];
            FakeRoom.last.emit('activeSpeakersChanged');
        });

        expect(tiles()[0]).toBe('Person 15');
        expect(tiles()).toHaveLength(5);
        expect(pages().textContent).toContain(text(locale, 'meetings.room.page', { page: 1, pages: 3 }));

        act(() => {
            FakeRoom.last.activeSpeakers = [];
            FakeRoom.last.remoteParticipants.get('p:12')?.shareScreen();
            FakeRoom.last.emit('trackSubscribed');
        });

        expect(tiles()[0]).toBe(text(locale, 'meetings.room.screen_of', { name: 'Person 12' }));
        expect(tiles()).toHaveLength(5);
    });

    it('switches the reader’s microphone in the room, and says when a device can’t be switched', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        FakeRoom.getLocalDevices.mockImplementation(async (kind) =>
            kind === 'audioinput'
                ? [device(kind, 'desk', 'Desk microphone'), device(kind, 'headset', '')]
                : [device(kind, 'front', 'Front camera')],
        );
        render(<Room {...props()} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.devices') }));
        const panel = screen.getByRole('complementary', { name: text(locale, 'meetings.room.devices') });
        const microphone = await within(panel).findByLabelText(text(locale, 'meetings.devices.microphone'));
        await waitFor(() =>
            expect(
                within(microphone).getByRole('option', {
                    name: text(locale, 'meetings.devices.unnamed', { number: 2 }),
                }),
            ).toBeTruthy(),
        );
        await userEvent.selectOptions(microphone, 'headset');

        expect(FakeRoom.last.switchActiveDevice).toHaveBeenCalledWith('audioinput', 'headset');
        expect(within(panel).queryByRole('alert')).toBeNull();
        expect(within(panel).getByLabelText(text(locale, 'meetings.devices.camera'))).toBeTruthy();

        FakeRoom.last.switchActiveDevice.mockResolvedValueOnce(false);
        await userEvent.selectOptions(microphone, 'desk');

        expect(within(panel).getByRole('alert').textContent).toBe(text(locale, 'meetings.devices.switch_failed'));
    });

    it('offers to turn the sound on when the browser holds it back', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props()} />);
        await connected();

        act(() => {
            FakeRoom.last.canPlaybackAudio = false;
            FakeRoom.last.emit('audioPlaybackChanged');
        });
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.start_audio') }));

        expect(FakeRoom.last.startAudio).toHaveBeenCalled();
        expect(screen.queryByText(text(locale, 'meetings.room.audio_blocked'))).toBeNull();
    });

    it('says whom a call rings for, with a quiet ringback, and hangs up for both', async () => {
        inLocale(locale);
        playsSound(true);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 204 },
        );
        const visited = visits();
        const { unmount } = render(<Room {...props({ present: call('ringing') })} />);
        await connected();

        expect(screen.getByText(text(locale, 'meetings.room.ringing', { name: 'Grace Hopper' }))).toBeTruthy();
        expect(screen.queryByText(text(locale, 'meetings.room.alone'))).toBeNull();
        expect(FakeAudioContext.made).toHaveLength(1);
        expect(FakeAudioContext.made[0].volume.gain.setValueAtTime).toHaveBeenCalledWith(0.05, 0);
        expect(FakeAudioContext.made[0].volume.gain.setValueAtTime).toHaveBeenCalledWith(0, 1);

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.hang_up') }));

        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/end`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.call_ended',
            replace: {},
        });
        expect(visited).toHaveBeenCalledWith(`${base}/5`);
        expect(sessionStorage.getItem('meetings.hung_up')).toBe('5');
        unmount();
        expect(FakeAudioContext.made[0].close).toHaveBeenCalled();
    });

    it('hangs up a call that rings when the caller leaves, and offers no second way to end it', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 204 },
        );
        const visited = visits();
        render(<Room {...props({ present: call('ringing') })} />);
        await connected();

        expect(screen.queryByRole('button', { name: text(locale, 'meetings.show.end') })).toBeNull();
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') }));

        await waitFor(() => expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/end`, data: undefined }));
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.call_ended',
            replace: {},
        });
        expect(visited).toHaveBeenCalledWith(`${base}/5`);
    });

    it('hangs up a call that rings when the caller leaves before their own connection stands', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 204 },
        );
        const visited = visits();
        FakeRoom.failNextConnect = true;
        render(<Room {...props({ present: call('ringing') })} />);
        await screen.findByText(text(locale, 'meetings.room.failed'));

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') }));

        await waitFor(() => expect(visited).toHaveBeenCalledWith(`${base}/5`));
        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/end`, data: undefined });
    });

    it('keeps the caller in the room when hanging up fails, and says why', async () => {
        inLocale(locale);
        serve((request) => (request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 500 }));
        const visited = visits();
        visited.mockClear();
        render(<Room {...props({ present: call('ringing') })} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') }));

        await waitFor(() =>
            expect(toasts()).toHaveBeenCalledWith('toast', {
                type: 'error',
                message: 'meetings.toasts.refused',
                replace: { reason: text(locale, 'meetings.errors.unknown') },
            }),
        );
        expect(FakeRoom.last.disconnect).not.toHaveBeenCalled();
        expect(visited).not.toHaveBeenCalled();
        expect(sessionStorage.getItem('meetings.hung_up')).toBeNull();
        expect(screen.getByText(text(locale, 'meetings.room.ringing', { name: 'Grace Hopper' }))).toBeTruthy();
    });

    it.each([true, false])(
        'hangs up an answered call as the reader leaves, and says that it ended only if it did: %s',
        async (ended) => {
            inLocale(locale);
            const asked = serve((request) => ({
                status: 200,
                body: request.url.endsWith('/token') ? joined : { ended },
            }));
            const visited = visits();
            // The page didn't hear yet that they answered.
            render(<Room {...props({ present: call('ringing') })} />);
            await connected();
            act(() => FakeRoom.last.arrive('p:2'));

            expect(screen.getByRole('button', { name: text(locale, 'meetings.show.end') })).toBeTruthy();
            await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') }));

            await waitFor(() => expect(visited).toHaveBeenCalledWith(`${base}/5`));
            expect(FakeRoom.last.disconnect).toHaveBeenCalled();
            expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/hang-up`, data: undefined });
            expect(toasts().mock.calls).toEqual(
                ended ? [['toast', { type: 'success', message: 'meetings.toasts.call_ended', replace: {} }]] : [],
            );
        },
    );

    it('lets the reader out of an answered call even when hanging up fails, and says why', async () => {
        inLocale(locale);
        serve((request) => (request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 500 }));
        const visited = visits();
        render(<Room {...props({ present: call('accepted') })} />);
        await connected();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.room.leave') }));

        await waitFor(() => expect(visited).toHaveBeenCalledWith(`${base}/5`));
        expect(FakeRoom.last.disconnect).toHaveBeenCalled();
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.unknown') },
        });
    });

    it('hangs up nothing when the media server lets the reader go, as for a second tab', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        const visited = visits();
        render(<Room {...props({ present: call('accepted') })} />);
        await connected();

        act(() => FakeRoom.last.emit('disconnected', DisconnectReason.DUPLICATE_IDENTITY));

        expect(visited).toHaveBeenCalledWith(`${base}/5`);
        expect(asked.some((request) => request.url.endsWith('/hang-up'))).toBe(false);
    });

    it.each([
        [grace, 'meetings.toasts.call_ended_by', { name: 'Grace Hopper' }],
        [null, 'meetings.toasts.call_ended', {}],
    ] as const)('says who ended the call, and leads to its page', async (by, message, replace) => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const visited = visits();
        render(<Room {...props({ present: call('accepted') })} />);
        await connected();

        await hear('MeetingEnded', { meeting_id: 5, by });

        expect(toasts().mock.calls).toEqual([['toast', { type: 'success', message, replace }]]);
        expect(visited).toHaveBeenCalledWith(`${base}/5`);
    });

    it('falls silent and says no more that it rings once the call is answered', async () => {
        inLocale(locale);
        playsSound(true);
        serve(() => ({ status: 200, body: joined }));
        const { rerender } = render(<Room {...props({ present: call('ringing') })} />);
        await connected();

        rerender(<Room {...props({ present: call('accepted') })} />);

        expect(FakeAudioContext.made[0].close).toHaveBeenCalled();
        expect(screen.queryByText(text(locale, 'meetings.room.ringing', { name: 'Grace Hopper' }))).toBeNull();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.hang_up') })).toBeNull();
    });

    it('falls silent the moment the one called comes into the room', async () => {
        inLocale(locale);
        playsSound(true);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props({ present: call('ringing') })} />);
        await connected();

        act(() => FakeRoom.last.arrive('p:2'));

        expect(FakeAudioContext.made[0].close).toHaveBeenCalled();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.hang_up') })).toBeNull();
    });

    it('rings without a sound where the reader did nothing on the page yet', async () => {
        inLocale(locale);
        playsSound(false);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props({ present: call('ringing') })} />);
        await connected();

        expect(screen.getByText(text(locale, 'meetings.room.ringing', { name: 'Grace Hopper' }))).toBeTruthy();
        expect(FakeAudioContext.made).toEqual([]);
    });

    it('says nothing rings to who was called, nor in a planned meeting', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const ringing = call('ringing');
        render(<Room {...props({ me: grace, present: { ...ringing, guests: null, role: 'member' } })} />);
        await connected();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.hang_up') })).toBeNull();

        render(<Room {...props({ present: { ...ringing, meeting: meeting(5) } })} />);
        await connected();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.room.hang_up') })).toBeNull();
    });

    it.each<['declined' | 'missed', 'meetings.toasts.call_declined' | 'meetings.toasts.call_missed']>([
        ['declined', 'meetings.toasts.call_declined'],
        ['missed', 'meetings.toasts.call_missed'],
    ])('says by name when the one called %s, once, and goes to the call', async (state, said) => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...props({ present: call('ringing') })} />);
        await connected();
        toasts().mockClear();
        const visited = visits();

        await hear('CallAnswered', { meeting_id: 5, callee: grace, state });
        await hear('MeetingEnded', { meeting_id: 5, by: state === 'declined' ? grace : null });

        expect(toasts()).toHaveBeenCalledTimes(1);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: said,
            replace: { name: 'Grace Hopper' },
        });
        expect(visited).toHaveBeenCalledWith(`${base}/5`);
    });

    it('keeps the screen on while in the room, and lets it go after', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const release = vi.fn(async () => undefined);
        const request = vi.fn(async () => ({ release }));
        Object.defineProperty(navigator, 'wakeLock', { value: { request }, configurable: true });
        try {
            const { unmount } = render(<Room {...props()} />);
            await connected();

            expect(request).toHaveBeenCalledWith('screen');

            unmount();

            expect(release).toHaveBeenCalled();
        } finally {
            Reflect.deleteProperty(navigator, 'wakeLock');
        }
    });
});
