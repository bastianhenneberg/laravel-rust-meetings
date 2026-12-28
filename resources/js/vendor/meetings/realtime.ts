import { useEcho } from '@laravel/echo-react';
import { useEffect, useRef } from 'react';

import {
    type ChatMember,
    type ChatProfiled,
    type Meeting,
    type MeetingCallState,
    type MeetingGuest,
} from '@/wayfinder/pages';

// What a reader's page hears of their meetings, on their own channel. The application configures Echo once for all
// its pages; the names start with a dot, so they are heard as the server broadcasts them, whatever namespace the
// application gives Echo.

export type MeetingEvents = {
    MeetingCreated: { meeting: Meeting; by: ChatMember; by_profile: ChatProfiled | null };
    Invited: { meeting: Meeting; by: ChatMember };
    ParticipantRemoved: { meeting_id: number; member: ChatMember; by: ChatMember };
    CallAnswered: { meeting_id: number; callee: ChatMember; state: MeetingCallState };
    ChatOpened: { meeting_id: number; conversation_id: number; by: ChatMember };
    MeetingEnded: { meeting_id: number; by: ChatMember | null };
    GuestWaiting: { meeting_id: number; guest: MeetingGuest };
    GuestAnswered: { meeting_id: number; guest_id: number; admitted: boolean; by: ChatMember };
    ConsentChanged: { meeting_id: number; attendee: string; kind: string; given: boolean };
    RecordingAllowed: { meeting_id: number; allowed: boolean; by: ChatMember };
    RecordingStarted: { meeting_id: number; recording_id: number; by: ChatMember };
    RecordingEnded: { meeting_id: number; recording_id: number; by: ChatMember | null };
    RecordingUnavailable: { meeting_id: number };
    RecordingResumed: { meeting_id: number };
    TranscriptReady: { meeting_id: number; title: string | null; transcript_id: number; missing_parts: number };
    MissedCallsSeen: { member: ChatMember };
};

export type MeetingEvent = {
    [Name in keyof MeetingEvents]: { name: Name; payload: MeetingEvents[Name] };
}[keyof MeetingEvents];

function useEvent<Name extends keyof MeetingEvents>(
    channel: string,
    name: Name,
    heard: { current: (event: MeetingEvent) => void },
) {
    useEcho<MeetingEvents[Name]>(channel, `.${name}`, (payload) => heard.current({ name, payload } as MeetingEvent), [
        channel,
    ]);
}

/** Hands each event of `me`'s own channel to `on`. */
export function useMeetingEvents(me: ChatMember, on: (event: MeetingEvent) => void) {
    const heard = useRef(on);
    useEffect(() => {
        heard.current = on;
    });
    const channel = `meetings.members.${me.kind}.${me.id}`;

    useEvent(channel, 'MeetingCreated', heard);
    useEvent(channel, 'Invited', heard);
    useEvent(channel, 'ParticipantRemoved', heard);
    useEvent(channel, 'CallAnswered', heard);
    useEvent(channel, 'ChatOpened', heard);
    useEvent(channel, 'MeetingEnded', heard);
    useEvent(channel, 'GuestWaiting', heard);
    useEvent(channel, 'GuestAnswered', heard);
    useEvent(channel, 'ConsentChanged', heard);
    useEvent(channel, 'RecordingAllowed', heard);
    useEvent(channel, 'RecordingStarted', heard);
    useEvent(channel, 'RecordingEnded', heard);
    useEvent(channel, 'RecordingUnavailable', heard);
    useEvent(channel, 'RecordingResumed', heard);
    useEvent(channel, 'TranscriptReady', heard);
    useEvent(channel, 'MissedCallsSeen', heard);
}

/** The id of the meeting an event is about, unless it is about none. */
export function meetingOf({ payload }: MeetingEvent): number | undefined {
    if ('meeting' in payload) {
        return payload.meeting.id;
    }
    return 'meeting_id' in payload ? payload.meeting_id : undefined;
}
