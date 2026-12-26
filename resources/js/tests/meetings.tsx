import { http, router, usePage } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import { act } from '@testing-library/react';
import { vi } from 'vite-plus/test';

import {
    type ChatMember,
    type ChatProfiled,
    type Meeting,
    type MeetingParticipant,
    type MeetingPresent,
} from '@/wayfinder/pages';

import { type MessageKey, messages, messagesForGuests } from '../vendor/meetings/i18n';
import { type MeetingEvents } from '../vendor/meetings/realtime';

export const ada: ChatMember = { kind: 'person', id: 1 };
export const grace: ChatMember = { kind: 'person', id: 2 };
export const assistant: ChatMember = { kind: 'agent', id: 1 };

export const people: ChatProfiled[] = [
    { member: ada, name: 'Ada Lovelace', avatar_url: null },
    { member: grace, name: 'Grace Hopper', avatar_url: null },
];

export const base = '/meetings';
export const peopleUrl = '/chat/people';

/** A scheduled meeting of Ada's, `id`, as the server sends it. */
export function meeting(id: number, change: Partial<Meeting> = {}): Meeting {
    return {
        id,
        kind: 'scheduled',
        title: 'Sprint review',
        conversation_id: 40 + id,
        context: null,
        starts_at: '2026-12-16T09:00:00Z',
        ends_at: '2026-12-16T10:00:00Z',
        started_at: null,
        ended_at: null,
        allows_guests: true,
        allows_recording: false,
        created_by: ada,
        created_at: '2026-12-15T09:00:00Z',
        ...change,
    };
}

export function participant(member: ChatMember, role: 'host' | 'member'): MeetingParticipant {
    return {
        member,
        role,
        call_state: null,
        invited_at: '2026-12-15T09:00:00Z',
        joined_at: null,
        left_at: null,
        is_present: false,
    };
}

/** The meeting `id` as `role` sees it: a host with its guests, a member without. */
export function present(id: number, role: 'host' | 'member', change: Partial<MeetingPresent> = {}): MeetingPresent {
    return {
        meeting: meeting(id),
        role,
        participants: [participant(ada, 'host'), participant(grace, 'member')],
        guests: role === 'host' ? [] : null,
        consents: [],
        recording_answer: null,
        transcript_answer: null,
        asked_recording: false,
        asked_transcript: false,
        recording: null,
        ...change,
    };
}

/** Hands a page `props` in `locale`, as Inertia would. */
export function inLocale(locale: string, props: object = {}) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, ...props } } as unknown as ReturnType<typeof usePage>);
}

export function text(locale: string, key: MessageKey, replace: Record<string, string | number> = {}): string {
    return messages[locale][key].replace(/:(\w+)/g, (placeholder, name: string) =>
        Object.hasOwn(replace, name) ? String(replace[name]) : placeholder,
    );
}

/** The same, as a guest reads it. */
export function guestText(locale: string, key: MessageKey): string {
    return messagesForGuests[locale]?.[key] ?? text(locale, key);
}

type Asked = { method: string; url: string; data?: unknown };

/** Answers the page's requests with `answer`, and keeps what was asked. */
export function serve(answer: (asked: Asked) => { status: number; body?: unknown } = () => ({ status: 204 })) {
    const asked: Asked[] = [];
    vi.spyOn(http, 'getClient').mockReturnValue({
        request: vi.fn(async (request: Asked) => {
            asked.push({ method: request.method, url: request.url, data: request.data });
            const { status, body } = answer(request);
            const data = body === undefined ? '' : JSON.stringify(body);
            if (status >= 400) {
                throw { response: { status, data } };
            }
            return { status, data, headers: {} };
        }),
    } as unknown as ReturnType<typeof http.getClient>);
    return asked;
}

/** Plays the server's part on the reader's channel: hands `payload` to the page's listener for `name`. */
export async function hear<Name extends keyof MeetingEvents>(name: Name, payload: MeetingEvents[Name]) {
    const calls = vi.mocked(useEcho).mock.calls.filter(([, event]) => event === `.${name}`);
    const listener = calls.at(-1)?.[2] as ((payload: MeetingEvents[Name]) => void) | undefined;
    if (!listener) {
        throw new Error(`nobody listens to ${name}`);
    }
    await act(async () => listener(payload));
}

/** The router's visits, reloads and toasts the page asked for, as `setup.ts` keeps them from the real router. */
export const visits = () => vi.spyOn(router, 'visit');
export const reloads = () => vi.spyOn(router, 'reload');
export const toasts = () => vi.spyOn(router, 'flash');

/** Lets the browser share a screen, as a desktop browser can, until the returned function takes it back. */
export function sharingScreens(): () => void {
    const before = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');
    Object.defineProperty(navigator, 'mediaDevices', { value: { getDisplayMedia: vi.fn() }, configurable: true });
    return () => {
        if (before) {
            Object.defineProperty(navigator, 'mediaDevices', before);
        } else {
            Reflect.deleteProperty(navigator, 'mediaDevices');
        }
    };
}
