import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import {
    type MeetingPresent,
    type MeetingTranscript,
    type MeetingTranscriptHit,
    type MeetingTranscriptLine,
    type PageProps,
} from '@/wayfinder/pages';

import Guest from '../pages/vendor/meetings/Guest';
import Room from '../pages/vendor/meetings/Room';
import Show from '../pages/vendor/meetings/Show';
import Transcripts from '../pages/vendor/meetings/Transcripts';
import { type MessageKey } from '../vendor/meetings/i18n';
import { asks, recordsIn } from '../vendor/meetings/recording';
import { clock } from '../vendor/meetings/transcripts';
import { FakeRoom } from './livekit';
import { ada, base, inLocale, meeting, people, peopleUrl, present, reloads, serve, text, toasts } from './meetings';

vi.mock('livekit-client', async () => (await import('./livekit')).livekit);

// What a recording writes down, as the people in it see it: the host's choice of what to keep, the question whether
// their words may be written down, and reading, searching, downloading and deleting the transcript afterwards.

const joined = { meeting_id: 5, attendee: 'p:1', url: 'wss://media.test', token: 'secret', expires_at: '' };

const written: MeetingTranscript = {
    id: 9,
    meeting_id: 5,
    started_at: '2026-12-16T09:05:00Z',
    ended_at: '2026-12-16T09:47:12Z',
    state: 'ready',
    waiting_parts: 0,
    missing_parts: 1,
    speakers: [
        { id: 1, name: 'Ada' },
        { id: 2, name: 'Grace' },
    ],
    deleted_at: '2027-12-16T09:47:12Z',
    can_manage: true,
};

const lines: MeetingTranscriptLine[] = [
    { id: 11, speaker_id: 1, start_ms: 1000, end_ms: 2000, text: 'Hallo zusammen' },
    { id: 12, speaker_id: 2, start_ms: 3_725_000, end_ms: 3_726_000, text: 'Guten Morgen' },
];

function recordable(role: 'host' | 'member', change: Partial<MeetingPresent> = {}) {
    return present(5, role, { meeting: meeting(5, { allows_recording: true }), ...change });
}

const roomProps = (change: Partial<MeetingPresent> = {}, canTranscribe = true) =>
    ({
        me: ada,
        present: recordable('host', change),
        people,
        abilities: ['record'],
        base,
        privacy_notice_url: null,
        chat: null,
        can_transcribe: canTranscribe,
    }) as PageProps<'vendor/meetings/Room'>;

const showProps = (transcripts: MeetingTranscript[] | undefined, change: Partial<MeetingPresent> = {}) =>
    ({
        me: ada,
        present: recordable('host', change),
        people,
        abilities: [],
        base,
        people_url: peopleUrl,
        privacy_notice_url: null,
        recordings: [],
        transcripts,
        can_transcribe: true,
    }) as PageProps<'vendor/meetings/Show'>;

async function connected() {
    await waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalled());
    await act(async () => undefined);
}

describe('what the room says it records', () => {
    it('reads what the recording keeps, and asks only about that', () => {
        expect(recordsIn(JSON.stringify({ recording: { attendees: [] } }))).toBe('sound');
        expect(recordsIn(JSON.stringify({ recording: { records: 'transcript' } }))).toBe('transcript');
        expect(recordsIn(JSON.stringify({ recording: null }))).toBeNull();
        expect(recordsIn('not json')).toBeNull();
        expect([asks('sound', 'recording'), asks('sound', 'transcript')]).toEqual([true, false]);
        expect([asks('transcript', 'recording'), asks('transcript', 'transcript')]).toEqual([false, true]);
        expect([asks('sound_and_transcript', 'transcript'), asks('sound_and_transcript', 'recording')]).toEqual([
            true,
            true,
        ]);
        expect([asks(null, 'recording'), asks(null, 'transcript')]).toEqual([false, false]);
    });

    it('writes the time of a line from the start of its recording', () => {
        expect([clock(0), clock(1999), clock(3_725_000)]).toEqual(['00:00:00', '00:00:01', '01:02:05']);
    });
});

describe.each(['de', 'en'])('a transcript in %s', (locale) => {
    const button = (key: MessageKey, inside: HTMLElement = document.body) =>
        within(inside).getByRole('button', { name: text(locale, key) });

    it('lets a host choose what to record, and records the sound alone where nothing writes down', async () => {
        inLocale(locale);
        const asked = serve((request) =>
            request.url.endsWith('/token') ? { status: 200, body: joined } : { status: 200, body: {} },
        );
        const { unmount } = render(<Room {...roomProps()} />);
        await connected();

        await userEvent.click(button('meetings.recording.start'));
        const dialog = screen.getByRole('dialog');
        expect(within(dialog).getByText(text(locale, 'meetings.recording.records.description'))).toBeTruthy();
        await userEvent.click(
            within(dialog).getByRole('button', {
                name: new RegExp(`^${text(locale, 'meetings.recording.records.transcript')}`),
            }),
        );

        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/recording`, data: { records: 'transcript' } });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.recording_started',
            replace: {},
        });
        unmount();

        render(<Room {...roomProps({}, false)} />);
        await connected();
        await userEvent.click(button('meetings.recording.start'));
        expect(screen.queryByRole('dialog')).toBeNull();
        expect(asked.at(-1)).toEqual({ method: 'post', url: `${base}/5/recording`, data: { records: 'sound' } });
    });

    it('asks in the room only about what is kept, and shows whose words are written down', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 200, body: joined }));
        render(<Room {...roomProps()} />);
        await connected();

        act(() => FakeRoom.last.record([], false, 'transcript', ['p:2']));

        expect(screen.getByText(text(locale, 'meetings.transcript.running'))).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.transcript.question'))).toBeTruthy();
        expect(screen.queryByText(text(locale, 'meetings.recording.question'))).toBeNull();
        await userEvent.click(button('meetings.room.people'));
        const panel = screen.getByRole('complementary', { name: text(locale, 'meetings.room.people') });
        expect(within(panel).getAllByText(text(locale, 'meetings.transcript.transcribed'))).toHaveLength(1);

        await userEvent.click(button('meetings.recording.agree'));
        expect(asked.at(-1)).toEqual({ method: 'put', url: `${base}/5/consents/transcript`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.transcript_given',
            replace: {},
        });

        act(() => FakeRoom.last.record([], false, 'sound_and_transcript', []));
        // Once in the notice, once on the open panel of the people.
        expect(screen.getAllByText(text(locale, 'meetings.transcript.running_both'))).toHaveLength(2);
        expect(screen.getByText(text(locale, 'meetings.recording.question'))).toBeTruthy();
    });

    it('lists a meeting’s transcripts, reads and searches one, and offers its text to download', async () => {
        inLocale(locale);
        const asked = serve((request) => ({
            status: 200,
            body: request.url.includes('?q=') ? lines.slice(1) : lines,
        }));
        render(<Show {...showProps([written])} />);
        const section = screen.getByRole('heading', { name: text(locale, 'meetings.transcript.title') }).parentElement
            ?.parentElement as HTMLElement;

        expect(within(section).getByText(text(locale, 'meetings.transcript.states.ready'))).toBeTruthy();
        expect(
            within(section).getByText(text(locale, 'meetings.transcript.speakers', { names: 'Ada, Grace' })),
        ).toBeTruthy();
        expect(within(section).getByText(text(locale, 'meetings.transcript.missing_one', { count: 1 }))).toBeTruthy();
        expect(
            within(section)
                .getByRole('link', { name: text(locale, 'meetings.kept.download') })
                .getAttribute('href'),
        ).toBe(`${base}/5/transcripts/9/text`);

        await userEvent.click(button('meetings.transcript.read', section));
        expect(asked.at(-1)).toEqual({ method: 'get', url: `${base}/5/transcripts/9`, data: undefined });
        expect(within(section).getByText('Hallo zusammen')).toBeTruthy();
        expect(within(section).getByText('01:02:05')).toBeTruthy();

        await userEvent.type(
            within(section).getByRole('searchbox', { name: text(locale, 'meetings.transcript.search_in') }),
            'Morgen',
        );
        await userEvent.click(button('meetings.transcript.search', section));
        expect(asked.at(-1)?.url).toBe(`${base}/5/transcripts/9?q=Morgen`);
        expect(within(section).queryByText('Hallo zusammen')).toBeNull();
        expect(within(section).getByText('Guten Morgen')).toBeTruthy();
    });

    it('lets a host delete a transcript once its recording stopped, after asking', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 204 }));
        const { rerender } = render(<Show {...showProps([written])} />);

        await userEvent.click(button('meetings.kept.delete'));
        const dialog = screen.getByRole('dialog');
        await userEvent.click(button('meetings.transcript.delete', dialog));

        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/transcripts/9`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.transcript_deleted',
            replace: {},
        });
        expect(reloads()).toHaveBeenCalledWith({ only: ['transcripts', 'present'] });

        rerender(<Show {...showProps([{ ...written, ended_at: null, state: 'writing', waiting_parts: 2 }])} />);
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.kept.delete') })).toBeNull();
        expect(screen.getByText(text(locale, 'meetings.transcript.waiting_other', { count: 2 }))).toBeTruthy();
        rerender(<Show {...showProps([{ ...written, can_manage: false }])} />);
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.kept.delete') })).toBeNull();
    });

    it('lets the reader withdraw their consent to the transcript on the meeting’s page', async () => {
        inLocale(locale);
        const asked = serve(() => ({ status: 204 }));
        render(<Show {...showProps([], { transcript_answer: 'given' })} />);

        expect(screen.getByText(text(locale, 'meetings.transcript.given'))).toBeTruthy();
        const withdraw = screen.getAllByRole('button', { name: text(locale, 'meetings.recording.withdraw') });
        await userEvent.click(withdraw[0]);

        expect(asked.at(-1)).toEqual({ method: 'delete', url: `${base}/5/consents/transcript`, data: undefined });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.transcript_withdrawn',
            replace: {},
        });
    });

    it('searches every transcript and leads to the meeting of each line', async () => {
        inLocale(locale);
        const hit: MeetingTranscriptHit = {
            line: lines[1],
            speaker: 'Grace',
            transcript_id: 9,
            meeting_id: 5,
            kind: 'scheduled',
            title: 'Review',
            started_at: '2026-12-16T09:05:00Z',
        };
        const props = {
            query: 'Morgen',
            hits: [hit],
            more: true,
            transcripts: [],
            meetings: [],
            base,
        } as PageProps<'vendor/meetings/Transcripts'>;
        render(<Transcripts {...props} />);

        expect(screen.getByRole('link', { name: 'Review' }).getAttribute('href')).toBe(`${base}/5`);
        expect(screen.getByText('Guten Morgen')).toBeTruthy();
        expect(screen.getByRole('link', { name: text(locale, 'meetings.transcript.more') }).getAttribute('href')).toBe(
            `${base}/transcripts?q=Morgen&before=12`,
        );
    });

    it('lists the transcripts without words, and says when there are none', () => {
        inLocale(locale);
        const props = {
            query: '',
            hits: [],
            more: false,
            transcripts: [written, { ...written, id: written.id + 1, meeting_id: 9 }],
            meetings: [
                { id: 5, title: 'Review', kind: 'scheduled' },
                { id: 9, title: null, kind: 'instant' },
            ],
            base,
        } as unknown as PageProps<'vendor/meetings/Transcripts'>;
        const { rerender } = render(<Transcripts {...props} />);

        expect(
            screen.getByRole('link', { name: text(locale, 'meetings.kept.meeting', { name: 'Review' }) }),
        ).toBeTruthy();
        expect(screen.getByRole('link', { name: text(locale, 'meetings.kinds.instant') })).toBeTruthy();
        rerender(<Transcripts {...props} transcripts={[]} />);
        expect(screen.getByText(text(locale, 'meetings.transcript.none'))).toBeTruthy();
    });

    it('asks a guest in the lobby whether their words may be written down, apart from the rest', async () => {
        inLocale(locale);
        const asked = serve(() => ({
            status: 201,
            body: {
                guest: { id: 7, name: 'Charles', state: 'waiting' },
                state_url: '/state',
                token_url: '/token',
                consents_url: '/consents',
            },
        }));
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
        await userEvent.click(screen.getByLabelText(text(locale, 'meetings.lobby.transcript')));
        await userEvent.click(screen.getByRole('button', { name: text(locale, 'meetings.lobby.ask') }));

        expect(asked[0].data).toEqual({ name: 'Charles', consent: true, recording: false, transcript: true });
    });
});
