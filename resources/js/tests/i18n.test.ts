import { usePage } from '@inertiajs/react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { MeetingRefusal } from '../vendor/meetings/api';
import { errorText, type MessageKey, messages, useTranslation } from '../vendor/meetings/i18n';
import source from '../../../src/messages.rs?raw';

function translate(locale: string | undefined, translations?: object) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, translations } } as unknown as ReturnType<typeof usePage>);
    return useTranslation().t;
}

/** The server's messages, by name, as `src/messages.rs` lists them; the tools' descriptions aren't shown here. */
function serverMessages(): [string, string][] {
    return [...source.matchAll(/^\s+([A-Z_]+) = "((?:[^"\\]|\\.)*)";/gm)]
        .filter(([, name]) => !name.startsWith('TOOL_'))
        .map(([, name, text]) => [name.toLowerCase(), text]);
}

describe('the wording', () => {
    it('has every text in German and English, and no empty one', () => {
        expect(Object.keys(messages.de).sort()).toEqual(Object.keys(messages.en).sort());
        for (const locale of ['de', 'en']) {
            for (const [key, text] of Object.entries(messages[locale])) {
                expect(text.trim(), `${locale}: ${key}`).not.toBe('');
            }
        }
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

    it('takes the application’s wording over its own, and falls back to English for a language it lacks', () => {
        expect(translate('de', { meetings: { title: 'Besprechungen' } })('meetings.title')).toBe('Besprechungen');
        for (const locale of [undefined, 'fr', 'constructor', '__proto__']) {
            expect(translate(locale)('meetings.cancel')).toBe('Cancel');
        }
    });
});
