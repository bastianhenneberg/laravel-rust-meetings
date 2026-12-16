import { router } from '@inertiajs/react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { type Meeting } from '@/wayfinder/pages';

import { meetingsApi } from './api';
import { useTranslation } from './i18n';
import { useRefusalToast } from './shown';

/** Opens the room of a running meeting: a huddle through its conversation, which takes the reader in. */
export function useJoin(base: string) {
    const refused = useRefusalToast();
    const api = meetingsApi(base);
    return async (meeting: Meeting) => {
        try {
            if (meeting.kind === 'instant' && meeting.conversation_id !== null) {
                await api.huddle(meeting.conversation_id);
            }
            router.visit(api.roomUrl(meeting.id));
        } catch (error) {
            refused(error);
        }
    };
}

/**
 * The banner over every page while meetings of the reader run, the newest first: one names the meeting, more say how
 * many, and the button opens the newest. It shows nothing while none run.
 */
export function RunningMeetings({
    running,
    base,
    names,
}: {
    running: Meeting[];
    base: string;
    names: (meeting: Meeting) => string;
}) {
    const { t } = useTranslation();
    const join = useJoin(base);
    const newest = running[0];
    if (!newest) {
        return null;
    }
    return (
        <aside
            aria-label={t('meetings.banner.label')}
            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted px-3 py-2 text-sm"
        >
            <span className="flex min-w-0 items-center gap-2">
                <span aria-hidden className="size-2 shrink-0 animate-pulse rounded-full bg-primary" />
                <span className="truncate">
                    {running.length === 1
                        ? t('meetings.banner.one', { title: names(newest) })
                        : t('meetings.banner.other', { count: running.length })}
                </span>
            </span>
            <Button type="button" size="sm" onClick={() => void join(newest)}>
                {t('meetings.join')}
            </Button>
        </aside>
    );
}

/** How many meetings of the reader run, beside the menu entry; nothing while none run. */
export function RunningBadge({ count }: { count: number }) {
    const { tc } = useTranslation();
    if (count === 0) {
        return null;
    }
    return (
        <Badge aria-label={tc('meetings.badge', count)} className="ml-auto">
            {count}
        </Badge>
    );
}
