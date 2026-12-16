import { type ComponentProps, type ReactNode, useEffect, useRef } from 'react';

// One dialog at a time in a test, so its title can name it by a fixed id...
export function Dialog({
    open,
    children,
}: {
    open: boolean;
    onOpenChange?: (open: boolean) => void;
    children: ReactNode;
}) {
    return open ? children : null;
}

// Like the application's dialog, it hands the focus back to what had it when it opened, unless told not to.
export function DialogContent({
    onCloseAutoFocus,
    children,
}: {
    onCloseAutoFocus?: (event: Event) => void;
    children: ReactNode;
}) {
    const closing = useRef(onCloseAutoFocus);
    closing.current = onCloseAutoFocus;

    useEffect(() => {
        const opener = document.activeElement as HTMLElement | null;
        return () => {
            const event = new Event('focus-outside', { cancelable: true });
            closing.current?.(event);
            if (!event.defaultPrevented) {
                opener?.focus();
            }
        };
    }, []);

    return (
        <div role="dialog" aria-labelledby="dialog-title">
            {children}
        </div>
    );
}

export function DialogHeader(props: ComponentProps<'div'>) {
    return <div {...props} />;
}

export function DialogFooter(props: ComponentProps<'div'>) {
    return <div {...props} />;
}

export function DialogTitle({ children }: { children: ReactNode }) {
    return <h2 id="dialog-title">{children}</h2>;
}

export function DialogDescription(props: ComponentProps<'p'>) {
    return <p {...props} />;
}
