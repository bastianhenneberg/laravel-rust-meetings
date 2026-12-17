import { type SVGProps } from 'react';

// The few symbols of the meetings' buttons, drawn here so the pages need no icon package: each is decorative, the
// button it sits in carries the words.

function Icon(props: SVGProps<SVGSVGElement>) {
    return (
        <svg
            aria-hidden
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth={2}
            strokeLinecap="round"
            strokeLinejoin="round"
            className="size-4"
            {...props}
        />
    );
}

export function MicrophoneIcon({ off = false }: { off?: boolean }) {
    return (
        <Icon>
            <rect x="9" y="2" width="6" height="12" rx="3" />
            <path d="M19 10v1a7 7 0 0 1-14 0v-1M12 18v4" />
            {off && <path d="m2 2 20 20" />}
        </Icon>
    );
}

export function CameraIcon({ off = false }: { off?: boolean }) {
    return (
        <Icon>
            <path d="m16 13 5.2 3.5a.5.5 0 0 0 .8-.4V7.9a.5.5 0 0 0-.8-.4L16 11" />
            <rect x="2" y="6" width="14" height="12" rx="2" />
            {off && <path d="m2 2 20 20" />}
        </Icon>
    );
}

export function ScreenIcon() {
    return (
        <Icon>
            <rect x="2" y="3" width="20" height="14" rx="2" />
            <path d="M8 21h8M12 17v4" />
        </Icon>
    );
}

export function PhoneIcon({ hangUp = false }: { hangUp?: boolean }) {
    return (
        <Icon style={hangUp ? { transform: 'rotate(135deg)' } : undefined}>
            <path d="M22 16.9v3a2 2 0 0 1-2.2 2 19.8 19.8 0 0 1-8.6-3.1 19.5 19.5 0 0 1-6-6A19.8 19.8 0 0 1 2.1 4.2 2 2 0 0 1 4.1 2h3a2 2 0 0 1 2 1.7c.1 1 .4 1.9.7 2.8a2 2 0 0 1-.5 2.1L8 9.9a16 16 0 0 0 6 6l1.3-1.3a2 2 0 0 1 2.1-.4c.9.3 1.8.6 2.8.7a2 2 0 0 1 1.7 2Z" />
        </Icon>
    );
}

export function RecordIcon() {
    return (
        <Icon>
            <circle cx="12" cy="12" r="10" />
            <circle cx="12" cy="12" r="4" fill="currentColor" />
        </Icon>
    );
}

export function ChatIcon() {
    return (
        <Icon>
            <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
        </Icon>
    );
}

export function PeopleIcon() {
    return (
        <Icon>
            <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" />
            <circle cx="9" cy="7" r="4" />
            <path d="M22 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8" />
        </Icon>
    );
}

export function CloseIcon() {
    return (
        <Icon>
            <path d="M18 6 6 18M6 6l12 12" />
        </Icon>
    );
}

export function LinkIcon() {
    return (
        <Icon>
            <path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7" />
            <path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" />
        </Icon>
    );
}

export function HandIcon() {
    return (
        <Icon>
            <path d="M18 11V6a2 2 0 0 0-4 0M14 10V4a2 2 0 0 0-4 0v2M10 10.5V6a2 2 0 0 0-4 0v8" />
            <path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-6-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15" />
        </Icon>
    );
}

export function ReactionIcon() {
    return (
        <Icon>
            <circle cx="12" cy="12" r="10" />
            <path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01" />
        </Icon>
    );
}

export function SpeakerViewIcon() {
    return (
        <Icon>
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <circle cx="12" cy="10" r="3" />
            <path d="M7 21v-2a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v2" />
        </Icon>
    );
}

export function DevicesIcon() {
    return (
        <Icon>
            <path d="M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3M14 2v4M8 10v4M16 18v4" />
        </Icon>
    );
}

export function ChevronIcon({ back = false }: { back?: boolean }) {
    return (
        <Icon>
            <path d={back ? 'm15 18-6-6 6-6' : 'm9 18 6-6-6-6'} />
        </Icon>
    );
}
