import { usePage } from '@inertiajs/react';

import { toasts } from './toasts';

type Translations = { [key: string]: string | Translations };

// The meetings' own wording. An application overrides any of it under the same key in the translations it shares
// with every page, and adds a language the same way.
const en = {
    ...toasts.en,
    'meetings.title': 'Meetings',
    'meetings.description': 'Huddles, scheduled meetings and calls with people, AI agents and guests.',
    'meetings.cancel': 'Cancel',
    'meetings.close': 'Close',
    'meetings.loading': 'Loading…',
    'meetings.someone': 'Someone',
    'meetings.guest': 'Guest',
    'meetings.agent': 'AI',
    'meetings.you': 'You',
    'meetings.shelves.label': 'Which meetings',
    'meetings.shelves.open': 'Upcoming',
    'meetings.shelves.running': 'Running now',
    'meetings.shelves.past': 'Past',
    'meetings.kinds.instant': 'Huddle',
    'meetings.kinds.scheduled': 'Meeting',
    'meetings.kinds.call': 'Call',
    'meetings.untitled_call': 'Call from :name',
    'meetings.untitled_huddle': 'Huddle of :name',
    'meetings.empty.open': 'No upcoming meetings',
    'meetings.empty.running': 'Nothing is running right now',
    'meetings.empty.past': 'No past meetings',
    'meetings.empty.description': 'Schedule a meeting, or start a huddle in a conversation of the chat.',
    'meetings.more': 'Older meetings',
    'meetings.open': 'Open',
    'meetings.join': 'Join',
    'meetings.running': 'Running',
    'meetings.ended': 'Ended',
    'meetings.not_started': 'Not started',
    'meetings.when.none': 'No time set',
    'meetings.when.from': 'from :start',
    'meetings.when.range': ':start – :end',
    'meetings.call.open': 'Call',
    'meetings.call.title': 'Call someone',
    'meetings.call.description':
        'It rings for them on every page and on their phone until they answer, for 45 seconds.',
    'meetings.call.whom': 'Whom to call',
    'meetings.schedule.open': 'Schedule meeting',
    'meetings.schedule.title': 'Schedule a meeting',
    'meetings.schedule.description': 'Everyone you invite finds it in their meetings and gets its chat.',
    'meetings.schedule.name': 'Title',
    'meetings.schedule.starts_at': 'Starts',
    'meetings.schedule.ends_at': 'Ends',
    'meetings.schedule.allows_guests': 'Hosts may invite guests by link',
    'meetings.schedule.submit': 'Schedule',
    'meetings.people.label': 'Invite',
    'meetings.people.placeholder': 'Search people and agents',
    'meetings.people.none': 'Nobody found',
    'meetings.people.remove': 'Remove :name',
    'meetings.show.participants': 'Participants',
    'meetings.show.participants_description': 'Who takes part. Hosts invite, let guests in and end the meeting.',
    'meetings.show.devices': 'Camera and microphone',
    'meetings.show.devices_description': 'Check how you look and sound before you join.',
    'meetings.show.guests': 'Guests',
    'meetings.show.guests_description': 'People without an account join by a link and wait until a host lets them in.',
    'meetings.show.consents': 'Recording and transcript',
    'meetings.show.consents_description': 'Nothing is recorded or written down without the consent of everyone in it.',
    'meetings.show.host': 'Host',
    'meetings.show.member': 'Participant',
    'meetings.show.present': 'In the room',
    'meetings.show.invite': 'Invite',
    'meetings.show.remove': 'Take :name out',
    'meetings.show.leave': 'Leave meeting',
    'meetings.show.end': 'End for everyone',
    'meetings.show.end_confirm': 'End the meeting for everyone? Nobody can join it afterwards.',
    'meetings.show.guest_link': 'Copy guest link',
    'meetings.show.guest_link_hours': 'Valid for',
    'meetings.show.hours_one': ':count hour',
    'meetings.show.hours_other': ':count hours',
    'meetings.show.no_guests': 'No guests yet.',
    'meetings.guests.waiting': 'Waiting',
    'meetings.guests.admitted': 'Let in',
    'meetings.guests.turned_away': 'Turned away',
    'meetings.guests.ended': 'Meeting ended',
    'meetings.guests.admit': 'Let :name in',
    'meetings.guests.turn_away': 'Turn :name away',
    'meetings.guests.let_in': 'Let in',
    'meetings.guests.send_away': 'Turn away',
    'meetings.consents.recording': 'I agree to being recorded',
    'meetings.consents.transcript': 'I agree to what I say being written down',
    'meetings.devices.camera': 'Camera',
    'meetings.devices.microphone': 'Microphone',
    'meetings.devices.camera_on': 'Turn camera on',
    'meetings.devices.camera_off': 'Turn camera off',
    'meetings.devices.microphone_on': 'Turn microphone on',
    'meetings.devices.microphone_off': 'Turn microphone off',
    'meetings.devices.denied': 'The browser may not use camera or microphone. Allow it in the address bar.',
    'meetings.devices.none': 'No camera or microphone found.',
    'meetings.devices.preview': 'Your camera',
    'meetings.devices.level': 'Microphone level',
    'meetings.room.label': 'Meeting room',
    'meetings.room.connecting': 'Connecting…',
    'meetings.room.reconnecting': 'Connection lost. Reconnecting…',
    'meetings.room.alone': 'You are the only one here.',
    'meetings.room.screen_on': 'Share screen',
    'meetings.room.screen_off': 'Stop sharing',
    'meetings.room.screen_of': 'Screen of :name',
    'meetings.room.own_screen': 'Your screen',
    'meetings.room.chat': 'Chat',
    'meetings.room.people': 'People',
    'meetings.room.waiting': 'In the lobby: :names',
    'meetings.room.show_waiting': 'Show',
    'meetings.room.hide_panel': 'Hide panel',
    'meetings.room.leave': 'Leave',
    'meetings.room.muted': ':name is muted',
    'meetings.room.speaking': ':name is speaking',
    'meetings.room.no_chat': 'This meeting has no chat for you.',
    'meetings.room.first_message': 'The call’s chat begins with the first message.',
    'meetings.room.message': 'Message',
    'meetings.room.send': 'Send',
    'meetings.room.failed': 'Could not join the room.',
    'meetings.room.retry': 'Try again',
    'meetings.ringing.title': 'Incoming call',
    'meetings.ringing.from': ':name is calling',
    'meetings.ringing.accept': 'Accept',
    'meetings.ringing.decline': 'Decline',
    'meetings.banner.label': 'Running meetings',
    'meetings.banner.one': ':title is running',
    'meetings.banner.other': ':count meetings are running',
    'meetings.badge_one': ':count meeting running',
    'meetings.badge_other': ':count meetings running',
    'meetings.huddle.start': 'Start huddle',
    'meetings.huddle.join': 'Join huddle',
    'meetings.lobby.title': 'Join :title',
    'meetings.lobby.untitled': 'Join the meeting',
    'meetings.lobby.description': 'Give your name. A host lets you in.',
    'meetings.lobby.name': 'Your name',
    'meetings.lobby.consent':
        'I have read the privacy notice and agree that my name, sound and picture are shared with the meeting.',
    'meetings.lobby.ask': 'Ask to join',
    'meetings.lobby.waiting': 'Waiting for a host to let you in…',
    'meetings.lobby.turned_away': 'A host didn’t let you in.',
    'meetings.lobby.ended': 'This meeting has ended.',
    'meetings.lobby.expired': 'This link has expired. Ask the host for a new one.',
    'meetings.lobby.left': 'You left the meeting. You can close this page.',
    'meetings.errors.member_invalid': 'Choose a person or an agent.',
    'meetings.errors.member_unreachable': 'Choose people and agents you may invite.',
    'meetings.errors.call_to_oneself': 'Choose someone else to call.',
    'meetings.errors.too_many_invited': 'Invite at most 100 people and agents at a time.',
    'meetings.errors.context_incomplete': 'Give the kind and the key of the record together.',
    'meetings.errors.ends_before_start': 'Choose an end after the start.',
    'meetings.errors.guest_name_invalid': 'Enter your name, at most 80 characters.',
    'meetings.errors.guest_consent_required': 'Confirm that you read the privacy notice.',
    'meetings.errors.guest_link_duration': 'A guest link lasts between 1 and 168 hours.',
    'meetings.errors.consent_kind_invalid': 'Choose recording or transcript.',
    'meetings.errors.answer_invalid': 'Choose accept or decline.',
    'meetings.errors.only_hosts': 'Only a host of this meeting can do that.',
    'meetings.errors.meeting_ended': 'This meeting has ended.',
    'meetings.errors.call_declined': 'You declined this call.',
    'meetings.errors.call_not_ringing': 'This call isn’t ringing for you any more.',
    'meetings.errors.guests_not_allowed': 'This meeting doesn’t let guests in.',
    'meetings.errors.guest_waiting': 'A host hasn’t let you in yet.',
    'meetings.errors.guest_turned_away': 'A host didn’t let you in.',
    'meetings.errors.guest_link_expired': 'This link has expired. Ask the host for a new one.',
    'meetings.errors.last_host': 'A meeting keeps at least one host.',
    'meetings.errors.network': 'No connection. Try again in a moment.',
    'meetings.errors.forbidden': 'You may not do that.',
    'meetings.errors.not_found': 'This meeting isn’t there, or you don’t take part in it.',
    'meetings.errors.too_many': 'Too many requests. Wait a moment.',
    'meetings.errors.unknown': 'Something went wrong. Try again.',
};

export type MessageKey = keyof typeof en;

const de: Record<MessageKey, string> = {
    ...toasts.de,
    'meetings.title': 'Meetings',
    'meetings.description': 'Huddles, geplante Meetings und Anrufe mit Menschen, KI-Agenten und Gästen.',
    'meetings.cancel': 'Abbrechen',
    'meetings.close': 'Schließen',
    'meetings.loading': 'Lädt…',
    'meetings.someone': 'Jemand',
    'meetings.guest': 'Gast',
    'meetings.agent': 'KI',
    'meetings.you': 'Du',
    'meetings.shelves.label': 'Welche Meetings',
    'meetings.shelves.open': 'Anstehend',
    'meetings.shelves.running': 'Läuft gerade',
    'meetings.shelves.past': 'Vergangen',
    'meetings.kinds.instant': 'Huddle',
    'meetings.kinds.scheduled': 'Meeting',
    'meetings.kinds.call': 'Anruf',
    'meetings.untitled_call': 'Anruf von :name',
    'meetings.untitled_huddle': 'Huddle von :name',
    'meetings.empty.open': 'Keine anstehenden Meetings',
    'meetings.empty.running': 'Gerade läuft nichts',
    'meetings.empty.past': 'Keine vergangenen Meetings',
    'meetings.empty.description': 'Plane ein Meeting oder starte ein Huddle in einer Unterhaltung des Chats.',
    'meetings.more': 'Ältere Meetings',
    'meetings.open': 'Öffnen',
    'meetings.join': 'Beitreten',
    'meetings.running': 'Läuft',
    'meetings.ended': 'Beendet',
    'meetings.not_started': 'Nicht begonnen',
    'meetings.when.none': 'Ohne Zeit',
    'meetings.when.from': 'ab :start',
    'meetings.when.range': ':start – :end',
    'meetings.call.open': 'Anrufen',
    'meetings.call.title': 'Jemanden anrufen',
    'meetings.call.description':
        'Es klingelt bei der Person auf jeder Seite und auf dem Handy, bis sie abnimmt, 45 Sekunden lang.',
    'meetings.call.whom': 'Wen anrufen',
    'meetings.schedule.open': 'Meeting planen',
    'meetings.schedule.title': 'Ein Meeting planen',
    'meetings.schedule.description': 'Alle, die du einlädst, finden es in ihren Meetings und bekommen seinen Chat.',
    'meetings.schedule.name': 'Titel',
    'meetings.schedule.starts_at': 'Beginn',
    'meetings.schedule.ends_at': 'Ende',
    'meetings.schedule.allows_guests': 'Die Leitung darf Gäste per Link einladen',
    'meetings.schedule.submit': 'Planen',
    'meetings.people.label': 'Einladen',
    'meetings.people.placeholder': 'Menschen und Agenten suchen',
    'meetings.people.none': 'Niemand gefunden',
    'meetings.people.remove': ':name entfernen',
    'meetings.show.participants': 'Teilnehmende',
    'meetings.show.participants_description':
        'Wer teilnimmt. Die Leitung lädt ein, lässt Gäste herein und beendet das Meeting.',
    'meetings.show.devices': 'Kamera und Mikrofon',
    'meetings.show.devices_description': 'Prüfe vor dem Beitreten, wie du aussiehst und klingst.',
    'meetings.show.guests': 'Gäste',
    'meetings.show.guests_description':
        'Menschen ohne Konto kommen über einen Link und warten, bis die Leitung sie hereinlässt.',
    'meetings.show.consents': 'Aufzeichnung und Mitschrift',
    'meetings.show.consents_description': 'Nichts wird aufgezeichnet oder mitgeschrieben ohne die Zustimmung aller.',
    'meetings.show.host': 'Leitung',
    'meetings.show.member': 'Teilnehmer',
    'meetings.show.present': 'Im Raum',
    'meetings.show.invite': 'Einladen',
    'meetings.show.remove': ':name herausnehmen',
    'meetings.show.leave': 'Meeting verlassen',
    'meetings.show.end': 'Für alle beenden',
    'meetings.show.end_confirm': 'Das Meeting für alle beenden? Danach kann niemand mehr beitreten.',
    'meetings.show.guest_link': 'Gastlink kopieren',
    'meetings.show.guest_link_hours': 'Gültig für',
    'meetings.show.hours_one': ':count Stunde',
    'meetings.show.hours_other': ':count Stunden',
    'meetings.show.no_guests': 'Noch keine Gäste.',
    'meetings.guests.waiting': 'Wartet',
    'meetings.guests.admitted': 'Hereingelassen',
    'meetings.guests.turned_away': 'Abgewiesen',
    'meetings.guests.ended': 'Meeting beendet',
    'meetings.guests.admit': ':name hereinlassen',
    'meetings.guests.turn_away': ':name abweisen',
    'meetings.guests.let_in': 'Hereinlassen',
    'meetings.guests.send_away': 'Abweisen',
    'meetings.consents.recording': 'Ich bin mit einer Aufzeichnung einverstanden',
    'meetings.consents.transcript': 'Ich bin einverstanden, dass mitgeschrieben wird, was ich sage',
    'meetings.devices.camera': 'Kamera',
    'meetings.devices.microphone': 'Mikrofon',
    'meetings.devices.camera_on': 'Kamera einschalten',
    'meetings.devices.camera_off': 'Kamera ausschalten',
    'meetings.devices.microphone_on': 'Mikrofon einschalten',
    'meetings.devices.microphone_off': 'Mikrofon ausschalten',
    'meetings.devices.denied': 'Der Browser darf Kamera oder Mikrofon nicht nutzen. Erlaube es in der Adressleiste.',
    'meetings.devices.none': 'Keine Kamera und kein Mikrofon gefunden.',
    'meetings.devices.preview': 'Deine Kamera',
    'meetings.devices.level': 'Mikrofonpegel',
    'meetings.room.label': 'Meeting-Raum',
    'meetings.room.connecting': 'Verbinde…',
    'meetings.room.reconnecting': 'Verbindung verloren. Verbinde neu…',
    'meetings.room.alone': 'Du bist allein hier.',
    'meetings.room.screen_on': 'Bildschirm teilen',
    'meetings.room.screen_off': 'Teilen beenden',
    'meetings.room.screen_of': 'Bildschirm von :name',
    'meetings.room.own_screen': 'Dein Bildschirm',
    'meetings.room.chat': 'Chat',
    'meetings.room.people': 'Personen',
    'meetings.room.waiting': 'Im Warteraum: :names',
    'meetings.room.show_waiting': 'Anzeigen',
    'meetings.room.hide_panel': 'Seitenleiste ausblenden',
    'meetings.room.leave': 'Verlassen',
    'meetings.room.muted': ':name ist stumm',
    'meetings.room.speaking': ':name spricht',
    'meetings.room.no_chat': 'Dieses Meeting hat keinen Chat für dich.',
    'meetings.room.first_message': 'Der Chat des Anrufs beginnt mit der ersten Nachricht.',
    'meetings.room.message': 'Nachricht',
    'meetings.room.send': 'Senden',
    'meetings.room.failed': 'Der Raum ließ sich nicht betreten.',
    'meetings.room.retry': 'Nochmal versuchen',
    'meetings.ringing.title': 'Eingehender Anruf',
    'meetings.ringing.from': ':name ruft an',
    'meetings.ringing.accept': 'Annehmen',
    'meetings.ringing.decline': 'Ablehnen',
    'meetings.banner.label': 'Laufende Meetings',
    'meetings.banner.one': ':title läuft',
    'meetings.banner.other': ':count Meetings laufen',
    'meetings.badge_one': ':count Meeting läuft',
    'meetings.badge_other': ':count Meetings laufen',
    'meetings.huddle.start': 'Huddle starten',
    'meetings.huddle.join': 'Huddle beitreten',
    'meetings.lobby.title': ':title beitreten',
    'meetings.lobby.untitled': 'Dem Meeting beitreten',
    'meetings.lobby.description': 'Gib deinen Namen an. Die Leitung lässt dich herein.',
    'meetings.lobby.name': 'Dein Name',
    'meetings.lobby.consent':
        'Ich habe den Datenschutzhinweis gelesen und bin einverstanden, dass mein Name, Ton und Bild mit dem Meeting geteilt werden.',
    'meetings.lobby.ask': 'Beitritt anfragen',
    'meetings.lobby.waiting': 'Warte, bis die Leitung dich hereinlässt…',
    'meetings.lobby.turned_away': 'Die Leitung hat dich nicht hereingelassen.',
    'meetings.lobby.ended': 'Dieses Meeting ist beendet.',
    'meetings.lobby.expired': 'Dieser Link ist abgelaufen. Bitte die Leitung um einen neuen.',
    'meetings.lobby.left': 'Du hast das Meeting verlassen. Du kannst diese Seite schließen.',
    'meetings.errors.member_invalid': 'Wähle eine Person oder einen Agenten.',
    'meetings.errors.member_unreachable': 'Wähle Menschen und Agenten, die du einladen darfst.',
    'meetings.errors.call_to_oneself': 'Wähle jemand anderen zum Anrufen.',
    'meetings.errors.too_many_invited': 'Lade höchstens 100 Menschen und Agenten auf einmal ein.',
    'meetings.errors.context_incomplete': 'Gib Art und Schlüssel des Datensatzes zusammen an.',
    'meetings.errors.ends_before_start': 'Wähle ein Ende nach dem Beginn.',
    'meetings.errors.guest_name_invalid': 'Gib deinen Namen an, höchstens 80 Zeichen.',
    'meetings.errors.guest_consent_required': 'Bestätige, dass du den Datenschutzhinweis gelesen hast.',
    'meetings.errors.guest_link_duration': 'Ein Gastlink gilt zwischen 1 und 168 Stunden.',
    'meetings.errors.consent_kind_invalid': 'Wähle Aufzeichnung oder Mitschrift.',
    'meetings.errors.answer_invalid': 'Wähle annehmen oder ablehnen.',
    'meetings.errors.only_hosts': 'Das kann nur die Leitung dieses Meetings.',
    'meetings.errors.meeting_ended': 'Dieses Meeting ist beendet.',
    'meetings.errors.call_declined': 'Du hast diesen Anruf abgelehnt.',
    'meetings.errors.call_not_ringing': 'Dieser Anruf klingelt nicht mehr für dich.',
    'meetings.errors.guests_not_allowed': 'Dieses Meeting lässt keine Gäste herein.',
    'meetings.errors.guest_waiting': 'Die Leitung hat dich noch nicht hereingelassen.',
    'meetings.errors.guest_turned_away': 'Die Leitung hat dich nicht hereingelassen.',
    'meetings.errors.guest_link_expired': 'Dieser Link ist abgelaufen. Bitte die Leitung um einen neuen.',
    'meetings.errors.last_host': 'Ein Meeting behält mindestens eine Person in der Leitung.',
    'meetings.errors.network': 'Keine Verbindung. Versuch es gleich noch einmal.',
    'meetings.errors.forbidden': 'Das darfst du nicht.',
    'meetings.errors.not_found': 'Dieses Meeting gibt es nicht, oder du nimmst nicht daran teil.',
    'meetings.errors.too_many': 'Zu viele Anfragen. Warte einen Moment.',
    'meetings.errors.unknown': 'Etwas ist schiefgegangen. Versuch es noch einmal.',
};

export const messages: Record<string, Record<MessageKey, string>> = { en, de };

function shared(translations: Translations | undefined, key: string): string | undefined {
    let found: string | Translations | undefined = translations;

    for (const segment of key.split('.')) {
        found = typeof found === 'object' ? found[segment] : undefined;
    }

    return typeof found === 'string' ? found : undefined;
}

export type Translate = (key: MessageKey, replace?: Record<string, string | number>) => string;

export function useTranslation() {
    const { locale, translations } = usePage<{ locale?: string; translations?: Translations }>().props;
    // Laravel names locales with an underscore ("pt_BR"), BCP 47 with a hyphen ("pt-BR"): the language comes first.
    const language = locale?.split(/[-_]/)[0] || 'en';
    const t: Translate = (key, replace = {}) =>
        (shared(translations, key) ?? (Object.hasOwn(messages, language) ? messages[language] : en)[key]).replace(
            /:(\w+)/g,
            (placeholder, name: string) => (Object.hasOwn(replace, name) ? String(replace[name]) : placeholder),
        );

    return {
        locale: language,
        t,
        /** The text for `count` of something: `key_one` for one, `key_other` for any other number. */
        tc: (key: string, count: number) => t(`${key}_${count === 1 ? 'one' : 'other'}` as MessageKey, { count }),
    };
}

// The server answers in English, the sentences its `MESSAGES` list by name; the page shows each in the reader's
// language. A sentence it doesn't know, such as one the application translated already, it shows as it came.
const byServerText: Record<string, MessageKey> = Object.fromEntries(
    Object.entries(en)
        .filter(([key]) => key.startsWith('meetings.errors.'))
        .map(([key, text]) => [text.replaceAll('’', "'"), key as MessageKey]),
);

/** What went wrong, in the reader's language: the first field's error, or why the request was refused. */
export function errorText(
    t: Translate,
    reason: { status: number; errors: Record<string, string[]>; message: string } | string,
): string {
    if (typeof reason === 'string') {
        const key = byServerText[reason];
        return key ? t(key) : reason;
    }
    const first = Object.values(reason.errors)[0]?.[0];
    if (first) {
        return errorText(t, first);
    }
    if (reason.message && byServerText[reason.message]) {
        return t(byServerText[reason.message]);
    }
    switch (reason.status) {
        case 0:
            return t('meetings.errors.network');
        case 403:
            return t('meetings.errors.forbidden');
        case 404:
            return t('meetings.errors.not_found');
        case 410:
            return t('meetings.errors.guest_link_expired');
        case 429:
            return t('meetings.errors.too_many');
        default:
            return t('meetings.errors.unknown');
    }
}
