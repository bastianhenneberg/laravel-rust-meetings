import { Head } from '@inertiajs/react';
import { type ReactNode } from 'react';

/** The header across the full width of a meetings' page, with its actions beside the title. */
export function PageHeader({
    title,
    description,
    actions,
}: {
    title: string;
    description?: string;
    actions?: ReactNode;
}) {
    return (
        <header className="flex flex-wrap items-end justify-between gap-4">
            <Head title={title} />
            <div className="grid min-w-0 gap-1">
                <h1 className="text-xl font-semibold wrap-anywhere">{title}</h1>
                {description && <p className="text-sm text-muted-foreground">{description}</p>}
            </div>
            {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
        </header>
    );
}

/** A part of a page: its title and explanation on the left, what it holds on the right; stacked on a phone. */
export function Section({ title, description, children }: { title: string; description: string; children: ReactNode }) {
    const id = `section-${title.replaceAll(/\W+/g, '-').toLowerCase()}`;
    return (
        <section aria-labelledby={id} className="grid gap-4 border-t pt-6 md:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
            <div className="grid content-start gap-1">
                <h2 id={id} className="font-medium">
                    {title}
                </h2>
                <p className="text-sm text-muted-foreground">{description}</p>
            </div>
            <div className="grid min-w-0 content-start gap-4">{children}</div>
        </section>
    );
}
