import { type ComponentProps } from 'react';

export function Switch({
    checked,
    onCheckedChange,
    ...props
}: Omit<ComponentProps<'button'>, 'onClick'> & {
    checked?: boolean;
    onCheckedChange?: (checked: boolean) => void;
}) {
    return (
        <button
            type="button"
            role="switch"
            aria-checked={checked}
            onClick={() => onCheckedChange?.(!checked)}
            {...props}
        />
    );
}
