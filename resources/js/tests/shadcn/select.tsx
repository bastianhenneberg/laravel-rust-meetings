import { Children, type ComponentProps, isValidElement, type ReactElement, type ReactNode } from 'react';

// A native select in place of the application's: the trigger lends it its id, the items become its options.
export function Select({
    value,
    onValueChange,
    disabled,
    children,
}: {
    value?: string;
    onValueChange?: (value: string) => void;
    disabled?: boolean;
    children: ReactNode;
}) {
    const parts = Children.toArray(children).filter(isValidElement) as ReactElement<Record<string, unknown>>[];
    const trigger = parts.find((part) => part.type === SelectTrigger)?.props ?? {};
    const content = parts.find((part) => part.type === SelectContent)?.props.children as ReactNode;

    return (
        <select
            id={trigger.id as string | undefined}
            aria-label={trigger['aria-label'] as string | undefined}
            aria-invalid={trigger['aria-invalid'] as boolean | undefined}
            value={value}
            disabled={disabled}
            onChange={(event) => onValueChange?.(event.target.value)}
        >
            {content}
        </select>
    );
}

export function SelectTrigger(_props: ComponentProps<'button'>) {
    return null;
}

export function SelectValue(_props: { placeholder?: string }) {
    return null;
}

export function SelectContent({ children }: { children: ReactNode }) {
    return children;
}

export function SelectItem({ value, children }: { value: string; children: ReactNode }) {
    return <option value={value}>{children}</option>;
}
