import { createContext, type ReactNode, useContext } from 'react';

import { type ChatEmbedded } from '@/wayfinder/pages';

/**
 * What the application puts into the meetings' pages: the chat beside the room, with the chat's own panel, which the
 * meetings don't bring, so a page without a room doesn't carry the chat.
 */
export type MeetingSlotsValue = { chatPanel?: (embedded: ChatEmbedded) => ReactNode };

export const MeetingSlots = createContext<MeetingSlotsValue>({});

export function useMeetingSlots(): MeetingSlotsValue {
    return useContext(MeetingSlots);
}
