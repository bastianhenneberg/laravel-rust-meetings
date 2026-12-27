import { type ChatMember, type Meeting, type MeetingGuest, type MeetingGuestState } from '@/wayfinder/pages';

// The answers the pages read as JSON that no prop of a page carries, so `wayfinder:generate` doesn't write them. A
// test of the crate keeps their fields to what the routes send.

/** `POST /{meeting}/token` and a guest's token: the media server's address and a token for the room. */
export type MeetingJoined = { meeting_id: number; attendee: string; url: string; token: string; expires_at: string };

/** `POST /huddles`: the huddle that runs in the conversation, and whether it started now. */
export type MeetingStarted = { meeting: Meeting; is_new: boolean };

/** `POST /{meeting}/participants`: who was invited now. */
export type MeetingInvitedNow = { invited: ChatMember[] };

/** `POST /{meeting}/hang-up`: whether the call is over; it goes on where more than two take part. */
export type MeetingHungUp = { ended: boolean };

/** `POST /{meeting}/guest-link`: the signed link, and when it runs out. */
export type MeetingGuestLink = { url: string; expires_at: string };

/** A guest's arrival: where they stand, and their own signed addresses. */
export type MeetingArrived = { guest: MeetingGuest; state_url: string; token_url: string; consents_url: string };

/** Where a guest stands. */
export type MeetingStanding = { state: MeetingGuestState };
