import { type ChatMember, type ChatProfiled, type Meeting } from '@/wayfinder/pages';

import { MeetingRefusal, memberKey, toast } from './api';
import { errorText, type Translate, useTranslation } from './i18n';

/** The people a page names, by their key such as `p:12`. */
export function byKey(people: ChatProfiled[]): Record<string, ChatProfiled> {
    return Object.fromEntries(people.map((person) => [memberKey(person.member), person]));
}

/** What a meeting is called: its title, or for a call or a huddle, after who started it. */
export function meetingName(t: Translate, meeting: Meeting, names: Record<string, ChatProfiled>): string {
    if (meeting.title) {
        return meeting.title;
    }
    const name = nameOf(t, meeting.created_by, names);
    return meeting.kind === 'call' ? t('meetings.untitled_call', { name }) : t('meetings.untitled_huddle', { name });
}

/** The heading above what is kept of the meeting `id`: its title, or for a call or a huddle, what it was. */
export function keptHeading(t: Translate, id: number, meetings: Pick<Meeting, 'id' | 'title' | 'kind'>[]): string {
    const meeting = meetings.find((each) => each.id === id);
    if (meeting && !meeting.title) {
        return t(`meetings.kinds.${meeting.kind}`);
    }
    return t('meetings.kept.meeting', { name: meeting?.title ?? `#${id}` });
}

/** A member's name as the application shows it. */
export function nameOf(t: Translate, member: ChatMember, names: Record<string, ChatProfiled>): string {
    return names[memberKey(member)]?.name ?? t('meetings.someone');
}

/** When a meeting is planned, in the reader's language and time zone. */
export function plannedTime(t: Translate, locale: string, meeting: Meeting): string {
    if (!meeting.starts_at) {
        return t('meetings.when.none');
    }
    const shown = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' });
    const start = shown.format(new Date(meeting.starts_at));
    if (!meeting.ends_at) {
        return t('meetings.when.from', { start });
    }
    const sameDay = new Date(meeting.starts_at).toDateString() === new Date(meeting.ends_at).toDateString();
    const end = (sameDay ? new Intl.DateTimeFormat(locale, { timeStyle: 'short' }) : shown).format(
        new Date(meeting.ends_at),
    );
    return t('meetings.when.range', { start, end });
}

/** When a call or a huddle took place: when it started, or was placed, in the reader's language and time zone. */
export function heldTime(locale: string, meeting: Meeting): string {
    return shownTime(locale, meeting.started_at ?? meeting.created_at);
}

/** The day and time `at`, in the reader's language and time zone. */
export function shownTime(locale: string, at: string): string {
    return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(at));
}

/** Says in a toast why a request of the page failed. */
export function useRefusalToast() {
    const { t } = useTranslation();
    return (error: unknown) => {
        const refusal = error instanceof MeetingRefusal ? error : new MeetingRefusal(0, {}, '');
        toast('error', 'meetings.toasts.refused', { reason: errorText(t, refusal) });
    };
}
