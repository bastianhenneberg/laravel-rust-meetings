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
    'meetings.toasts.declined': 'Call declined.',
    'meetings.toasts.calling': 'Calling…',
    'meetings.toasts.call_ended': 'Call ended.',
    'meetings.toasts.call_ended_by': ':name ended the call.',
    'meetings.toasts.call_declined': ':name declined the call.',
    'meetings.toasts.call_missed': ':name didn’t answer.',
    'meetings.toasts.recording_allowed': 'This meeting may be recorded now. Nothing is recorded yet.',
    'meetings.toasts.recording_disallowed': 'This meeting may not be recorded any more.',
    'meetings.toasts.recording_started': 'Recording started. Everyone in the room is asked whether they agree.',
    'meetings.toasts.recording_stopped': 'Recording stopped.',
    'meetings.toasts.recording_unavailable': 'Recording isn’t possible right now. It is tried again every few minutes.',
    'meetings.toasts.consent_given': 'You agreed to be recorded.',
    'meetings.toasts.consent_declined': 'You aren’t recorded.',
    'meetings.toasts.consent_withdrawn':
        'Consent withdrawn. You aren’t recorded any more, and what was recorded of you in this meeting is deleted.',
    'meetings.toasts.recording_resumed': 'The recording goes on: the media server is back.',
    'meetings.toasts.recording_deleted': 'Recording deleted.',
    'meetings.toasts.withdrawn_on_request': 'Consent withdrawn on request. What was recorded of them is deleted.',
    'meetings.toasts.transcript_given': 'You agreed that what you say is written down.',
    'meetings.toasts.transcript_declined': 'Nothing you say is written down.',
    'meetings.toasts.transcript_withdrawn':
        'Consent withdrawn. Nothing you say is written down any more, and your lines in this meeting are deleted.',
    'meetings.toasts.transcript_deleted': 'Transcript deleted.',
    'meetings.toasts.ringtone_on': 'Calls ring with sound.',
    'meetings.toasts.ringtone_off': 'Calls ring without sound.',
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
    'meetings.toasts.declined': 'Anruf abgelehnt.',
    'meetings.toasts.calling': 'Es klingelt…',
    'meetings.toasts.call_ended': 'Anruf beendet.',
    'meetings.toasts.call_ended_by': ':name hat den Anruf beendet.',
    'meetings.toasts.call_declined': ':name hat den Anruf abgelehnt.',
    'meetings.toasts.call_missed': ':name hat nicht abgenommen.',
    'meetings.toasts.recording_allowed': 'Dieses Meeting darf jetzt aufgenommen werden. Noch läuft keine Aufnahme.',
    'meetings.toasts.recording_disallowed': 'Dieses Meeting darf nicht mehr aufgenommen werden.',
    'meetings.toasts.recording_started': 'Aufnahme gestartet. Alle im Raum werden gefragt, ob sie zustimmen.',
    'meetings.toasts.recording_stopped': 'Aufnahme beendet.',
    'meetings.toasts.recording_unavailable':
        'Die Aufnahme ist gerade nicht möglich. Sie wird alle paar Minuten erneut versucht.',
    'meetings.toasts.consent_given': 'Du hast zugestimmt, aufgenommen zu werden.',
    'meetings.toasts.consent_declined': 'Du wirst nicht aufgenommen.',
    'meetings.toasts.consent_withdrawn':
        'Einwilligung widerrufen. Du wirst nicht mehr aufgenommen, und was in diesem Meeting von dir aufgenommen wurde, wird gelöscht.',
    'meetings.toasts.recording_resumed': 'Die Aufnahme geht weiter: Der Medienserver ist wieder da.',
    'meetings.toasts.recording_deleted': 'Aufnahme gelöscht.',
    'meetings.toasts.withdrawn_on_request':
        'Einwilligung auf Wunsch widerrufen. Was von der Person aufgenommen wurde, wird gelöscht.',
    'meetings.toasts.transcript_given': 'Du hast zugestimmt, dass aufgeschrieben wird, was du sagst.',
    'meetings.toasts.transcript_declined': 'Nichts von dir wird aufgeschrieben.',
    'meetings.toasts.transcript_withdrawn':
        'Einwilligung widerrufen. Nichts von dir wird mehr aufgeschrieben, und deine Zeilen in diesem Meeting werden gelöscht.',
    'meetings.toasts.transcript_deleted': 'Mitschrift gelöscht.',
    'meetings.toasts.ringtone_on': 'Anrufe klingeln mit Ton.',
    'meetings.toasts.ringtone_off': 'Anrufe klingeln ohne Ton.',
    'meetings.toasts.refused': ':reason',
};

export const toasts: Record<string, Record<ToastKey, string>> = { en, de };
