import { http } from '@inertiajs/react';
import { type ReactNode, useEffect, useId, useState } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { type ChatMember, type ChatProfiled, type MeetingGuest, type MeetingPresent } from '@/wayfinder/pages';

import { type MeetingsApi, memberKey, toast } from './api';
import { type ToastKey } from './toasts';
import { useTranslation } from './i18n';
import { CloseIcon } from './icons';
import { RecordedBadge, TranscribedBadge } from './recording';
import { nameOf, useRefusalToast } from './shown';

/** People and agents the reader may invite whose names contain what they typed, from the meetings' own search. */
export function MemberPicker({
    label,
    peopleUrl,
    chosen,
    onChange,
    except = [],
}: {
    label?: string;
    peopleUrl: string;
    chosen: ChatProfiled[];
    onChange: (chosen: ChatProfiled[]) => void;
    except?: ChatMember[];
}) {
    const { t } = useTranslation();
    const id = useId();
    const [text, setText] = useState('');
    const [found, setFound] = useState<ChatProfiled[]>([]);
    const taken = new Set([...chosen.map((person) => person.member), ...except].map(memberKey));

    useEffect(() => {
        const asked = text.trim();
        if (asked === '') {
            setFound([]);
            return;
        }
        let current = true;
        const timer = setTimeout(() => {
            void http
                .getClient()
                .request({
                    method: 'get',
                    url: `${peopleUrl}?q=${encodeURIComponent(asked)}`,
                    headers: { Accept: 'application/json' },
                })
                .then((response) => {
                    if (current) {
                        setFound(JSON.parse(response.data) as ChatProfiled[]);
                    }
                })
                .catch(() => current && setFound([]));
        }, 200);
        return () => {
            current = false;
            clearTimeout(timer);
        };
    }, [text, peopleUrl]);

    const shown = found.filter((person) => !taken.has(memberKey(person.member)));

    return (
        <div className="grid gap-2">
            <label htmlFor={id} className="text-sm font-medium">
                {label ?? t('meetings.people.label')}
            </label>
            {chosen.length > 0 && (
                <ul className="flex flex-wrap gap-1">
                    {chosen.map((person) => (
                        <li key={memberKey(person.member)}>
                            <Badge variant="secondary" className="gap-1">
                                {person.name}
                                <button
                                    type="button"
                                    aria-label={t('meetings.people.remove', { name: person.name })}
                                    onClick={() => onChange(chosen.filter((other) => other !== person))}
                                >
                                    <CloseIcon />
                                </button>
                            </Badge>
                        </li>
                    ))}
                </ul>
            )}
            <Input
                id={id}
                type="search"
                autoComplete="off"
                placeholder={t('meetings.people.placeholder')}
                value={text}
                onChange={(event) => setText(event.target.value)}
            />
            {text.trim() !== '' && (
                <ul aria-label={t('meetings.people.placeholder')} className="grid gap-1">
                    {shown.length === 0 ? (
                        <li className="text-sm text-muted-foreground">{t('meetings.people.none')}</li>
                    ) : (
                        shown.map((person) => (
                            <li key={memberKey(person.member)}>
                                <Button
                                    type="button"
                                    variant="ghost"
                                    className="w-full justify-start"
                                    onClick={() => {
                                        onChange([...chosen, person]);
                                        setText('');
                                    }}
                                >
                                    {person.name}
                                    {person.member.kind === 'agent' && (
                                        <Badge variant="outline">{t('meetings.agent')}</Badge>
                                    )}
                                </Button>
                            </li>
                        ))
                    )}
                </ul>
            )}
        </div>
    );
}

/** A whole name with what is known of it: badges that don't fit beside it go below, and the buttons stay where they are. */
function NameAndBadges({ name, children }: { name: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1">
            <span className="min-w-0 flex-auto wrap-anywhere">{name}</span>
            {children}
        </div>
    );
}

/**
 * The participants of a meeting, who of them is `recorded` and whose words are `transcribed`, with a host's buttons to
 * take one out and to invite more. Given `onLeft`, the reader may leave a planned meeting that is not over once they
 * confirm: only a host invites them again. A host who is alone in it chooses to end it or to leave it open until its
 * planned end, without anyone in it.
 */
export function Participants({
    present,
    names,
    me,
    hosts,
    api,
    peopleUrl,
    recorded = [],
    transcribed = [],
    onChanged,
    onLeft,
}: {
    present: MeetingPresent;
    names: Record<string, ChatProfiled>;
    me: ChatMember;
    hosts: boolean;
    api: MeetingsApi;
    peopleUrl?: string;
    recorded?: string[];
    transcribed?: string[];
    onChanged: () => void;
    onLeft?: () => void;
}) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const [inviting, setInviting] = useState<ChatProfiled[]>([]);
    const [leaving, setLeaving] = useState(false);
    const id = present.meeting.id;
    const open = !present.meeting.ended_at;
    const mayLeave = open && onLeft !== undefined && present.meeting.kind === 'scheduled';
    const alone = present.participants.length === 1 && !present.guests?.some((guest) => guest.is_present);
    const mayEndAlone = hosts && alone;

    const invite = async () => {
        try {
            await api.invite(
                id,
                inviting.map((person) => person.member),
            );
            setInviting([]);
            toast('success', 'meetings.toasts.invited');
            onChanged();
        } catch (error) {
            refused(error);
        }
    };

    const remove = async (member: ChatMember) => {
        try {
            await api.remove(id, member);
            toast('success', 'meetings.toasts.removed');
            onChanged();
        } catch (error) {
            refused(error);
        }
    };

    const leave = async () => {
        setLeaving(false);
        try {
            await api.remove(id, me);
            toast('success', 'meetings.toasts.left');
            onLeft?.();
        } catch (error) {
            refused(error);
        }
    };

    const end = async () => {
        setLeaving(false);
        try {
            await api.end(id);
            toast('success', 'meetings.toasts.ended');
            onChanged();
        } catch (error) {
            refused(error);
        }
    };

    return (
        <div className="grid gap-4">
            <ul className="grid gap-2">
                {present.participants.map((participant) => {
                    const name = nameOf(t, participant.member, names);
                    const own = memberKey(participant.member) === memberKey(me);
                    return (
                        <li key={memberKey(participant.member)} className="flex flex-wrap items-center gap-2">
                            <NameAndBadges name={own ? `${name} (${t('meetings.you')})` : name}>
                                {participant.member.kind === 'agent' && (
                                    <Badge variant="outline">{t('meetings.agent')}</Badge>
                                )}
                                {participant.role === 'host' && (
                                    <Badge variant="secondary">{t('meetings.show.host')}</Badge>
                                )}
                                {participant.is_present && <Badge>{t('meetings.show.present')}</Badge>}
                                {recorded.includes(memberKey(participant.member)) && <RecordedBadge />}
                                {transcribed.includes(memberKey(participant.member)) && <TranscribedBadge />}
                            </NameAndBadges>
                            {open && hosts && !own && (
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="icon"
                                    aria-label={t('meetings.show.remove', { name })}
                                    onClick={() => void remove(participant.member)}
                                >
                                    <CloseIcon />
                                </Button>
                            )}
                            {mayLeave && own && (
                                <Button type="button" variant="outline" size="sm" onClick={() => setLeaving(true)}>
                                    {t('meetings.show.leave')}
                                </Button>
                            )}
                        </li>
                    );
                })}
            </ul>
            {open && hosts && peopleUrl && present.meeting.kind !== 'instant' && (
                <div className="grid gap-2">
                    <MemberPicker
                        peopleUrl={peopleUrl}
                        chosen={inviting}
                        onChange={setInviting}
                        except={present.participants.map((participant) => participant.member)}
                    />
                    <div>
                        <Button type="button" disabled={inviting.length === 0} onClick={() => void invite()}>
                            {t('meetings.show.invite')}
                        </Button>
                    </div>
                </div>
            )}
            <Dialog open={leaving} onOpenChange={setLeaving}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{t('meetings.show.leave')}</DialogTitle>
                        <DialogDescription>
                            {t(mayEndAlone ? 'meetings.show.leave_alone' : 'meetings.show.leave_confirm')}
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => setLeaving(false)}>
                            {t('meetings.cancel')}
                        </Button>
                        {mayEndAlone ? (
                            <>
                                <Button type="button" variant="outline" onClick={() => void leave()}>
                                    {t('meetings.show.leave_open')}
                                </Button>
                                <Button type="button" variant="destructive" onClick={() => void end()}>
                                    {t('meetings.show.end_meeting')}
                                </Button>
                            </>
                        ) : (
                            <Button type="button" variant="destructive" onClick={() => void leave()}>
                                {t('meetings.show.leave')}
                            </Button>
                        )}
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </div>
    );
}

/** A meeting's guests for a host: who waits, with buttons to let them in or turn them away. */
export function Guests({
    meetingId,
    guests,
    api,
    recorded = [],
    transcribed = [],
    onChanged,
}: {
    meetingId: number;
    guests: MeetingGuest[];
    api: MeetingsApi;
    recorded?: string[];
    transcribed?: string[];
    onChanged: () => void;
}) {
    const { t } = useTranslation();
    const refused = useRefusalToast();

    const answer = async (guest: MeetingGuest, admitted: boolean, told: ToastKey) => {
        try {
            await (admitted ? api.admit(meetingId, guest.id) : api.turnAway(meetingId, guest.id));
            toast('success', told);
            onChanged();
        } catch (error) {
            refused(error);
        }
    };

    if (guests.length === 0) {
        return <p className="text-sm text-muted-foreground">{t('meetings.show.no_guests')}</p>;
    }
    return (
        <ul className="grid gap-2">
            {guests.map((guest) => (
                <li key={guest.id} className="flex flex-wrap items-center gap-2">
                    <NameAndBadges name={guest.name}>
                        <Badge variant={guest.state === 'waiting' ? 'default' : 'outline'}>
                            {t(
                                guest.state === 'turned_away' && guest.joined_at !== null
                                    ? 'meetings.guests.taken_out'
                                    : `meetings.guests.${guest.state}`,
                            )}
                        </Badge>
                        {recorded.includes(`g:${guest.id}`) && <RecordedBadge />}
                        {transcribed.includes(`g:${guest.id}`) && <TranscribedBadge />}
                    </NameAndBadges>
                    {guest.state === 'waiting' && (
                        <div className="flex w-full gap-2">
                            <Button
                                type="button"
                                size="sm"
                                aria-label={t('meetings.guests.admit', { name: guest.name })}
                                onClick={() => void answer(guest, true, 'meetings.toasts.admitted')}
                            >
                                {t('meetings.guests.let_in')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                aria-label={t('meetings.guests.turn_away', { name: guest.name })}
                                onClick={() => void answer(guest, false, 'meetings.toasts.turned_away')}
                            >
                                {t('meetings.guests.send_away')}
                            </Button>
                        </div>
                    )}
                    {guest.state === 'admitted' && (
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            aria-label={t('meetings.show.remove', { name: guest.name })}
                            onClick={() => void answer(guest, false, 'meetings.toasts.removed')}
                        >
                            <CloseIcon />
                        </Button>
                    )}
                </li>
            ))}
        </ul>
    );
}
