import { Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { type MeetingShelf } from '@/wayfinder/pages';

import { type MeetingsApi } from './api';
import { useTranslation } from './i18n';

type Shelf = MeetingShelf | 'calls';

/** The way between the lists of the reader's meetings and their calls, of which `current` is open. */
export function Shelves({ api, current }: { api: MeetingsApi; current: Shelf }) {
    const { t } = useTranslation();
    const shelves: [Shelf, string][] = [
        ['open', api.meetingsUrl],
        ['running', `${api.meetingsUrl}?shelf=running`],
        ['past', `${api.meetingsUrl}?shelf=past`],
        ['calls', api.callsUrl],
    ];

    return (
        <nav aria-label={t('meetings.shelves.label')} className="flex flex-wrap gap-2">
            {shelves.map(([shelf, url]) => (
                <Button key={shelf} asChild variant={shelf === current ? 'secondary' : 'ghost'} size="sm">
                    <Link href={url} aria-current={shelf === current ? 'page' : undefined}>
                        {t(`meetings.shelves.${shelf}`)}
                    </Link>
                </Button>
            ))}
        </nav>
    );
}
