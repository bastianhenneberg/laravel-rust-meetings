import { usePage } from '@inertiajs/react';
import { renderHook } from '@testing-library/react';
import { createElement, type ReactNode } from 'react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { MeetingRefusal } from '../vendor/meetings/api';
import { errorText, type MessageKey, messages, ReaderIsGuest, useTranslation } from '../vendor/meetings/i18n';
import { toasts } from '../vendor/meetings/toasts';
import serverGerman from '../../../lang/de.json?raw';
import source from '../../../src/messages.rs?raw';

function translation(locale: string | undefined, translations?: object, isGuest = false) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, translations } } as unknown as ReturnType<typeof usePage>);
    const wrapper = ({ children }: { children: ReactNode }) =>
        createElement(ReaderIsGuest.Provider, { value: isGuest }, children);
    return renderHook(() => useTranslation(), { wrapper }).result.current;
}

const translate = (...how: Parameters<typeof translation>) => translation(...how).t;

/** The server's messages, by name, as `src/messages.rs` lists them; the tools' descriptions aren't shown here. */
function serverMessages(): [string, string][] {
    return [...source.matchAll(/^pub const ([A-Z_]+): &str =\s*"((?:[^"\\]|\\.)*)";/gm)]
        .filter(([, name]) => !name.startsWith('TOOL_'))
        .map(([, name, text]) => [
            name.toLowerCase(),
            text
                .replace(/\\\n\s*/g, '')
                .replaceAll('\\"', '"')
                .replaceAll('\\\\', '\\'),
        ]);
}

/** The package's code that shows texts, by file: of its wording, only what follows the tables of texts. */
const files = Object.fromEntries(
    Object.entries(
        import.meta.glob(['../vendor/meetings/*.{ts,tsx}', '../pages/vendor/meetings/*.tsx'], {
            query: '?raw',
            import: 'default',
            eager: true,
        }) as Record<string, string>,
    ).map(([path, text]) => [
        path,
        path.endsWith('/i18n.ts') ? text.slice(text.indexOf('export type Translate')) : text,
    ]),
);
const code = Object.values(files).join('\n');

/** The texts the file at `path` shows, with those of every file of the package it imports. */
function keysShownBy(path: string): MessageKey[] {
    const seen = new Set<string>();
    const read = (path: string) => {
        if (seen.has(path)) {
            return;
        }
        seen.add(path);
        for (const [, name] of files[path].matchAll(/(?:from |import\()'(?:\.|(?:\.\.\/)+vendor\/meetings)\/(\w+)'/g)) {
            read([`../vendor/meetings/${name}.ts`, `../vendor/meetings/${name}.tsx`].find((path) => files[path])!);
        }
    };
    read(path);
    const reached = [...seen].map((path) => files[path]).join('\n');
    // Toasts are the application's, and only a member's answers show one.
    return (Object.keys(messages.en) as MessageKey[]).filter(
        (key) => !key.startsWith('meetings.toasts.') && reached.includes(`'${key}'`),
    );
}

// “Sie” before a verb of one person is a thing, such as the recording, not the reader.
const formal = /\bSie\b(?! (?:wird|geht|ist|hat)\b)|\b(?:Ihnen|Ihre?[mnrs]?)\b/;
const informal = /\b(?:du|dich|dir|dein\w*|euch|eure\w*|gib|warte|erlaube|versuche|(?<!ich )stimme zu|bitte die)\b/i;

/** Whether only guests come to see the text `key`. */
const onlyGuestsSee = (key: string) =>
    key.startsWith('meetings.lobby.') ||
    /^meetings\.errors\.guest_(?:name_invalid|consent_required|waiting|turned_away|link_expired)$/.test(key);

// What the room and the recording show to members alone: a guest shares no screen, has no chat and doesn't record.
const NEVER_FOR_GUESTS: MessageKey[] = [
    'meetings.room.own_screen',
    'meetings.room.no_chat',
    'meetings.recording.records.description',
];

describe('the wording', () => {
    it('uses every text it has', () => {
        const built = [...code.matchAll(/`(meetings\.[a-z_.]+\.)\$\{/g)].map(([, prefix]) => prefix);
        const answered = serverMessages().map(([name]) => `meetings.errors.${name}`);
        const unused = Object.keys(messages.en).filter((key) => {
            const counted = key.replace(/_(one|other)$/, '');
            return !(
                code.includes(`'${key}'`) ||
                code.includes(`'${counted}'`) ||
                built.some((prefix) => key.startsWith(prefix)) ||
                answered.includes(key)
            );
        });
        expect(unused).toEqual([]);
    });

    it('has every text in German and English, and no empty one', () => {
        expect(Object.keys(messages.de).sort()).toEqual(Object.keys(messages.en).sort());
        for (const locale of ['de', 'en']) {
            for (const [key, text] of Object.entries(messages[locale])) {
                expect(text.trim(), `${locale}: ${key}`).not.toBe('');
            }
        }
    });

    it('names no meeting where it speaks of a recording, which may be of a call or a huddle', () => {
        const spoken = (Object.keys(messages.en) as MessageKey[]).filter((key) =>
            /^meetings\.(?:recording|transcript)\.(?:running|over|interrupted|question|explained|given|declined|withdrawn|unanswered)|^meetings\.show\.recording_description$|^meetings\.kept\.withdraw_for/.test(
                key,
            ),
        );

        expect(spoken.length).toBeGreaterThan(18);
        for (const t of [translate('en'), translate('de'), translate('de', undefined, true)]) {
            for (const key of spoken) {
                expect(t(key), key).not.toMatch(/meeting/i);
            }
        }
    });

    it('addresses members as “du” in German, and as “Sie” only in the texts guests alone see', () => {
        const server = Object.fromEntries(serverMessages().map(([name, text]) => [text, `meetings.errors.${name}`]));
        const german = [
            ...Object.entries(messages.de),
            ...Object.entries(toasts.de),
            ...Object.entries(JSON.parse(serverGerman) as Record<string, string>).map(([text, translated]) => [
                server[text] ?? text,
                translated,
            ]),
        ];

        for (const [key, text] of german) {
            expect(text, key).not.toMatch(onlyGuestsSee(key) ? informal : formal);
        }
        expect(german.filter(([, text]) => informal.test(text)).length).toBeGreaterThan(40);
    });

    it('addresses a guest as “Sie” in every text their page can show', () => {
        const t = translate('de', undefined, true);
        const shown = keysShownBy('../pages/vendor/meetings/Guest.tsx').filter(
            (key) => !NEVER_FOR_GUESTS.includes(key),
        );

        expect(shown.length).toBeGreaterThan(60);
        expect(shown).toContain('meetings.recording.question');
        expect(shown).toContain('meetings.room.audio_blocked');
        for (const key of shown) {
            expect(t(key), key).not.toMatch(informal);
        }
    });

    it('takes an application’s own wording for guests before the package’s, and its other wording after', () => {
        const own = { 'meetings.recording.question': 'Aufnehmen?', 'meetings.you_guest': 'Gast' };

        expect(translate('de', own, true)('meetings.you')).toBe('Gast');
        expect(translate('de', own, true)('meetings.recording.question')).toBe('Dürfen wir Sie aufnehmen?');
        expect(translate('de', own)('meetings.recording.question')).toBe('Aufnehmen?');
        expect(translate('en', own, true)('meetings.recording.question')).toBe('Aufnehmen?');
    });

    it('shows each error the server answers with in the reader’s language', () => {
        const de = translate('de');

        expect(serverMessages().length).toBeGreaterThan(15);
        for (const [name, text] of serverMessages()) {
            const key = `meetings.errors.${name}` as MessageKey;
            expect(messages.en[key]?.replaceAll('’', "'"), name).toBe(text);
            expect(errorText(de, text), name).toBe(messages.de[key]);
        }
    });

    it('shows an error the application translated already as it came, and a refusal without one by its status', () => {
        const de = translate('de-AT');

        expect(errorText(de, 'Schon übersetzt.')).toBe('Schon übersetzt.');
        expect(errorText(de, new MeetingRefusal(0, {}, ''))).toBe(messages.de['meetings.errors.network']);
        expect(errorText(de, new MeetingRefusal(404, {}, ''))).toBe(messages.de['meetings.errors.not_found']);
        expect(errorText(de, new MeetingRefusal(410, {}, ''))).toBe(messages.de['meetings.errors.guest_link_expired']);
        expect(errorText(de, new MeetingRefusal(422, { title: ['Schon übersetzt.'] }, ''))).toBe('Schon übersetzt.');
    });

    it('shows why the server refused, which it says in the reader’s language', () => {
        const german = JSON.parse(serverGerman) as Record<string, string>;
        const de = translate('de');

        for (const [name, text] of serverMessages()) {
            for (const status of [403, 409]) {
                expect(errorText(de, new MeetingRefusal(status, {}, german[text])), name).toBe(german[text]);
            }
        }
    });

    it.each([
        [403, '', 'meetings.errors.forbidden'],
        [403, 'Forbidden', 'meetings.errors.forbidden'],
        [403, 'This action is unauthorized.', 'meetings.errors.forbidden'],
        [403, 'Invalid signature.', 'meetings.errors.forbidden'],
        [409, 'Conflict', 'meetings.errors.unknown'],
        [404, 'Not Found', 'meetings.errors.not_found'],
        [500, 'Server Error', 'meetings.errors.unknown'],
    ] as const)('shows no words of the framework for a %i that says “%s”', (status, message, said) => {
        expect(errorText(translate('de'), new MeetingRefusal(status, {}, message))).toBe(messages.de[said]);
    });

    it.each([
        [
            'by its whole key',
            {
                'meetings.title': 'Besprechungen',
                'meetings.show.hours_one': ':count Std.',
                'meetings.errors.network': 'Kein Netz.',
            },
        ],
        [
            'in groups',
            {
                meetings: {
                    title: 'Besprechungen',
                    show: { hours_one: ':count Std.' },
                    errors: { network: 'Kein Netz.' },
                },
            },
        ],
    ])('takes the application’s wording, shared %s, over its own', (_, translations) => {
        const { t, tc } = translation('de', translations);

        expect(t('meetings.title')).toBe('Besprechungen');
        expect(t('meetings.cancel')).toBe(messages.de['meetings.cancel']);
        expect(tc('meetings.show.hours', 1)).toBe('1 Std.');
        expect(errorText(t, new MeetingRefusal(0, {}, ''))).toBe('Kein Netz.');
    });

    it('falls back to English for a language it lacks', () => {
        for (const locale of [undefined, 'fr', 'constructor', '__proto__']) {
            expect(translate(locale)('meetings.cancel')).toBe('Cancel');
        }
    });
});
