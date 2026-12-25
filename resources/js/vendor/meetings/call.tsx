import { router } from '@inertiajs/react';

import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { type ChatMember } from '@/wayfinder/pages';

import { type MeetingsApi, toast } from './api';
import { useTranslation } from './i18n';
import { MemberPicker } from './people';
import { useRefusalToast } from './shown';

// The call the reader hung up last in this tab, so its page doesn't say the one called didn't answer.
const HUNG_UP = 'meetings.hung_up';

/** Remembers that the reader hung up the call `id` while it rang. */
export function rememberHangUp(id: number) {
    sessionStorage.setItem(HUNG_UP, String(id));
}

/** Whether the reader hung up the call `id` in this tab while it rang. */
export function hungUp(id: number): boolean {
    return sessionStorage.getItem(HUNG_UP) === String(id);
}

/** Calls `member` and takes the reader into the call's room to wait; `onCalled` runs once the call rings. */
export function useCalling(api: MeetingsApi) {
    const refused = useRefusalToast();
    return async (member: ChatMember, onCalled?: () => void) => {
        try {
            const meeting = await api.call(member);
            toast('success', 'meetings.toasts.calling');
            onCalled?.();
            router.visit(api.roomUrl(meeting.id));
        } catch (error) {
            refused(error);
        }
    };
}

/** The dialog that calls one person or agent the reader picks, and takes the reader into the call's room to wait. */
export function PlaceCall({
    api,
    peopleUrl,
    open,
    onOpenChange,
}: {
    api: MeetingsApi;
    peopleUrl: string;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const { t } = useTranslation();
    const call = useCalling(api);

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>{t('meetings.call.title')}</DialogTitle>
                    <DialogDescription>{t('meetings.call.description')}</DialogDescription>
                </DialogHeader>
                <MemberPicker
                    label={t('meetings.call.whom')}
                    peopleUrl={peopleUrl}
                    chosen={[]}
                    onChange={([callee]) => void call(callee.member, () => onOpenChange(false))}
                />
            </DialogContent>
        </Dialog>
    );
}
