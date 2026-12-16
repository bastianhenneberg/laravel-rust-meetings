import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';

import { meetingsApi } from './api';
import { useTranslation } from './i18n';
import { CameraIcon } from './icons';
import { useRefusalToast } from './shown';

/**
 * The button in the head of a conversation of the chat that starts a huddle there, or takes the reader into the one
 * that runs, and opens its room. `running` says whether one runs, as far as the page knows.
 */
export function HuddleButton({
    conversation,
    base,
    running = false,
}: {
    conversation: number;
    base: string;
    running?: boolean;
}) {
    const { t } = useTranslation();
    const refused = useRefusalToast();
    const api = meetingsApi(base);

    const start = async () => {
        try {
            const started = await api.huddle(conversation);
            router.visit(api.roomUrl(started.meeting.id));
        } catch (error) {
            refused(error);
        }
    };

    return (
        <Button type="button" variant="outline" size="sm" onClick={() => void start()}>
            <CameraIcon />
            {running ? t('meetings.huddle.join') : t('meetings.huddle.start')}
        </Button>
    );
}
