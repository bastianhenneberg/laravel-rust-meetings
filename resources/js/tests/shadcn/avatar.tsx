import { type ComponentProps } from 'react';

export function Avatar(props: ComponentProps<'span'>) {
    return <span {...props} />;
}

export function AvatarImage(props: ComponentProps<'img'>) {
    return <img {...props} />;
}

export function AvatarFallback(props: ComponentProps<'span'>) {
    return <span {...props} />;
}
