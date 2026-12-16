import { type Participant, type RemoteTrack, Track, type TrackPublication } from 'livekit-client';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';

import { useTranslation } from './i18n';
import { ChevronIcon, MicrophoneIcon } from './icons';
import { type Reaction } from './signals';

// What the room shows of its people: their cameras and screens as tiles, a page of them at a time. A tile that isn't
// shown has no element for its video: the client stays subscribed, but with adaptive stream the media server pauses
// a video no element shows, so a page of nine receives nine.

/** Every camera in pages, or the one who speaks large with the others beside. */
export type View = 'grid' | 'speaker';

const PHONE = '(max-width: 767px)';

function onPhone(): boolean {
    return typeof matchMedia === 'function' && matchMedia(PHONE).matches;
}

function watchPhone(changed: () => void) {
    if (typeof matchMedia !== 'function') {
        return () => undefined;
    }
    const query = matchMedia(PHONE);
    query.addEventListener('change', changed);
    return () => query.removeEventListener('change', changed);
}

/** A track shown in its element while both are there. */
function Media({ track, kind, label }: { track: Track; kind: 'video' | 'audio'; label?: string }) {
    const element = useRef<HTMLVideoElement & HTMLAudioElement>(null);
    useEffect(() => {
        const shown = element.current;
        if (!shown) {
            return;
        }
        track.attach(shown);
        return () => {
            track.detach(shown);
        };
    }, [track]);
    return kind === 'video' ? (
        <video ref={element} aria-label={label} autoPlay playsInline muted className="size-full object-contain" />
    ) : (
        <audio ref={element} autoPlay />
    );
}

export function shownTrack(publication: TrackPublication | undefined): Track | undefined {
    return publication && !publication.isMuted ? publication.track : undefined;
}

/** Everyone's sound, whichever page shows them. */
export function Sounds({ participants }: { participants: Participant[] }) {
    return participants.flatMap((participant) => {
        const sound = shownTrack(participant.getTrackPublication(Track.Source.Microphone));
        return sound ? [<Media key={participant.identity} track={sound as RemoteTrack} kind="audio" />] : [];
    });
}

type Signals = { hands: string[]; reactions: Record<string, Reaction> };

function Tile({
    participant,
    name,
    source,
    local,
    signals,
}: {
    participant: Participant;
    name: string;
    source: Track.Source.Camera | Track.Source.ScreenShare;
    local: boolean;
    signals: Signals;
}) {
    const { t } = useTranslation();
    const video = shownTrack(participant.getTrackPublication(source));
    const microphone = participant.getTrackPublication(Track.Source.Microphone);
    const muted = !microphone || microphone.isMuted;
    const screen = source === Track.Source.ScreenShare;
    const label = screen ? (local ? t('meetings.room.own_screen') : t('meetings.room.screen_of', { name })) : name;
    const identity = participant.identity;
    const reaction = screen ? undefined : signals.reactions[identity];

    return (
        <figure
            aria-label={label}
            className={`relative grid aspect-video min-h-0 place-items-center overflow-hidden rounded-lg bg-muted ${
                participant.isSpeaking && !screen ? 'ring-2 ring-primary' : ''
            }`}
        >
            {video ? (
                <div className={`size-full ${local && !screen ? '-scale-x-100' : ''}`}>
                    <Media track={video} kind="video" label={label} />
                </div>
            ) : (
                <span
                    aria-hidden
                    className="grid size-16 place-items-center rounded-full bg-background text-xl font-medium"
                >
                    {name.slice(0, 1).toUpperCase()}
                </span>
            )}
            {!screen && signals.hands.includes(identity) && (
                <span
                    role="img"
                    aria-label={t('meetings.room.hand_raised', { name })}
                    className="absolute top-2 left-2 rounded-full bg-background/80 px-2 py-0.5 text-lg"
                >
                    ✋
                </span>
            )}
            {reaction && (
                <span
                    role="img"
                    aria-label={t('meetings.room.reacted', { name, reaction })}
                    className="absolute top-2 right-2 text-3xl motion-safe:animate-bounce"
                >
                    {reaction}
                </span>
            )}
            <figcaption className="absolute bottom-2 left-2 flex max-w-[calc(100%-1rem)] items-center gap-1 rounded bg-background/80 px-2 py-0.5 text-sm">
                {!screen && muted && (
                    <span role="img" aria-label={t('meetings.room.muted', { name })}>
                        <MicrophoneIcon off />
                    </span>
                )}
                <span className="truncate">{label}</span>
                {identity.startsWith('g:') && <Badge variant="outline">{t('meetings.guest')}</Badge>}
                {identity.startsWith('a:') && <Badge variant="outline">{t('meetings.agent')}</Badge>}
            </figcaption>
        </figure>
    );
}

function columns(count: number): string {
    if (count <= 1) {
        return 'grid-cols-1';
    }
    return count <= 4 ? 'grid-cols-1 @xl:grid-cols-2' : 'grid-cols-1 @xl:grid-cols-2 @5xl:grid-cols-3';
}

/**
 * The tiles of the room. A shared screen is shown large with the cameras beside it; in the speaker view, so is the
 * `speaker`. The cameras come a page at a time: nine at a desk, four on a phone or beside something large.
 */
export function Stage({
    everyone,
    local,
    nameOf,
    view,
    speaker,
    signals,
}: {
    everyone: Participant[];
    local: Participant;
    nameOf: (participant: Participant) => string;
    view: View;
    speaker: Participant;
    signals: Signals;
}) {
    const { t } = useTranslation();
    const phone = useSyncExternalStore(watchPhone, onPhone, () => false);

    const screens = everyone.filter((participant) =>
        shownTrack(participant.getTrackPublication(Track.Source.ScreenShare)),
    );
    const large = screens.length > 0 ? screens : view === 'speaker' ? [speaker] : [];
    const cameras = screens.length === 0 && view === 'speaker' ? everyone.filter((p) => p !== speaker) : everyone;
    const layout = large.length > 0 ? 'beside' : 'grid';
    // Another layout starts again at its first page.
    const [paged, setPaged] = useState({ layout, page: 0 });
    const page = paged.layout === layout ? paged.page : 0;
    const setPage = (next: number) => setPaged({ layout, page: next });
    const perPage = large.length > 0 || phone ? 4 : 9;
    const pages = Math.max(1, Math.ceil(cameras.length / perPage));
    const shown = Math.min(page, pages - 1);
    const onPage = cameras.slice(shown * perPage, (shown + 1) * perPage);

    const tile = (participant: Participant, source: Track.Source.Camera | Track.Source.ScreenShare) => (
        <Tile
            key={`${participant.identity || 'me'}-${source}`}
            participant={participant}
            name={nameOf(participant)}
            source={source}
            local={participant === local}
            signals={signals}
        />
    );

    return (
        <div className="grid gap-3">
            {large.length > 0 ? (
                <div className="flex flex-col gap-3 @4xl:flex-row">
                    <div className="grid min-w-0 flex-1 content-start gap-3">
                        {screens.length > 0
                            ? screens.map((participant) => tile(participant, Track.Source.ScreenShare))
                            : tile(speaker, Track.Source.Camera)}
                    </div>
                    {onPage.length > 0 && (
                        <div className="grid grid-cols-2 content-start gap-3 @4xl:w-64 @4xl:grid-cols-1">
                            {onPage.map((participant) => tile(participant, Track.Source.Camera))}
                        </div>
                    )}
                </div>
            ) : (
                <div className={`grid auto-rows-fr gap-3 ${columns(onPage.length)}`}>
                    {onPage.map((participant) => tile(participant, Track.Source.Camera))}
                </div>
            )}
            {pages > 1 && (
                <nav aria-label={t('meetings.room.pages')} className="flex items-center justify-center gap-2 text-sm">
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        aria-label={t('meetings.room.previous_page')}
                        disabled={shown === 0}
                        onClick={() => setPage(shown - 1)}
                    >
                        <ChevronIcon back />
                    </Button>
                    <span>{t('meetings.room.page', { page: String(shown + 1), pages: String(pages) })}</span>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        aria-label={t('meetings.room.next_page')}
                        disabled={shown === pages - 1}
                        onClick={() => setPage(shown + 1)}
                    >
                        <ChevronIcon />
                    </Button>
                </nav>
            )}
        </div>
    );
}
