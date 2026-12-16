// The wording of the toasts the meetings show after a change. The application shows them with every page, so it loads
// these few texts with every page; the rest of the wording comes with the meetings' pages.
const en = {
    'meetings.toasts.scheduled': 'Meeting scheduled.',
    'meetings.toasts.invited': 'Invited.',
    'meetings.toasts.removed': 'Taken out of the meeting.',
    'meetings.toasts.left': 'You left the meeting.',
    'meetings.toasts.ended': 'Meeting ended for everyone.',
    'meetings.toasts.ended_by_host': 'The meeting has ended.',
    'meetings.toasts.link_copied': 'Guest link copied.',
    'meetings.toasts.link_made': 'Guest link created. The browser didn’t let it be copied: copy it from the field.',
    'meetings.toasts.admitted': 'Guest let in.',
    'meetings.toasts.turned_away': 'Guest turned away.',
    'meetings.toasts.consent_given': 'Consent given.',
    'meetings.toasts.consent_withdrawn': 'Consent withdrawn.',
    'meetings.toasts.declined': 'Call declined.',
    'meetings.toasts.calling': 'Calling…',
    'meetings.toasts.refused': ':reason',
};

export type ToastKey = keyof typeof en;

const de: Record<ToastKey, string> = {
    'meetings.toasts.scheduled': 'Meeting geplant.',
    'meetings.toasts.invited': 'Eingeladen.',
    'meetings.toasts.removed': 'Aus dem Meeting genommen.',
    'meetings.toasts.left': 'Du hast das Meeting verlassen.',
    'meetings.toasts.ended': 'Meeting für alle beendet.',
    'meetings.toasts.ended_by_host': 'Das Meeting ist beendet.',
    'meetings.toasts.link_copied': 'Gastlink kopiert.',
    'meetings.toasts.link_made': 'Gastlink erstellt. Der Browser ließ ihn nicht kopieren: Kopiere ihn aus dem Feld.',
    'meetings.toasts.admitted': 'Gast hereingelassen.',
    'meetings.toasts.turned_away': 'Gast abgewiesen.',
    'meetings.toasts.consent_given': 'Zustimmung gegeben.',
    'meetings.toasts.consent_withdrawn': 'Zustimmung zurückgezogen.',
    'meetings.toasts.declined': 'Anruf abgelehnt.',
    'meetings.toasts.calling': 'Es klingelt…',
    'meetings.toasts.refused': ':reason',
};

export const toasts: Record<string, Record<ToastKey, string>> = { en, de };
