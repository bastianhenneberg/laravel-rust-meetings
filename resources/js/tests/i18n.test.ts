import { usePage } from '@inertiajs/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { MeetingRefusal } from '../vendor/meetings/api';
import { errorText, type MessageKey, messages, useTranslation } from '../vendor/meetings/i18n';
import { toasts } from '../vendor/meetings/toasts';
import serverGerman from '../../../lang/de.json?raw';
import source from '../../../src/messages.rs?raw';

function translate(locale: string | undefined, translations?: object) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, translations } } as unknown as ReturnType<typeof usePage>);
    return useTranslation().t;
}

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

/** The package's code that shows texts: of its wording, only what follows the tables of texts. */
const code = Object.entries(
    import.meta.glob(['../vendor/meetings/*.{ts,tsx}', '../pages/vendor/meetings/*.tsx'], {
        query: '?raw',
        import: 'default',
        eager: true,
    }) as Record<string, string>,
)
    .map(([path, text]) => (path.endsWith('/i18n.ts') ? text.slice(text.indexOf('export const messages')) : text))
    .join('\n');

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

    it('addresses the reader as “du” in German, never as “Sie”', () => {
        const german = [
            ...Object.entries(messages.de),
            ...Object.entries(toasts.de),
            ...Object.entries(JSON.parse(serverGerman) as Record<string, string>),
        ];
        // “Sie” before a verb of one person is a thing, such as the recording, not the reader.
        const formal = /\bSie\b(?! (?:wird|geht|ist|hat)\b)|\b(?:Ihnen|Ihre?[mnrs]?)\b/;
        const informal = /\b(?:du|dich|dir|dein\w*)\b/i;

        for (const [key, text] of german) {
            expect(text, key).not.toMatch(formal);
        }
        expect(german.filter(([, text]) => informal.test(text)).length).toBeGreaterThan(40);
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
        const t = translate('de', translations);

        expect(t('meetings.title')).toBe('Besprechungen');
        expect(t('meetings.cancel')).toBe(messages.de['meetings.cancel']);
        expect(useTranslation().tc('meetings.show.hours', 1)).toBe('1 Std.');
        expect(errorText(t, new MeetingRefusal(0, {}, ''))).toBe('Kein Netz.');
    });

    it('falls back to English for a language it lacks', () => {
        for (const locale of [undefined, 'fr', 'constructor', '__proto__']) {
            expect(translate(locale)('meetings.cancel')).toBe('Cancel');
        }
    });
});
