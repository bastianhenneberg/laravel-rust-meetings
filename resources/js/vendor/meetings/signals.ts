import { type Participant, type Room, RoomEvent } from 'livekit-client';
import { useEffect, useRef, useState } from 'react';

// Raised hands and reactions go from browser to browser over the room's data channel; the server keeps none of them.

/** The reactions a reader can send. Anything else that arrives is not shown. */
export const REACTIONS = ['👍', '👏', '❤️', '😂', '😮', '🎉'] as const;

export type Reaction = (typeof REACTIONS)[number];

type Signal = { hand: boolean } | { reaction: Reaction };

const TOPIC = 'meetings';
const REACTION_SHOWN_MS = 4000;

function read(payload: Uint8Array): Signal | null {
    try {
        const signal = JSON.parse(new TextDecoder().decode(payload)) as Record<string, unknown>;
        if (typeof signal.hand === 'boolean') {
            return { hand: signal.hand };
        }
        const reaction = REACTIONS.find((known) => known === signal.reaction);
        return reaction ? { reaction } : null;
    } catch {
        return null;
    }
}

function send(room: Room, signal: Signal, to?: string[]) {
    return room.localParticipant.publishData(new TextEncoder().encode(JSON.stringify(signal)), {
        reliable: true,
        topic: TOPIC,
        destinationIdentities: to,
    });
}

function withHand(hands: string[], identity: string, up: boolean): string[] {
    const without = hands.filter((raised) => raised !== identity);
    return up ? [...without, identity] : without;
}

/**
 * Who has a hand up, in the order they raised it, and who reacted a moment ago, by identity; with the reader's own
 * hand and reactions to send. Someone who comes in later hears of the reader's raised hand from the reader.
 */
export function useSignals(room: Room) {
    const [hands, setHands] = useState<string[]>([]);
    const [reactions, setReactions] = useState<Record<string, Reaction>>({});
    const handUp = useRef(false);
    const timers = useRef(new Set<ReturnType<typeof setTimeout>>());

    const show = (identity: string, reaction: Reaction) => {
        setReactions((shown) => ({ ...shown, [identity]: reaction }));
        const timer = setTimeout(() => {
            timers.current.delete(timer);
            setReactions((shown) => {
                if (shown[identity] !== reaction) {
                    return shown;
                }
                const rest = { ...shown };
                delete rest[identity];
                return rest;
            });
        }, REACTION_SHOWN_MS);
        timers.current.add(timer);
    };
    const shown = useRef(show);
    shown.current = show;

    useEffect(() => {
        const pending = timers.current;
        const received = (payload: Uint8Array, participant?: Participant, _kind?: unknown, topic?: string) => {
            const signal = topic === TOPIC && participant ? read(payload) : null;
            if (!signal || !participant) {
                return;
            }
            if ('hand' in signal) {
                setHands((raised) => withHand(raised, participant.identity, signal.hand));
            } else {
                shown.current(participant.identity, signal.reaction);
            }
        };
        const arrived = (participant: Participant) => {
            if (handUp.current) {
                void send(room, { hand: true }, [participant.identity]).catch(() => undefined);
            }
        };
        const left = (participant: Participant) => {
            setHands((raised) => raised.filter((identity) => identity !== participant.identity));
        };
        room.on(RoomEvent.DataReceived, received);
        room.on(RoomEvent.ParticipantConnected, arrived);
        room.on(RoomEvent.ParticipantDisconnected, left);
        return () => {
            room.off(RoomEvent.DataReceived, received);
            room.off(RoomEvent.ParticipantConnected, arrived);
            room.off(RoomEvent.ParticipantDisconnected, left);
            pending.forEach(clearTimeout);
            pending.clear();
        };
    }, [room]);

    const raise = async (up: boolean) => {
        const me = room.localParticipant.identity;
        handUp.current = up;
        setHands((raised) => withHand(raised, me, up));
        try {
            await send(room, { hand: up });
        } catch {
            // The others never heard of it, so the reader's hand goes back to where theirs see it.
            handUp.current = !up;
            setHands((raised) => withHand(raised, me, !up));
        }
    };

    const react = (reaction: Reaction) => {
        show(room.localParticipant.identity, reaction);
        void send(room, { reaction }).catch(() => undefined);
    };

    return { hands, reactions, handUp: hands.includes(room.localParticipant.identity), raise, react };
}
