import { http, router } from '@inertiajs/react';

import {
    type ChatMember,
    type Meeting,
    type MeetingRecording,
    type MeetingRecords,
    type MeetingSettings,
    type MeetingTranscript,
    type MeetingTranscriptLine,
} from '@/wayfinder/pages';

import {
    type MeetingArrived,
    type MeetingGuestLink,
    type MeetingHungUp,
    type MeetingInvitedNow,
    type MeetingJoined,
    type MeetingStanding,
    type MeetingStarted,
} from './answers';
import { type ToastKey } from './toasts';

// The meetings' requests from their pages: JSON to and from the meetings' routes through Inertia's HTTP client,
// which sends the session's XSRF token. A guest's requests go to the signed addresses the server handed them.

/** A request the server refused: its status and, for input that didn't pass, the message under each field. */
export class MeetingRefusal extends Error {
    constructor(
        readonly status: number,
        readonly errors: Record<string, string[]>,
        message: string,
    ) {
        super(message);
    }
}

type Method = 'get' | 'post' | 'put' | 'delete';

async function request<T>(method: Method, url: string, data?: unknown): Promise<T> {
    try {
        const response = await http.getClient().request({
            method,
            url,
            data,
            headers: { Accept: 'application/json' },
        });
        return (response.data ? JSON.parse(response.data) : null) as T;
    } catch (error) {
        throw refusal(error);
    }
}

function refusal(error: unknown): MeetingRefusal {
    const response = (error as { response?: { status: number; data: string } }).response;
    if (!response) {
        return new MeetingRefusal(0, {}, '');
    }
    let body: { message?: string; errors?: Record<string, string[]> } = {};
    try {
        body = JSON.parse(response.data);
    } catch {
        body = {};
    }
    return new MeetingRefusal(response.status, body.errors ?? {}, body.message ?? '');
}

/** `p:12` or `a:3`, as the routes and the room name a member. */
export function memberKey(member: ChatMember): string {
    return `${member.kind === 'person' ? 'p' : 'a'}:${member.id}`;
}

/** Shows a toast through the application's toaster, in the reader's language. */
export function toast(type: 'success' | 'error', key: ToastKey, replace: Record<string, string> = {}) {
    router.flash('toast', { type, message: key, replace });
}

export type NewMeetingInput = {
    title: string;
    starts_at?: string;
    ends_at?: string;
    members: string[];
    allows_guests: boolean;
    allows_recording: boolean;
};

/** What someone is asked whether it may be kept of them: the sound of their microphone, or their words written down. */
export type ConsentKind = 'recording' | 'transcript';

/** The routes of a signed-in account, under `base`, where the application mounted them. */
export function meetingsApi(base: string) {
    const of = (id: number) => `${base}/${id}`;
    return {
        base,
        meetingUrl: of,
        callsUrl: `${base}/calls`,
        roomUrl: (id: number) => `${of(id)}/room`,
        schedule: (input: NewMeetingInput) => request<Meeting>('post', base, input),
        huddle: (conversation: number) => request<MeetingStarted>('post', `${base}/huddles`, { conversation }),
        call: (member: ChatMember) => request<Meeting>('post', `${base}/calls`, { member: memberKey(member) }),
        settings: () => request<MeetingSettings>('get', `${base}/settings`),
        changeSettings: (settings: MeetingSettings) => request<null>('put', `${base}/settings`, settings),
        seeCalls: () => request<null>('post', `${base}/calls/seen`),
        token: (id: number) => request<MeetingJoined>('post', `${of(id)}/token`),
        answer: (id: number, answer: 'accept' | 'decline') => request<null>('put', `${of(id)}/answer`, { answer }),
        invite: (id: number, members: ChatMember[]) =>
            request<MeetingInvitedNow>('post', `${of(id)}/participants`, { members: members.map(memberKey) }),
        write: (id: number, body: string) => request<unknown>('post', `${of(id)}/messages`, { body }),
        remove: (id: number, member: ChatMember) =>
            request<null>('delete', `${of(id)}/participants/${memberKey(member)}`),
        hangUp: (id: number) => request<MeetingHungUp>('post', `${of(id)}/hang-up`),
        end: (id: number) => request<null>('post', `${of(id)}/end`),
        allowRecording: (id: number, allowed: boolean) =>
            request<null>(allowed ? 'put' : 'delete', `${of(id)}/recording/permission`),
        startRecording: (id: number, records: MeetingRecords) =>
            request<MeetingRecording>('post', `${of(id)}/recording`, { records }),
        stopRecording: (id: number) => request<null>('delete', `${of(id)}/recording`),
        consentTo: (id: number, kind: ConsentKind, given: boolean) =>
            request<null>(given ? 'put' : 'delete', `${of(id)}/consents/${kind}`),
        guestLink: (id: number, hours: number) =>
            request<MeetingGuestLink>('post', `${of(id)}/guest-link`, { valid_for_hours: hours }),
        admit: (id: number, guest: number) => request<null>('put', `${of(id)}/guests/${guest}/admission`),
        turnAway: (id: number, guest: number) => request<null>('delete', `${of(id)}/guests/${guest}/admission`),
        recordingsUrl: `${base}/recordings`,
        audioUrl: (id: number, recording: number) => `${of(id)}/recordings/${recording}/audio`,
        deleteRecording: (id: number, recording: number) =>
            request<null>('delete', `${of(id)}/recordings/${recording}`),
        withdrawOnRequest: (id: number, attendee: string) =>
            request<null>(
                'delete',
                attendee.startsWith('g:')
                    ? `${of(id)}/guests/${attendee.slice(2)}/consents/recording`
                    : `${of(id)}/participants/${attendee}/consents/recording`,
            ),
        transcriptsUrl: `${base}/transcripts`,
        transcripts: (id: number) => request<MeetingTranscript[]>('get', `${of(id)}/transcripts`),
        transcriptLines: (id: number, transcript: number, query = '') =>
            request<MeetingTranscriptLine[]>(
                'get',
                `${of(id)}/transcripts/${transcript}${query.trim() ? `?q=${encodeURIComponent(query.trim())}` : ''}`,
            ),
        transcriptTextUrl: (id: number, transcript: number) => `${of(id)}/transcripts/${transcript}/text`,
        deleteTranscript: (id: number, transcript: number) =>
            request<null>('delete', `${of(id)}/transcripts/${transcript}`),
    };
}

export type MeetingsApi = ReturnType<typeof meetingsApi>;

/** A guest's requests, at the signed addresses of the link and of their arrival. */
export const guestApi = {
    arrive: (url: string, name: string, consent: boolean, recording: boolean, transcript: boolean) =>
        request<MeetingArrived>('post', url, { name, consent, recording, transcript }),
    state: (url: string) => request<MeetingStanding>('get', url),
    token: (url: string) => request<MeetingJoined>('post', url),
    consentTo: (url: string, kind: ConsentKind, given: boolean) => request<null>('put', url, { kind, given }),
};
