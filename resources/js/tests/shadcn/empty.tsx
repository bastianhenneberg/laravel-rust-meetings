import { type ComponentProps } from 'react';

export function Empty(props: ComponentProps<'div'>) {
    return <div {...props} />;
}

export function EmptyHeader(props: ComponentProps<'div'>) {
    return <div {...props} />;
}

export function EmptyTitle(props: ComponentProps<'div'>) {
    return <p {...props} />;
}

export function EmptyDescription(props: ComponentProps<'p'>) {
    return <p {...props} />;
}
