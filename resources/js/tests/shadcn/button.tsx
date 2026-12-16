import { type ComponentProps } from 'react';

export function Button({
    variant: _variant,
    size: _size,
    asChild,
    children,
    ...props
}: ComponentProps<'button'> & {
    variant?: 'default' | 'secondary' | 'outline' | 'destructive' | 'ghost' | 'link';
    size?: 'default' | 'sm' | 'icon';
    asChild?: boolean;
}) {
    return asChild ? children : <button {...props}>{children}</button>;
}
