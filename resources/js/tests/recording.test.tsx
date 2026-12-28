import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import {
    type MeetingKeptRecording,
    type MeetingPresent,
    type MeetingTranscript,
    type PageProps,
} from '@/wayfinder/pages';

import Guest from '../pages/vendor/meetings/Guest';
import Index from '../pages/vendor/meetings/Index';
import Room from '../pages/vendor/meetings/Room';
import Show from '../pages/vendor/meetings/Show';
import { type MessageKey } from '../vendor/meetings/i18n';
import { recordedIn } from '../vendor/meetings/recording';
import { DisconnectReason, FakeRoom } from './livekit';
import {
    ada,
    base,
    grace,
    guestText,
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
} from './meetings';

vi.mock('livekit-client', async () => (await import('./livekit')).livekit);

// Recording a meeting, as its people see it: the question whether they agree, who is recorded, and changing one's mind.

const joined = { meeting_id: 5, attendee: 'p:1', url: 'wss://media.test', token: 'secret', expires_at: '' };
const privacy = 'https://app.test/privacy';
const running = {
    id: 3,
    meeting_id: 5,
    state: 'running',
    started_by: ada,
    started_at: '2026-12-16T09:05:00Z',
    ended_at: null,
} as unknown as MeetingPresent['recording'];

function recordable(role: 'host' | 'member', change: Partial<MeetingPresent> = {}) {
    return present(5, role, { meeting: meeting(5, { allows_recording: true }), ...change });
}

function shared(change: Partial<MeetingPresent>, role: 'host' | 'member' = 'host') {
    return {
        me: ada,
        present: recordable(role, change),
        people,
        abilities: ['record'],
        base,
        privacy_notice_url: privacy,
    };
}

const roomProps = (change: Partial<MeetingPresent> = {}, role: 'host' | 'member' = 'host') =>
    ({ ...shared(change, role), chat: null }) as PageProps<'vendor/meetings/Room'>;

const showProps = (change: Partial<MeetingPresent> = {}) =>
    ({ ...shared(change), people_url: peopleUrl }) as PageProps<'vendor/meetings/Show'>;

async function connected() {
    await waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalled());
    await act(async () => undefined);
}

describe.each(['de', 'en'])('a recorded meeting in %s', (locale) => {
    const button = (key: MessageKey) => screen.getByRole('button', { name: text(locale, key) });
    const noButton = (key: MessageKey) => expect(screen.queryByRole('button', { name: text(locale, key) })).toBeNull();
    const questions = (textFor = text) =>
        (['meetings.recording.question', 'meetings.transcript.question'] as const)
            .map((key) => textFor(locale, key))
            .filter((question) => screen.queryByRole('group', { name: question }));

    it('asks the reader once the room is recorded, sends their answer, and says when it is over', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        const { rerender } = render(<Room {...roomProps()} />);
        await connected();
        expect(screen.queryByText(text(locale, 'meetings.recording.question'))).toBeNull();

        act(() => FakeRoom.last.record([]));

        const says = screen.getByText(text(locale, 'meetings.recording.running'));
        expect(says.getAttribute('aria-live')).toBe('polite');
        expect(screen.getByText(text(locale, 'meetings.recording.explained'))).toBeTruthy();
        expect(
            screen.getByRole('link', { name: text(locale, 'meetings.recording.privacy_notice') }).getAttribute('href'),
        ).toBe(privacy);
        expect(button('meetings.recording.decline')).toBeTruthy();
        // The question blocks nothing: the reader's own buttons stay within reach.
        expect(button('meetings.room.leave')).toBeTruthy();

        await userEvent.click(button('meetings.recording.agree'));

        expect(asked.at(-1)).toEqual({ method: 'put', url: `${base}/5/consents/recording`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.consent_given',
            replace: {},
        });
        expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });

        rerender(<Room {...roomProps({ recording_answer: 'given' })} />);
        expect(screen.getByText(text(locale, 'meetings.recording.given'))).toBeTruthy();

        act(() => FakeRoom.last.record(null));
        expect(screen.queryByText(text(locale, 'meetings.recording.running'))).toBeNull();
        expect(screen.getByText(text(locale, 'meetings.recording.over'))).toBeTruthy();
    });

    it('keeps saying so while the videos scroll and a panel covers them, and reads it out once', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...roomProps()} />);
        await connected();
        act(() => FakeRoom.last.record([]));
        const running = () => screen.getAllByText(text(locale, 'meetings.recording.running'));

        expect(running()).toHaveLength(1);
        expect(running()[0].closest('.overflow-y-auto')).toBeNull();
        expect(screen.getByText(text(locale, 'meetings.recording.question')).closest('.overflow-y-auto')).toBeTruthy();

        await userEvent.click(button('meetings.room.people'));

        const panel = screen.getByRole('complementary', { name: text(locale, 'meetings.room.people') });
        const onPanel = running().filter((notice) => panel.contains(notice));
        expect(onPanel).toHaveLength(1);
        expect(onPanel[0].getAttribute('aria-hidden')).toBe('true');
        expect(onPanel[0].closest('.overflow-y-auto')).toBeNull();
        expect(running().filter((notice) => notice.closest('[aria-live]'))).toHaveLength(1);

        act(() => FakeRoom.last.record(null));
        expect(screen.queryAllByText(text(locale, 'meetings.recording.running'))).toHaveLength(0);
    });

    it.each([
        ['given', 'meetings.recording.withdraw', 'meetings.toasts.consent_withdrawn'],
        [null, 'meetings.recording.decline', 'meetings.toasts.consent_declined'],
    ] as const)('takes a no from who answered %s before', async (answer, press, message) => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        render(<Room {...roomProps({ recording_answer: answer }, 'member')} />);
        await connected();
        act(() => FakeRoom.last.record(answer ? ['p:1'] : []));

        await userEvent.click(button(press));

        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/consents/recording`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', { type: 'success', message, replace: {} });
    });

    it('asks who declined again only when they want to change their answer, and says why that failed', async () => {
        inLocale(locale);
        let refuse = false;
        serve(() => (refuse ? { status: 429 } : { status: 200, body: joined }));
        render(<Room {...roomProps({ recording_answer: 'declined' })} />);
        await connected();
        act(() => FakeRoom.last.record([]));
        expect(screen.getByText(text(locale, 'meetings.recording.declined'))).toBeTruthy();
        noButton('meetings.recording.agree');

        await userEvent.click(button('meetings.recording.change'));
        refuse = true;
        await userEvent.click(button('meetings.recording.agree'));

        expect(screen.getByRole('alert').textContent).toBe(text(locale, 'meetings.errors.too_many'));
        expect(button('meetings.recording.agree')).toBeTruthy();
    });

    it('lets a host start and stop it, and tells them when the media server can’t', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 200, body: running },
        );
        const { rerender } = render(<Room {...roomProps()} />);
        await connected();

        await userEvent.click(button('meetings.recording.start'));
        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/recording`, data: { records: 'sound' } });
        rerender(<Room {...roomProps({ recording: running })} />);
        await userEvent.click(button('meetings.recording.stop'));
        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/recording`, data: undefined });
        for (const message of ['meetings.toasts.recording_started', 'meetings.toasts.recording_stopped']) {
            expect(toasts()).toHaveBeenCalledWith('toast', { type: 'success', message, replace: {} });
        }

        await hear('RecordingUnavailable', { meeting_id: 5 });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.recording_unavailable',
            replace: {},
        });
    });

    it('offers no recording to a member, to a host who may not record, or in a call or a huddle without it', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        for (const props of [
            roomProps({}, 'member'),
            { ...roomProps(), abilities: [] },
            { ...roomProps({ meeting: meeting(5) }), abilities: [] },
            roomProps({ meeting: meeting(5) }, 'member'),
            roomProps({ meeting: meeting(5, { kind: 'call' }) }),
            roomProps({ meeting: meeting(5, { kind: 'instant' }) }, 'member'),
            {
                ...roomProps({ meeting: meeting(5, { kind: 'call', allows_recording: true }) }, 'member'),
                abilities: [],
            },
        ]) {
            const { unmount } = render(<Room {...props} />);
            await connected();
            noButton('meetings.recording.start');
            unmount();
        }
    });

    it.each(['call', 'instant'] as const)(
        'lets who may record start and stop the recording of a %s, and hears when another did',
        async (kind) => {
            inLocale(locale);
            const asked = serve((request) =>
                request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 200, body: running },
            );
            const conversation = { meeting: meeting(5, { kind, allows_recording: true }) };
            const { rerender } = render(<Room {...roomProps(conversation, 'member')} />);
            await connected();
            noButton('meetings.show.end');

            await userEvent.click(button('meetings.recording.start'));
            expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/recording`, data: { records: 'sound' } });

            for (const [event, payload] of [
                ['RecordingStarted', { meeting_id: 5, recording_id: 3, by: grace }],
                ['RecordingEnded', { meeting_id: 5, recording_id: 3, by: grace }],
            ] as const) {
                reloads().mockClear();
                await hear(event, payload);
                expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });
            }

            rerender(<Room {...roomProps({ ...conversation, recording: running }, 'member')} />);
            await userEvent.click(button('meetings.recording.stop'));
            expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/recording`, data: undefined });
        },
    );

    it('offers no recording while the call still rings', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const participants = [
            { ...participant(ada, 'host'), call_state: 'accepted' as const },
            { ...participant(grace, 'member'), call_state: 'ringing' as const },
        ];
        const ringing = { meeting: meeting(5, { kind: 'call', allows_recording: true }), participants };
        render(<Room {...roomProps(ringing)} />);
        await connected();

        noButton('meetings.recording.start');
    });

    it('lets a host who may record allow it in the room, and starts nothing by that', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 204, body: null },
        );
        render(<Room {...roomProps({ meeting: meeting(5) })} />);
        await connected();

        await userEvent.click(button('meetings.recording.start'));
        const question = screen.getByRole('dialog', { name: text(locale, 'meetings.recording.allow_question') });
        expect(question.textContent).toContain(text(locale, 'meetings.recording.allow_explained'));
        await userEvent.click(within(question).getByRole('button', { name: text(locale, 'meetings.recording.allow') }));

        expect(asked.map(({ method, url }) => [method, url])).toEqual([
            ['post', `${base}/5/token`],
            ['put', `${base}/5/recording/permission`],
        ]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.recording_allowed',
            replace: {},
        });
        expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });
        expect(screen.queryByRole('dialog')).toBeNull();
    });

    it('allows nothing when the host changes their mind', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        render(<Room {...roomProps({ meeting: meeting(5) })} />);
        await connected();

        await userEvent.click(button('meetings.recording.start'));
        await userEvent.click(button('meetings.cancel'));

        expect(screen.queryByRole('dialog')).toBeNull();
        expect(asked.map((each) => each.url)).toEqual([`${base}/5/token`]);
    });

    it('says that a recording runs and who started it, and stops it only once told so again', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 204, body: null },
        );
        const recording = { ...running, started_by: grace } as MeetingPresent['recording'];
        render(<Room {...roomProps({ recording })} />);
        await connected();
        noButton('meetings.recording.start');
        noButton('meetings.recording.stop');

        await userEvent.click(button('meetings.recording.runs'));
        const shown = screen.getByRole('dialog', { name: text(locale, 'meetings.recording.runs') });
        expect(shown.textContent).toContain(
            text(locale, 'meetings.recording.runs_explained', { name: 'Grace Hopper' }),
        );
        expect(asked).toHaveLength(1);
        await userEvent.click(within(shown).getByRole('button', { name: text(locale, 'meetings.recording.stop') }));

        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/recording`, data: undefined });
        expect(screen.queryByRole('dialog')).toBeNull();
    });

    it.each([
        [true, 'delete', 'meetings.toasts.recording_disallowed'],
        [false, 'put', 'meetings.toasts.recording_allowed'],
    ] as const)('changes on the meeting’s page whether it may be recorded, from %s', async (before, method, said) => {
        inLocale(locale);
        const asked = serve(() => ({ status: 204, body: null }));
        render(<Show {...showProps({ meeting: meeting(5, { allows_recording: before }) })} />);
        const allows = screen.getByRole<HTMLInputElement>('checkbox', {
            name: text(locale, 'meetings.schedule.allows_recording'),
        });
        expect(allows.checked).toBe(before);

        await userEvent.click(allows);

        expect(asked).toEqual([{ method, url: `${base}/5/recording/permission`, data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', { type: 'success', message: said, replace: {} });
        expect(reloads()).toHaveBeenCalledWith({ only: ['present', 'people'] });
    });

    it('says why recording can’t be turned off any more, and leaves it on', async () => {
        inLocale(locale);
        serve(() => ({
            status: 409,
            body: {
                message:
                    'This meeting has been recorded. You can only turn recording off once nothing recorded is kept any more.',
            },
        }));
        render(<Show {...showProps()} />);
        const allows = screen.getByRole<HTMLInputElement>('checkbox', {
            name: text(locale, 'meetings.schedule.allows_recording'),
        });

        await userEvent.click(allows);

        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.recorded_already') },
        });
        expect(allows.checked).toBe(true);
        expect(reloads()).not.toHaveBeenCalled();
    });

    it('offers that change to nobody else, nor in a call or once the meeting is over', () => {
        inLocale(locale);
        const ended_at = '2026-12-16T10:00:00Z';
        for (const props of [
            { ...showProps(), present: recordable('member') },
            { ...showProps(), abilities: [] },
            showProps({ meeting: meeting(5, { kind: 'call', allows_recording: true }) }),
            showProps({ meeting: meeting(5, { kind: 'instant', allows_recording: true }) }),
            showProps({ meeting: meeting(5, { allows_recording: true, ended_at }) }),
        ] as PageProps<'vendor/meetings/Show'>[]) {
            const { unmount } = render(<Show {...props} />);
            expect(
                screen.queryByRole('checkbox', { name: text(locale, 'meetings.schedule.allows_recording') }),
            ).toBeNull();
            unmount();
        }
    });

    it('marks who is recorded among the people and the guests', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const charles = {
            id: 7,
            name: 'Charles',
            state: 'admitted' as const,
            consent_at: '2026-12-16T09:00:00Z',
            arrived_at: '2026-12-16T09:00:00Z',
            joined_at: '2026-12-16T09:00:00Z',
            is_present: true,
        };
        render(<Room {...roomProps({ guests: [charles] })} />);
        await connected();
        act(() => FakeRoom.last.record(['p:2', 'g:7']));

        await userEvent.click(button('meetings.room.people'));

        const marked = screen
            .getAllByRole('listitem')
            .filter((item) => within(item).queryByText(text(locale, 'meetings.recording.recorded')))
            .map((item) => item.textContent);
        expect(marked).toHaveLength(2);
        expect(marked[0]).toContain('Grace Hopper');
        expect(marked[1]).toContain('Charles');
    });

    it('reads the meeting again for the reader’s own answer, not for everyone else’s', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        render(<Room {...roomProps({}, 'member')} />);
        await connected();
        reloads().mockClear();

        await hear('ConsentChanged', { meeting_id: 5, attendee: 'p:2', kind: 'recording', given: true });
        await hear('RecordingStarted', { meeting_id: 5, recording_id: 3, by: grace });
        expect(reloads()).not.toHaveBeenCalled();

        await hear('ConsentChanged', { meeting_id: 5, attendee: 'p:1', kind: 'recording', given: true });
        expect(reloads()).toHaveBeenCalledTimes(1);
    });

    it('lets a host stop a recording they may not start', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.method === 'delete' ? { status: 204 } : { status: 200, body: joined },
        );
        const { rerender } = render(<Room {...roomProps({ recording: running })} abilities={[]} />);
        await connected();

        await userEvent.click(button('meetings.recording.stop'));

        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/recording`, data: undefined });
        rerender(<Room {...roomProps()} abilities={[]} />);
        noButton('meetings.recording.start');
        noButton('meetings.recording.stop');
    });

    it('lets a participant answer before the room, and withdraw once the meeting is over', async () => {
        inLocale(locale);
        const asked = serve();
        const { rerender } = render(<Show {...showProps()} />);
        await userEvent.click(button('meetings.recording.agree'));
        expect(asked.at(-1)?.method).toBe('put');

        const over = meeting(5, { allows_recording: true, ended_at: '2026-12-16T10:00:00Z' });
        rerender(<Show {...showProps({ meeting: over, recording_answer: 'given' })} />);
        await userEvent.click(button('meetings.recording.withdraw'));
        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/consents/recording`, data: undefined });

        rerender(<Show {...showProps({ meeting: over, recording_answer: 'withdrawn' })} />);
        expect(screen.getByText(text(locale, 'meetings.recording.withdrawn'))).toBeTruthy();
        noButton('meetings.recording.change');

        rerender(<Show {...showProps({ meeting: over, recording_answer: null })} />);
        noButton('meetings.recording.agree');

        rerender(<Show {...showProps({ meeting: meeting(5) })} />);
        expect(screen.queryByText(text(locale, 'meetings.show.recording_description'))).toBeNull();
    });

    it('asks a guest in the lobby apart from the privacy notice, and lets them withdraw in the room and after it', async () => {
        inLocale(locale);
        const own = { state_url: '/state?s', token_url: '/token?s', consents_url: '/consents?s' };
        const asked = serve((request) => {
            if (request.url === '/link') {
                return { status: 201, body: { guest: { id: 7, name: 'Charles', state: 'admitted' }, ...own } };
            }
            return request.url === own.state_url
                ? { status: 200, body: { state: 'admitted' } }
                : { status: 200, body: { ...joined, attendee: 'g:7' } };
        });
        render(
            <Guest
                meeting={{ title: 'Review', allows_recording: true, can_transcribe: false }}
                arrive_url="/link"
                closed={null}
                privacy_notice_url={privacy}
            />,
        );
        expect(
            screen.getByRole('link', { name: text(locale, 'meetings.recording.privacy_notice') }).getAttribute('href'),
        ).toBe(privacy);
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent')));
        const recording = screen.getByLabelText<HTMLInputElement>(text(locale, 'meetings.lobby.recording'));
        expect(recording.checked).toBe(false);
        await userEvent.click(recording);
        await userEvent.click(button('meetings.lobby.ask'));
        expect(asked[0].data).toEqual({ name: 'Charles', consent: true, recording: true, transcript: false });

        await connected();
        act(() => FakeRoom.last.record(['g:7']));
        await userEvent.click(button('meetings.recording.withdraw'));
        expect(asked.at(-1)).toEqual({
            method: 'put',
            url: own.consents_url,
            data: { kind: 'recording', given: false },
        });
        expect(screen.getByText(guestText(locale, 'meetings.recording.withdrawn'))).toBeTruthy();

        await userEvent.click(button('meetings.recording.change'));
        await userEvent.click(button('meetings.recording.agree'));
        await act(async () => FakeRoom.last.emit('disconnected', DisconnectReason.DUPLICATE_IDENTITY));
        await screen.findByText(text(locale, 'meetings.lobby.left'));
        await userEvent.click(button('meetings.recording.withdraw'));
        expect(asked.at(-1)?.data).toEqual({ kind: 'recording', given: false });
        expect(screen.getByText(guestText(locale, 'meetings.recording.withdrawn'))).toBeTruthy();
    });

    it('asks a member only while the room is recorded, also in a meeting allowed to be after they came', async () => {
        inLocale(locale);
        serve(() => ({ status: 200, body: joined }));
        const { rerender } = render(<Room {...roomProps({}, 'member')} />);
        await connected();
        expect(questions()).toEqual([]);

        act(() => FakeRoom.last.record([], false, 'transcript'));
        expect(questions()).toEqual([text(locale, 'meetings.transcript.question')]);

        rerender(<Room {...roomProps({ meeting: meeting(5) }, 'member')} />);
        expect(questions()).toEqual([text(locale, 'meetings.transcript.question')]);
    });

    it.each([true, false])(
        'asks a guest only while the room is recorded, in a meeting that allowed it when they came: %s',
        async (allows_recording) => {
            inLocale(locale);
            const own = { state_url: '/state?s', token_url: '/token?s', consents_url: '/consents?s' };
            serve((request) => {
                if (request.url === '/link') {
                    return { status: 201, body: { guest: { id: 7, name: 'Charles', state: 'admitted' }, ...own } };
                }
                return { status: 200, body: { ...joined, attendee: 'g:7' } };
            });
            render(
                <Guest
                    meeting={{ title: 'Review', allows_recording, can_transcribe: allows_recording }}
                    arrive_url="/link"
                    closed={null}
                    privacy_notice_url={null}
                />,
            );
            await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
            await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice')));
            await userEvent.click(button('meetings.lobby.ask'));
            await connected();
            expect(questions(guestText)).toEqual([]);

            act(() => FakeRoom.last.record([], false, 'sound_and_transcript'));
            expect(questions(guestText)).toEqual([
                guestText(locale, 'meetings.recording.question'),
                guestText(locale, 'meetings.transcript.question'),
            ]);
        },
    );

    it('asks a guest nothing about a recording in a meeting without one', () => {
        inLocale(locale);
        render(
            <Guest
                meeting={{ title: 'Review', allows_recording: false, can_transcribe: false }}
                arrive_url="/link"
                closed={null}
                privacy_notice_url={null}
            />,
        );

        expect(screen.queryByLabelText(text(locale, 'meetings.lobby.recording'))).toBeNull();
        // Nobody confirms to have read a notice that isn't there.
        expect(screen.queryByRole('link')).toBeNull();
        expect(screen.queryByLabelText(text(locale, 'meetings.lobby.consent'))).toBeNull();
        expect(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice'))).toBeTruthy();
    });

    it('lets who may record schedule a meeting that allows it', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 201, body: meeting(9) }));
        const props = {
            me: ada,
            shelf: 'open',
            meetings: [],
            people: [],
            abilities: ['schedule', 'record'],
            people_url: peopleUrl,
            base,
        } as PageProps<'vendor/meetings/Index'>;
        const { rerender } = render(<Index {...props} />);

        await userEvent.click(screen.getAllByRole('button', { name: text(locale, 'meetings.schedule.open') })[0]);
        await userEvent.type(screen.getByLabelText(text(locale, 'meetings.schedule.name')), 'Retro');
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.schedule.allows_recording')));
        rerender(<Index {...props} abilities={['schedule']} />);
        expect(screen.queryByLabelText(text(locale, 'meetings.schedule.allows_recording'))).toBeNull();
        rerender(<Index {...props} />);
        await userEvent.click(button('meetings.schedule.submit'));

        expect(asked.at(-1)?.data).toMatchObject({ title: 'Retro', allows_recording: true });
    });
});

describe('what the server writes into the room', () => {
    it.each([
        [undefined, null],
        ['', null],
        ['not json', null],
        ['null', null],
        ['{"recording":null}', null],
        ['{"recording":{"attendees":[]}}', []],
        ['{"recording":{"attendees":["p:1",2]}}', ['p:1']],
        ['{"recording":{}}', []],
    ])('reads %s as %j', (metadata, recorded) => {
        expect(recordedIn(metadata)).toEqual(recorded);
    });
});

// What the meeting says afterwards of the reader's answers: only what they answered, or were asked in the room and left
// open; of what nobody asked them, nothing.
describe.each(['de', 'en'])('what a meeting says of the reader’s answers in %s', (locale) => {
    const over = meeting(5, { allows_recording: true, ended_at: '2026-12-16T10:00:00Z' });
    const transcript: MeetingTranscript = {
        id: 9,
        meeting_id: 5,
        started_at: '2026-12-16T09:05:00Z',
        ended_at: '2026-12-16T09:47:12Z',
        state: 'ready',
        waiting_parts: 0,
        missing_parts: 0,
        speakers: [{ id: 1, name: 'Ada' }],
        deleted_at: '2027-12-16T09:47:12Z',
        can_manage: true,
    };
    const button = (key: MessageKey) => screen.getByRole('button', { name: text(locale, key) });
    const page = (change: Partial<MeetingPresent>, more: Partial<PageProps<'vendor/meetings/Show'>> = {}) =>
        ({
            ...showProps(change),
            recordings: [],
            transcripts: [],
            can_transcribe: true,
            ...more,
        }) as PageProps<'vendor/meetings/Show'>;
    // A guest reads some of them in another wording.
    const shown = (key: MessageKey) =>
        [text(locale, key), guestText(locale, key)].some((said) => screen.queryAllByText(said).length > 0);
    const said = () =>
        (
            [
                'meetings.show.recording',
                'meetings.recording.question',
                'meetings.recording.given',
                'meetings.recording.declined',
                'meetings.recording.withdrawn',
                'meetings.recording.unanswered',
                'meetings.transcript.question',
                'meetings.transcript.given',
                'meetings.transcript.declined',
                'meetings.transcript.withdrawn',
                'meetings.transcript.unanswered',
                'meetings.transcript.title',
                'meetings.kept.title',
                'meetings.loading',
            ] as const
        ).filter(shown);

    it('asks ahead before the end, about the transcript only where the application writes down', () => {
        inLocale(locale);
        const { rerender } = render(<Show {...page({})} />);
        expect(said()).toEqual([
            'meetings.show.recording',
            'meetings.recording.question',
            'meetings.transcript.question',
        ]);

        rerender(<Show {...page({}, { can_transcribe: false })} />);
        expect(said()).toEqual(['meetings.show.recording', 'meetings.recording.question']);
    });

    it.each(['call', 'instant'] as const)('asks in a %s only once it is recorded', (kind) => {
        inLocale(locale);
        const conversation = meeting(5, { kind, allows_recording: true });
        const { rerender } = render(<Show {...page({ meeting: conversation })} />);
        expect(said()).toEqual([]);

        rerender(<Show {...page({ meeting: conversation, asked_recording: true })} />);
        expect(said()).toEqual(['meetings.show.recording', 'meetings.recording.question']);
    });

    it('says nothing after the end of what nobody asked, and leaves out the sections then empty', () => {
        inLocale(locale);
        render(<Show {...page({ meeting: over })} />);

        expect(said()).toEqual([]);
    });

    it('says nothing of a transcript after a recording of the sound alone', () => {
        inLocale(locale);
        render(<Show {...page({ meeting: over, recording_answer: 'given', asked_recording: true })} />);

        expect(said()).toEqual(['meetings.show.recording', 'meetings.recording.given']);
        expect(button('meetings.recording.withdraw')).toBeTruthy();
    });

    it.each([
        [{ asked_recording: true }, ['meetings.show.recording', 'meetings.recording.unanswered']],
        [{ asked_transcript: true }, ['meetings.show.recording', 'meetings.transcript.unanswered']],
        [
            { asked_recording: true, asked_transcript: true },
            ['meetings.show.recording', 'meetings.recording.unanswered', 'meetings.transcript.unanswered'],
        ],
    ])('says what was asked in the room and left open: %o', (asked, expected) => {
        inLocale(locale);
        render(<Show {...page({ meeting: over, ...asked })} />);

        expect(said()).toEqual(expected);
    });

    it.each(['given', 'declined', 'withdrawn'] as const)(
        'says what the reader answered ahead, %s, whether or not anything ran',
        (answer) => {
            inLocale(locale);
            render(<Show {...page({ meeting: over, recording_answer: answer, transcript_answer: answer })} />);

            expect(said()).toEqual([
                'meetings.show.recording',
                `meetings.recording.${answer}`,
                `meetings.transcript.${answer}`,
            ]);
        },
    );

    it('lists the transcripts the reader may read, even when nothing is said of an answer', () => {
        inLocale(locale);
        render(<Show {...page({ meeting: over }, { transcripts: [transcript] })} />);

        expect(said()).toEqual(['meetings.transcript.title']);
    });

    const recorded = {
        id: 3,
        state: 'ended',
        records: 'sound_and_transcript',
        started_by: ada,
        started_at: '2026-12-16T09:05:00Z',
        ended_at: '2026-12-16T09:47:12Z',
    } as MeetingPresent['recording'];
    const kept: MeetingKeptRecording = {
        id: 3,
        meeting_id: 5,
        started_at: '2026-12-16T09:05:00Z',
        ended_at: '2026-12-16T09:47:12Z',
        duration_ms: 2_532_000,
        state: 'ready',
        missing_parts: false,
        recorded: ['p:1'],
        deleted_at: '2027-01-15T09:47:12Z',
        can_manage: false,
    };

    it.each(['host', 'member'] as const)(
        'shows the lists of recordings and transcripts to a %s only with something in them',
        (role) => {
            inLocale(locale);
            const shows = (recording: MeetingPresent['recording'], lists: Partial<PageProps<'vendor/meetings/Show'>>) =>
                ({
                    ...page({}, lists),
                    present: recordable(role, { meeting: over, recording }),
                }) as PageProps<'vendor/meetings/Show'>;
            const { rerender } = render(<Show {...shows(null, { recordings: undefined, transcripts: undefined })} />);
            expect(said()).toEqual([]);

            rerender(<Show {...shows(recorded, { recordings: undefined, transcripts: undefined })} />);
            expect(said()).toEqual(['meetings.transcript.title', 'meetings.kept.title', 'meetings.loading']);

            rerender(<Show {...shows(recorded, { recordings: [], transcripts: [] })} />);
            expect(said()).toEqual([]);

            rerender(<Show {...shows(recorded, { recordings: [kept], transcripts: [] })} />);
            expect(said()).toEqual(['meetings.kept.title']);

            rerender(<Show {...shows(null, { recordings: [], transcripts: [transcript] })} />);
            expect(said()).toEqual(['meetings.transcript.title']);
        },
    );

    it.each(['decline', 'leave open'])(
        'says nothing to a guest after the room of a recording they did not agree to: %s',
        async (how) => {
            inLocale(locale);
            const own = { state_url: '/state?s', token_url: '/token?s', consents_url: '/consents?s' };
            serve((request) => {
                if (request.url === '/link') {
                    return { status: 201, body: { guest: { id: 7, name: 'Charles', state: 'admitted' }, ...own } };
                }
                return request.url === own.state_url
                    ? { status: 200, body: { state: 'ended' } }
                    : { status: 200, body: { ...joined, attendee: 'g:7' } };
            });
            render(
                <Guest
                    meeting={{ title: 'Review', allows_recording: true, can_transcribe: true }}
                    arrive_url="/link"
                    closed={null}
                    privacy_notice_url={null}
                />,
            );
            await userEvent.type(screen.getByLabelText(text(locale, 'meetings.lobby.name')), 'Charles');
            await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.consent_without_notice')));
            await userEvent.click(button('meetings.lobby.ask'));
            await connected();
            act(() => FakeRoom.last.record([], false, 'sound_and_transcript'));
            if (how === 'decline') {
                for (const group of screen.getAllByRole('group')) {
                    await userEvent.click(
                        within(group).getByRole('button', { name: text(locale, 'meetings.recording.decline') }),
                    );
                }
                expect(shown('meetings.recording.declined')).toBe(true);
            }

            await act(async () => FakeRoom.last.emit('disconnected', DisconnectReason.ROOM_DELETED));
            await screen.findByText(text(locale, 'meetings.lobby.ended'));

            expect(said()).toEqual([]);
        },
    );
});
