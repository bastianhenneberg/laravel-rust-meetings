import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type MeetingKeptRecording, type MeetingPresent, type PageProps } from '@/wayfinder/pages';

import Recordings from '../pages/vendor/meetings/Recordings';
import Room from '../pages/vendor/meetings/Room';
import Show from '../pages/vendor/meetings/Show';
import { type MessageKey } from '../vendor/meetings/i18n';
import { duration } from '../vendor/meetings/kept';
import { FakeRoom } from './livekit';
import {
    ada,
    base,
    hear,
    inLocale,
    meeting,
    people,
    peopleUrl,
    present,
    reloads,
    serve,
    text,
    toasts,
} from './meetings';

vi.mock('livekit-client', async () => (await import('./livekit')).livekit);

// What a meeting keeps of its recordings, as the people who may listen to them see it, and the room's word when the
// recording is interrupted.

const ready: MeetingKeptRecording = {
    id: 3,
    meeting_id: 5,
    started_at: '2026-12-16T09:05:00Z',
    ended_at: '2026-12-16T09:47:12Z',
    duration_ms: 2_532_000,
    state: 'ready',
    missing_parts: false,
    recorded: ['p:1', 'p:2', 'g:7'],
    deleted_at: '2027-01-15T09:47:12Z',
    can_manage: true,
};

function showProps(recordings: MeetingKeptRecording[] | undefined, role: 'host' | 'member' = 'host') {
    const change: Partial<MeetingPresent> = {
        meeting: meeting(5, { allows_recording: true }),
        recording: {
            id: 3,
            state: 'ended',
            records: 'sound',
            started_by: ada,
            started_at: '2026-12-16T09:05:00Z',
            ended_at: '2026-12-16T09:47:12Z',
        } as MeetingPresent['recording'],
        guests:
            role === 'host'
                ? [
                      {
                          id: 7,
                          name: 'Linus',
                          state: 'admitted' as const,
                          consent_at: '2026-12-16T09:00:00Z',
                          arrived_at: '2026-12-16T09:00:00Z',
                          joined_at: '2026-12-16T09:01:00Z',
                          is_present: false,
                      },
                  ]
                : null,
    };
    return {
        me: ada,
        present: present(5, role, change),
        people,
        abilities: [],
        base,
        people_url: peopleUrl,
        privacy_notice_url: null,
        recordings,
    } as unknown as PageProps<'vendor/meetings/Show'>;
}

describe.each(['de', 'en'])('the recordings of a meeting in %s', (locale) => {
    const button = (key: MessageKey, within_: HTMLElement = document.body) =>
        within(within_).getByRole('button', { name: text(locale, key) });

    it('lets who was there listen, says whose sound it keeps and when it goes, and offers a host the rest', () => {
        inLocale(locale);
        render(<Show {...showProps([ready])} />);

        const when = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(
            new Date(ready.started_at),
        );
        const player = screen.getByLabelText(text(locale, 'meetings.kept.listen', { when }));
        expect(player.tagName).toBe('AUDIO');
        expect(player.getAttribute('src')).toBe('/meetings/5/recordings/3/audio');
        expect(player.getAttribute('preload')).toBe('none');
        // Not a grid item itself: Firefox would give its row the height of a video, an empty strip beside the player.
        expect(player.parentElement?.tagName).toBe('DIV');
        expect(player.parentElement?.childElementCount).toBe(1);
        expect(player.closest('li')).not.toBe(player.parentElement);
        expect(screen.getByText('42:12', { exact: false })).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.kept.states.ready'))).toBeTruthy();
        expect(
            screen.getByText(text(locale, 'meetings.kept.recorded', { names: 'Ada Lovelace, Grace Hopper, Linus' })),
        ).toBeTruthy();
        const day = new Intl.DateTimeFormat(locale, { dateStyle: 'long' }).format(new Date(ready.deleted_at!));
        expect(screen.getByText(text(locale, 'meetings.kept.deleted_at', { date: day }))).toBeTruthy();
        expect(screen.getByRole('link', { name: text(locale, 'meetings.kept.download') }).getAttribute('href')).toBe(
            '/meetings/5/recordings/3/audio?download=1',
        );
        expect(button('meetings.kept.delete')).toBeTruthy();
    });

    it('offers a member who may only listen nothing else', () => {
        inLocale(locale);
        render(<Show {...showProps([{ ...ready, can_manage: false }], 'member')} />);

        expect(screen.getByRole('heading', { name: text(locale, 'meetings.kept.title') })).toBeTruthy();
        expect(screen.queryByRole('link', { name: text(locale, 'meetings.kept.download') })).toBeNull();
        expect(screen.queryByRole('button', { name: text(locale, 'meetings.kept.delete') })).toBeNull();
        expect(screen.queryByText(text(locale, 'meetings.kept.withdraw_for'), { exact: false })).toBeNull();
    });

    it('says what is still running, being processed, kept of nobody, or lost in part, and waits for the list', () => {
        inLocale(locale);
        const { rerender } = render(<Show {...showProps(undefined)} />);
        expect(screen.getAllByText(text(locale, 'meetings.loading'))).not.toHaveLength(0);

        rerender(<Show {...showProps([])} />);
        expect(screen.queryByRole('heading', { name: text(locale, 'meetings.kept.title') })).toBeNull();

        rerender(
            <Show
                {...showProps([
                    { ...ready, id: 6, state: 'recording', duration_ms: null, ended_at: null, deleted_at: null },
                    { ...ready, id: 5, state: 'processing', duration_ms: null, missing_parts: true },
                    { ...ready, id: 4, state: 'empty', duration_ms: null, recorded: [] },
                ])}
            />,
        );
        expect(screen.getByText(text(locale, 'meetings.kept.states.recording'))).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.kept.states.processing'))).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.kept.missing_parts'))).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.kept.empty'))).toBeTruthy();
        expect(screen.queryByRole('link', { name: text(locale, 'meetings.kept.download') })).toBeNull();
        expect(screen.getAllByRole('button', { name: text(locale, 'meetings.kept.delete') })).toHaveLength(2);
        expect(document.querySelector('audio')).toBeNull();
    });

    it('deletes a recording once the host confirms it', async () => {
        inLocale(locale);
        const asked = serve();
        render(<Show {...showProps([ready])} />);

        await userEvent.click(button('meetings.kept.delete'));
        const dialog = screen.getByRole('dialog', { name: text(locale, 'meetings.kept.delete_title') });
        expect(asked).toEqual([]);
        await userEvent.click(button('meetings.kept.delete_title', dialog));

        expect(asked).toEqual([{ method: 'delete', url: '/meetings/5/recordings/3', data: undefined }]);
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.recording_deleted',
            replace: {},
        });
        expect(reloads()).toHaveBeenCalledWith({ only: ['recordings', 'present'] });
    });

    it('deletes what was recorded of a person or a guest on their request', async () => {
        inLocale(locale);
        const asked = serve();
        render(<Show {...showProps([ready])} />);

        for (const [name, url] of [
            ['Grace Hopper', '/meetings/5/participants/p:2/consents/recording'],
            ['Linus', '/meetings/5/guests/7/consents/recording'],
        ]) {
            await userEvent.click(
                screen.getByRole('button', { name: text(locale, 'meetings.kept.withdraw_for_label', { name }) }),
            );
            const dialog = screen.getByRole('dialog');
            expect(within(dialog).getByText(text(locale, 'meetings.kept.withdraw_for_confirm', { name }))).toBeTruthy();
            await userEvent.click(button('meetings.kept.withdraw_for', dialog));
            expect(asked.at(-1)).toEqual({ method: 'delete', url, data: undefined });
        }
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.withdrawn_on_request',
            replace: {},
        });
    });

    it('says why the server refused, in the reader’s language', async () => {
        inLocale(locale);
        serve(() => ({ status: 409, body: { message: 'Stop the recording before you delete it.' } }));
        render(<Show {...showProps([ready])} />);

        await userEvent.click(button('meetings.kept.delete'));
        await userEvent.click(button('meetings.kept.delete_title', screen.getByRole('dialog')));

        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'error',
            message: 'meetings.toasts.refused',
            replace: { reason: text(locale, 'meetings.errors.recording_running') },
        });
        expect(reloads()).not.toHaveBeenCalled();
    });

    it('says in the room when the recording is interrupted, and when it goes on', async () => {
        inLocale(locale);
        serve(() => ({
            status: 200,
            body: { meeting_id: 5, attendee: 'p:1', url: 'wss://media.test', token: 'secret', expires_at: '' },
        }));
        render(
            <Room
                {...({
                    ...showProps([]),
                    abilities: ['record'],
                    chat: null,
                } as unknown as PageProps<'vendor/meetings/Room'>)}
            />,
        );
        await waitFor(() => expect(FakeRoom.last?.connect).toHaveBeenCalled());

        act(() => FakeRoom.last.record(['p:1'], true));
        const says = screen.getByText(text(locale, 'meetings.recording.interrupted'));
        expect(says.closest('[aria-live]')?.getAttribute('aria-live')).toBe('polite');

        act(() => FakeRoom.last.record(['p:1']));
        expect(screen.queryByText(text(locale, 'meetings.recording.interrupted'))).toBeNull();
        expect(screen.getByText(text(locale, 'meetings.recording.running'))).toBeTruthy();

        await hear('RecordingResumed', { meeting_id: 5 });
        expect(toasts()).toHaveBeenCalledWith('toast', {
            type: 'success',
            message: 'meetings.toasts.recording_resumed',
            replace: {},
        });
    });

    it('lists every meeting’s recordings for who manages them, with the way to older ones', () => {
        inLocale(locale);
        render(
            <Recordings
                recordings={[ready, { ...ready, id: 2, meeting_id: 9, recorded: ['p:1'] }]}
                meetings={[
                    { id: 5, title: 'Review', kind: 'scheduled' },
                    { id: 9, title: null, kind: 'call' },
                ]}
                people={people}
                more
                base={base}
            />,
        );

        expect(screen.getByRole('heading', { name: text(locale, 'meetings.kept.all') })).toBeTruthy();
        expect(screen.getByText(text(locale, 'meetings.kept.meeting', { name: 'Review' }))).toBeTruthy();
        expect(
            screen.getByText(text(locale, 'meetings.kept.meeting', { name: text(locale, 'meetings.kinds.call') })),
        ).toBeTruthy();
        expect(
            screen
                .getAllByRole('link', { name: text(locale, 'meetings.kept.download') })
                .map((link) => link.getAttribute('href')),
        ).toEqual(['/meetings/5/recordings/3/audio?download=1', '/meetings/9/recordings/2/audio?download=1']);
        expect(screen.queryByText(text(locale, 'meetings.kept.withdraw_for'), { exact: false })).toBeNull();
        expect(screen.getByRole('link', { name: text(locale, 'meetings.kept.older') }).getAttribute('href')).toBe(
            '/meetings/recordings?before=2',
        );
    });
});

describe('a length', () => {
    it('reads as a player shows it', () => {
        expect(duration(59_400)).toBe('0:59');
        expect(duration(2_532_000)).toBe('42:12');
        expect(duration(3_723_000)).toBe('1:02:03');
    });
});
