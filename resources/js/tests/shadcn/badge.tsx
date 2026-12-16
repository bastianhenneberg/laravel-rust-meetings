import { type ComponentProps } from 'react';

export function Badge({
    variant: _variant,
    asChild,
    children,
    ...props
}: ComponentProps<'span'> & { variant?: 'default' | 'secondary' | 'outline' | 'destructive'; asChild?: boolean }) {
    return asChild ? children : <span {...props}>{children}</span>;
}
