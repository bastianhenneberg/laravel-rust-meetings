import { router } from '@inertiajs/react';
import { toast as sonner } from 'sonner';

import { type ChatMember } from '@/wayfinder/pages';

import { meetingsApi } from './api';
import { useTranslation } from './i18n';
import { useMeetingEvents } from './realtime';

// Longer than the toaster's usual four seconds: nobody waits for it, and its button is the way to the transcript.
const SHOWN_FOR_MS = 15_000;

/**
 * Tells the reader, on every page, that the transcript of a meeting they hosted or were in is written down, with a
 * button that opens the meeting. It draws nothing itself: the application's toaster shows it.
 */
export function TranscriptReadyToast({ me, base }: { me: ChatMember; base: string }) {
    const { t } = useTranslation();
    const api = meetingsApi(base);

    useMeetingEvents(me, ({ name, payload }) => {
        if (name !== 'TranscriptReady') {
            return;
        }
        const { meeting_id, transcript_id, title } = payload;
        sonner.success(
            title === null ? t('meetings.transcript.ready_untitled') : t('meetings.transcript.ready', { title }),
            {
                id: `meetings-transcript-${transcript_id}`,
                duration: SHOWN_FOR_MS,
                action: {
                    label: t('meetings.transcript.read'),
                    onClick: () => router.visit(api.meetingUrl(meeting_id)),
                },
            },
        );
    });

    return null;
}
