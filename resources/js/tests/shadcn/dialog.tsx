import { type ComponentProps, createContext, type ReactNode, useContext, useEffect, useRef } from 'react';

// One dialog at a time in a test, so its title can name it by a fixed id...
const Close = createContext<() => void>(() => undefined);

export function Dialog({
    open,
    onOpenChange,
    children,
}: {
    open: boolean;
    onOpenChange?: (open: boolean) => void;
    children: ReactNode;
}) {
    return open ? <Close.Provider value={() => onOpenChange?.(false)}>{children}</Close.Provider> : null;
}

// Like the application's dialog, it closes on Escape and hands the focus back to what had it when it opened, unless
// told not to.
export function DialogContent({
    role = 'dialog',
    onOpenAutoFocus,
    onCloseAutoFocus,
    children,
}: {
    role?: 'dialog' | 'alertdialog';
    showCloseButton?: boolean;
    onOpenAutoFocus?: (event: Event) => void;
    onCloseAutoFocus?: (event: Event) => void;
    onInteractOutside?: (event: Event) => void;
    children: ReactNode;
}) {
    const close = useContext(Close);
    const content = useRef<HTMLDivElement>(null);
    const closing = useRef(onCloseAutoFocus);
    closing.current = onCloseAutoFocus;

    useEffect(() => {
        const opener = document.activeElement as HTMLElement | null;
        if (onOpenAutoFocus) {
            content.current?.addEventListener('focus-inside', onOpenAutoFocus, { once: true });
            content.current?.dispatchEvent(new Event('focus-inside', { cancelable: true }));
        }
        return () => {
            const event = new Event('focus-outside', { cancelable: true });
            closing.current?.(event);
            if (!event.defaultPrevented) {
                opener?.focus();
            }
        };
    }, []);

    return (
        <div
            ref={content}
            role={role}
            tabIndex={-1}
            aria-labelledby="dialog-title"
            onKeyDown={(event) => event.key === 'Escape' && close()}
        >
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

export function DialogTitle(props: ComponentProps<'h2'>) {
    return <h2 id="dialog-title" {...props} />;
}

export function DialogDescription(props: ComponentProps<'p'>) {
    return <p {...props} />;
}
