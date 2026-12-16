import { type ComponentProps } from 'react';

export function Checkbox({
    checked,
    onCheckedChange,
    ...props
}: Omit<ComponentProps<'input'>, 'checked' | 'onChange' | 'type'> & {
    checked?: boolean;
    onCheckedChange?: (checked: boolean) => void;
}) {
    return (
        <input
            type="checkbox"
            checked={checked}
            onChange={(event) => onCheckedChange?.(event.target.checked)}
            {...props}
        />
    );
}
