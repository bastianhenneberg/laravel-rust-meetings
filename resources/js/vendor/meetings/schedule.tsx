import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { type ChatProfiled } from '@/wayfinder/pages';

import { MeetingRefusal, type MeetingsApi, memberKey, toast } from './api';
import { errorText, useTranslation } from './i18n';
import { MemberPicker } from './people';
import { useRefusalToast } from './shown';

/** `datetime-local` wants the reader's own time without a zone; the server takes an instant. */
function instant(local: string): string | undefined {
    return local ? new Date(local).toISOString() : undefined;
}

/** `moment` in the reader's own time to the minute, as `datetime-local` shows it. */
function local(moment: Date): string {
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${moment.getFullYear()}-${pad(moment.getMonth() + 1)}-${pad(moment.getDate())}T${pad(moment.getHours())}:${pad(moment.getMinutes())}`;
}

// The server's limits, MAX_MONTHS_AHEAD and MAX_MEETING_HOURS: the pickers offer nothing beyond them, and a time typed
// beyond them gets the server's message at its field.
const MONTHS_AHEAD = 12;
const MEETING_HOURS = 24;

/** The latest start the server takes: twelve calendar months from now, in UTC as the server counts them. */
function latestStart(): string {
    const latest = new Date();
    latest.setUTCMonth(latest.getUTCMonth() + MONTHS_AHEAD);
    return local(latest);
}

/** The latest end the server takes after `startsAt`: twenty-four hours, also on a day the clocks change. */
function latestEnd(startsAt: string): string | undefined {
    return startsAt ? local(new Date(new Date(startsAt).getTime() + MEETING_HOURS * 60 * 60 * 1000)) : undefined;
}

/** The dialog that schedules a meeting the reader hosts, then opens it. */
export function ScheduleMeeting({
    api,
    peopleUrl,
    mayInviteGuests,
    mayRecord,
    open,
    onOpenChange,
}: {
    api: MeetingsApi;
    peopleUrl: string;
    mayInviteGuests: boolean;
    mayRecord: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const [title, setTitle] = useState('');
    const [startsAt, setStartsAt] = useState('');
    const [endsAt, setEndsAt] = useState('');
    const [members, setMembers] = useState<ChatProfiled[]>([]);
    const [allowsGuests, setAllowsGuests] = useState(false);
    const [allowsRecording, setAllowsRecording] = useState(false);
    const [errors, setErrors] = useState<Record<string, string[]>>({});
    const [sending, setSending] = useState(false);

    const submit = async (event: FormEvent) => {
        event.preventDefault();
        setSending(true);
        try {
            const meeting = await api.schedule({
                title,
                starts_at: instant(startsAt),
                ends_at: instant(endsAt),
                members: members.map((person) => memberKey(person.member)),
                allows_guests: allowsGuests,
                allows_recording: allowsRecording,
            });
            toast('success', 'meetings.toasts.scheduled');
            onOpenChange(false);
            router.visit(api.meetingUrl(meeting.id));
        } catch (error) {
            if (error instanceof MeetingRefusal && error.status === 422) {
                setErrors(error.errors);
            } else {
                refused(error);
            }
        } finally {
            setSending(false);
        }
    };

    const error = (field: string) => {
        const first = errors[field]?.[0];
        return first ? errorText(t, first) : undefined;
    };

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <form noValidate onSubmit={(event) => void submit(event)} className="grid gap-4">
                    <DialogHeader>
                        <DialogTitle>{t('meetings.schedule.title')}</DialogTitle>
                        <DialogDescription>{t('meetings.schedule.description')}</DialogDescription>
                    </DialogHeader>
                    <FieldGroup>
                        <Field>
                            <FieldLabel htmlFor="meeting-title">{t('meetings.schedule.name')}</FieldLabel>
                            <Input
                                id="meeting-title"
                                required
                                maxLength={120}
                                value={title}
                                aria-invalid={!!error('title')}
                                aria-describedby={error('title') ? 'meeting-title-error' : undefined}
                                onChange={(event) => setTitle(event.target.value)}
                            />
                            <FieldError id="meeting-title-error">{error('title')}</FieldError>
                        </Field>
                        <Field>
                            <FieldLabel htmlFor="meeting-starts-at">{t('meetings.schedule.starts_at')}</FieldLabel>
                            <Input
                                id="meeting-starts-at"
                                type="datetime-local"
                                max={latestStart()}
                                value={startsAt}
                                aria-invalid={!!error('starts_at')}
                                aria-describedby={error('starts_at') ? 'meeting-starts-at-error' : undefined}
                                onChange={(event) => setStartsAt(event.target.value)}
                            />
                            <FieldError id="meeting-starts-at-error">{error('starts_at')}</FieldError>
                        </Field>
                        <Field>
                            <FieldLabel htmlFor="meeting-ends-at">{t('meetings.schedule.ends_at')}</FieldLabel>
                            <Input
                                id="meeting-ends-at"
                                type="datetime-local"
                                min={startsAt || undefined}
                                max={latestEnd(startsAt)}
                                value={endsAt}
                                disabled={!startsAt}
                                aria-invalid={!!error('ends_at')}
                                aria-describedby={error('ends_at') ? 'meeting-ends-at-error' : undefined}
                                onChange={(event) => setEndsAt(event.target.value)}
                            />
                            <FieldError id="meeting-ends-at-error">{error('ends_at')}</FieldError>
                        </Field>
                        <Field>
                            <MemberPicker peopleUrl={peopleUrl} chosen={members} onChange={setMembers} />
                            <FieldError id="meeting-members-error">{error('members')}</FieldError>
                        </Field>
                        {mayInviteGuests && (
                            <Field orientation="horizontal">
                                <Checkbox
                                    id="meeting-allows-guests"
                                    checked={allowsGuests}
                                    onCheckedChange={(checked) => setAllowsGuests(checked === true)}
                                />
                                <FieldLabel htmlFor="meeting-allows-guests">
                                    {t('meetings.schedule.allows_guests')}
                                </FieldLabel>
                            </Field>
                        )}
                        {mayRecord && (
                            <Field orientation="horizontal">
                                <Checkbox
                                    id="meeting-allows-recording"
                                    checked={allowsRecording}
                                    onCheckedChange={(checked) => setAllowsRecording(checked === true)}
                                />
                                <FieldLabel htmlFor="meeting-allows-recording">
                                    {t('meetings.schedule.allows_recording')}
                                </FieldLabel>
                            </Field>
                        )}
                    </FieldGroup>
                    <DialogFooter>
                        <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
                            {t('meetings.cancel')}
                        </Button>
                        <Button type="submit" disabled={sending}>
                            {t('meetings.schedule.submit')}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
