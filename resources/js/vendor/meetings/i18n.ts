import { usePage } from '@inertiajs/react';
import { createContext, useContext } from 'react';

import { toasts } from './toasts';

type Translations = { [key: string]: string | Translations };

// The meetings' own wording. An application overrides any of it under the same key in the translations it shares
// with every page, and adds a language the same way.
const en = {
    ...toasts.en,
    'meetings.title': 'Meetings',
    'meetings.description': 'Huddles, scheduled meetings and calls with people, AI agents and guests.',
    'meetings.cancel': 'Cancel',
    'meetings.loading': 'Loading…',
    'meetings.someone': 'Someone',
    'meetings.guest': 'Guest',
    'meetings.agent': 'AI',
    'meetings.you': 'You',
    'meetings.shelves.label': 'Which meetings',
    'meetings.shelves.open': 'Open',
    'meetings.shelves.running': 'Running now',
    'meetings.shelves.past': 'Past',
    'meetings.shelves.calls': 'Calls',
    'meetings.kinds.instant': 'Huddle',
    'meetings.kinds.scheduled': 'Meeting',
    'meetings.kinds.call': 'Call',
    'meetings.untitled_call': 'Call from :name',
    'meetings.untitled_huddle': 'Huddle of :name',
    'meetings.empty.open': 'No open meetings',
    'meetings.empty.running': 'Nothing is running right now',
    'meetings.empty.past': 'No past meetings',
    'meetings.empty.description': 'Schedule a meeting, or start a huddle in a conversation of the chat.',
    'meetings.more': 'Older meetings',
    'meetings.join': 'Join',
    'meetings.running': 'Running',
    'meetings.ended': 'Ended',
    'meetings.when.none': 'No time set',
    'meetings.when.from': 'from :start',
    'meetings.when.range': ':start – :end',
    'meetings.call.open': 'Call',
    'meetings.call.title': 'Call someone',
    'meetings.call.description':
        'It rings for them on every page and on their phone until they answer, for 45 seconds.',
    'meetings.call.whom': 'Whom to call',
    'meetings.call.declined': ':name declined',
    'meetings.call.missed': ':name didn’t answer',
    'meetings.call.hung_up': 'You hung up before :name answered',
    'meetings.call.unanswered_description': 'The call is over. You can try again.',
    'meetings.call.again': 'Call again',
    'meetings.calls.title': 'Calls',
    'meetings.calls.description': 'Whom you called, who called you, and what you missed.',
    'meetings.calls.none': 'No calls yet',
    'meetings.calls.none_description': 'Your calls appear here, also those you missed.',
    'meetings.calls.new': 'New',
    'meetings.calls.call': 'Call :name',
    'meetings.calls.older': 'Older calls',
    'meetings.calls.incoming.accepted': 'Incoming call',
    'meetings.calls.incoming.declined': 'Declined by you',
    'meetings.calls.incoming.missed': 'Missed call',
    'meetings.calls.incoming.ringing': 'Calling you now',
    'meetings.calls.outgoing.accepted': 'Outgoing call',
    'meetings.calls.outgoing.declined': 'Outgoing call, declined',
    'meetings.calls.outgoing.missed': 'Outgoing call, not answered',
    'meetings.calls.outgoing.ringing': 'Ringing now',
    'meetings.settings.ringtone': 'Ring with sound',
    'meetings.schedule.open': 'Schedule meeting',
    'meetings.schedule.title': 'Schedule a meeting',
    'meetings.schedule.description': 'Everyone you invite finds it in their meetings and gets its chat.',
    'meetings.schedule.name': 'Title',
    'meetings.schedule.starts_at': 'Starts',
    'meetings.schedule.ends_at': 'Ends',
    'meetings.schedule.allows_guests': 'Hosts may invite guests by link',
    'meetings.schedule.allows_recording':
        'Hosts may record the sound or a transcript; everyone is asked for their own consent',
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
    'meetings.show.recording': 'Recording',
    'meetings.show.recording_description':
        'A host may record the sound of this meeting, or write down what is said. You alone decide about each.',
    'meetings.show.host': 'Host',
    'meetings.show.present': 'In the room',
    'meetings.show.invite': 'Invite',
    'meetings.show.remove': 'Take :name out',
    'meetings.show.leave': 'Leave the meeting',
    'meetings.show.leave_confirm': 'Leave the meeting? Only a host can invite you again.',
    'meetings.show.leave_alone':
        'You are alone – end the meeting or leave it open? Left open, it stays open until its planned end, without you.',
    'meetings.show.leave_open': 'Leave it open',
    'meetings.show.end_meeting': 'End the meeting',
    'meetings.show.end': 'End for everyone',
    'meetings.show.end_confirm': 'End the meeting for everyone? Nobody can join it afterwards.',
    'meetings.show.guest_link': 'Copy guest link',
    'meetings.show.guest_link_hours': 'Valid for',
    'meetings.show.guest_link_made': 'The guest link, to copy yourself',
    'meetings.show.hours_one': ':count hour',
    'meetings.show.hours_other': ':count hours',
    'meetings.show.no_guests': 'No guests yet.',
    'meetings.guests.waiting': 'Waiting',
    'meetings.guests.admitted': 'Let in',
    'meetings.guests.turned_away': 'Turned away',
    'meetings.guests.taken_out': 'Taken out',
    'meetings.guests.ended': 'Meeting ended',
    'meetings.guests.admit': 'Let :name in',
    'meetings.guests.turn_away': 'Turn :name away',
    'meetings.guests.let_in': 'Let in',
    'meetings.guests.send_away': 'Turn away',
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
    'meetings.devices.speaker': 'Speaker',
    'meetings.devices.none_of_kind': 'None found',
    'meetings.devices.unnamed': 'Device :number',
    'meetings.devices.switch_failed': 'The device could not be switched. Is another app using it?',
    'meetings.room.label': 'Meeting room',
    'meetings.room.connecting': 'Connecting…',
    'meetings.room.reconnecting': 'Connection lost. Reconnecting…',
    'meetings.room.alone': 'You are the only one here.',
    'meetings.room.ringing': 'Ringing :name…',
    'meetings.room.hang_up': 'Hang up',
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
    'meetings.room.no_chat': 'This meeting has no chat for you.',
    'meetings.room.first_message': 'The call’s chat begins with the first message.',
    'meetings.room.message': 'Message',
    'meetings.room.send': 'Send',
    'meetings.room.failed': 'Could not join the room.',
    'meetings.room.blocked':
        "Sound and picture don't get through to the media server. This network probably only lets web pages through. In another network, such as your phone's, it may work.",
    'meetings.room.retry': 'Try again',
    'meetings.room.lost': 'The connection broke off.',
    'meetings.room.reconnect': 'Reconnect',
    'meetings.room.raise_hand': 'Raise hand',
    'meetings.room.lower_hand': 'Lower hand',
    'meetings.room.hand_raised': ':name raised their hand',
    'meetings.room.hands': 'Hands raised: :names',
    'meetings.room.react': 'React',
    'meetings.room.reactions': 'Reactions',
    'meetings.room.react_with': 'React with :reaction',
    'meetings.room.reacted': ':name reacts with :reaction',
    'meetings.room.speaker_view': 'Speaker view',
    'meetings.room.devices': 'Devices',
    'meetings.room.pages': 'Pages of the tiles',
    'meetings.room.page': 'Page :page of :pages',
    'meetings.room.previous_page': 'Previous page',
    'meetings.room.next_page': 'Next page',
    'meetings.room.audio_blocked': 'Your browser holds the sound back until you allow it.',
    'meetings.room.start_audio': 'Turn sound on',
    'meetings.recording.running': 'This meeting is being recorded',
    'meetings.recording.over': 'The recording has ended.',
    'meetings.recording.question': 'May we record you?',
    'meetings.recording.explained':
        'Everything your microphone hears is recorded. It’s your choice: without your consent you aren’t recorded and can still take part, and you can withdraw it at any time.',
    'meetings.recording.agree': 'I agree',
    'meetings.recording.decline': 'I don’t agree',
    'meetings.recording.given': 'You agreed to be recorded.',
    'meetings.recording.declined': 'You didn’t agree, so you aren’t recorded.',
    'meetings.recording.withdrawn':
        'You withdrew your consent. You aren’t recorded, and what was recorded of you in this meeting is marked for deletion.',
    'meetings.recording.unanswered': 'You weren’t recorded: you didn’t agree to it.',
    'meetings.recording.withdraw': 'Withdraw consent',
    'meetings.recording.change': 'Change answer',
    'meetings.recording.privacy_notice': 'Open the privacy notice',
    'meetings.recording.recorded': 'Being recorded',
    'meetings.recording.start': 'Start recording',
    'meetings.recording.stop': 'Stop recording',
    'meetings.recording.interrupted':
        'The recording is interrupted: the media server isn’t recording right now. It goes on as soon as it is back.',
    'meetings.recording.records.title': 'What to record',
    'meetings.recording.records.description':
        'Everyone in the room is asked only about what you choose, and only who agrees is recorded.',
    'meetings.recording.records.sound': 'Sound',
    'meetings.recording.records.sound_explained': 'The sound of everyone who agrees, to listen to.',
    'meetings.recording.records.transcript': 'Transcript',
    'meetings.recording.records.transcript_explained':
        'What everyone who agrees says, written down on this server. No sound is kept.',
    'meetings.recording.records.sound_and_transcript': 'Sound and transcript',
    'meetings.recording.records.sound_and_transcript_explained': 'Both; everyone agrees to each on its own.',
    'meetings.transcript.title': 'Transcripts',
    'meetings.transcript.description':
        'What was said, written down on this server under each speaker’s name. Who was in the room while it ran may read, search and download it; hosts delete it.',
    'meetings.transcript.question': 'May we write down what you say?',
    'meetings.transcript.explained':
        'What your microphone hears is written down on this server, with your name and the time; nothing is sent elsewhere. It’s your choice: without your consent nothing you say is written down, and you can withdraw it at any time.',
    'meetings.transcript.given': 'You agreed that what you say is written down.',
    'meetings.transcript.declined': 'You didn’t agree, so nothing you say is written down.',
    'meetings.transcript.withdrawn':
        'You withdrew your consent. Nothing you say is written down, and your lines in this meeting’s transcripts are deleted.',
    'meetings.transcript.unanswered': 'Nothing you said was written down: you didn’t agree to it.',
    'meetings.transcript.transcribed': 'Transcript',
    'meetings.transcript.running': 'What is said here is being written down',
    'meetings.transcript.running_both': 'This meeting is being recorded and written down',
    'meetings.transcript.ready': 'The transcript of “:title” is ready.',
    'meetings.transcript.ready_untitled': 'The transcript of your conversation is ready.',
    'meetings.transcript.states.writing': 'Being written',
    'meetings.transcript.states.ready': 'Ready',
    'meetings.transcript.waiting_one': ':count part is still being written down.',
    'meetings.transcript.waiting_other': ':count parts are still being written down.',
    'meetings.transcript.missing_one': ':count part couldn’t be written down.',
    'meetings.transcript.missing_other': ':count parts couldn’t be written down.',
    'meetings.transcript.speakers': 'Speaking: :names',
    'meetings.transcript.read': 'Read',
    'meetings.transcript.search': 'Search',
    'meetings.transcript.search_in': 'Search in this transcript',
    'meetings.transcript.search_all': 'Search all transcripts',
    'meetings.transcript.nothing_found': 'No line has these words.',
    'meetings.transcript.no_lines': 'Nothing has been written down yet.',
    'meetings.transcript.none': 'There are no transcripts that you may read.',
    'meetings.transcript.delete': 'Delete transcript',
    'meetings.transcript.delete_confirm': 'The transcript of :when and all its lines are deleted for good.',
    'meetings.transcript.all': 'Transcripts',
    'meetings.transcript.all_description':
        'The transcripts of every meeting you may read, the newest first, and a search through them.',
    'meetings.transcript.more': 'More lines',
    'meetings.transcript.older': 'Older transcripts',
    'meetings.kept.title': 'Recordings',
    'meetings.kept.description':
        'The sound of each recording, mixed from everyone who agreed. Who was in the room while it ran may listen to it; hosts download and delete it.',
    'meetings.kept.none': 'Nothing has been recorded yet.',
    'meetings.kept.states.recording': 'Running',
    'meetings.kept.states.processing': 'Being processed',
    'meetings.kept.states.ready': 'Ready',
    'meetings.kept.states.empty': 'Nothing kept',
    'meetings.kept.empty': 'Nobody who agreed was recorded, or every consent was withdrawn.',
    'meetings.kept.missing_parts': 'A part is missing: the media server didn’t deliver it.',
    'meetings.kept.recorded': 'Recorded: :names',
    'meetings.kept.deleted_at': 'Deleted on :date',
    'meetings.kept.listen': 'Recording of :when',
    'meetings.kept.download': 'Download',
    'meetings.kept.delete': 'Delete',
    'meetings.kept.delete_title': 'Delete recording',
    'meetings.kept.delete_confirm': 'The recording of :when and all its files are deleted for good.',
    'meetings.kept.withdraw_for': 'Delete on request',
    'meetings.kept.withdraw_for_label': 'Delete what was recorded of :name on their request',
    'meetings.kept.withdraw_for_confirm':
        'The consent of :name is withdrawn on their request: what was recorded of them in this meeting is deleted, and the rest is mixed anew.',
    'meetings.kept.all': 'All recordings',
    'meetings.kept.all_description': 'The recordings of every meeting, the newest first, until they are deleted.',
    'meetings.kept.meeting': 'Meeting :name',
    'meetings.kept.older': 'Older recordings',
    'meetings.ringing.title': 'Incoming call',
    'meetings.ringing.from': ':name is calling',
    'meetings.ringing.accept': 'Accept',
    'meetings.ringing.decline': 'Decline',
    'meetings.banner.label': 'Running meetings',
    'meetings.banner.one': ':title is running',
    'meetings.banner.other': ':count meetings are running',
    'meetings.huddle.start': 'Start huddle',
    'meetings.huddle.join': 'Join huddle',
    'meetings.lobby.title': 'Join :title',
    'meetings.lobby.untitled': 'Join the meeting',
    'meetings.lobby.description': 'Give your name. A host lets you in.',
    'meetings.lobby.name': 'Your name',
    'meetings.lobby.consent':
        'I have read the privacy notice and agree that my name, sound and picture are shared with the meeting.',
    'meetings.lobby.consent_without_notice': 'I agree that my name, sound and picture are shared with the meeting.',
    'meetings.lobby.recording':
        'If this meeting is recorded, everything my microphone hears may be recorded. I can join without agreeing and withdraw at any time.',
    'meetings.lobby.transcript':
        'If this meeting is written down, what I say may be written down on this server. I can join without agreeing and withdraw at any time.',
    'meetings.lobby.ask': 'Ask to join',
    'meetings.lobby.waiting': 'Waiting for a host to let you in…',
    'meetings.lobby.turned_away': 'A host didn’t let you in.',
    'meetings.lobby.ended': 'This meeting has ended.',
    'meetings.lobby.expired': 'This link has expired. Ask the host for a new one.',
    'meetings.lobby.left': 'You left the meeting. You can close this page.',
    'meetings.lobby.taken_out': 'A host took you out of the meeting. You can close this page.',
    'meetings.errors.member_invalid': 'Choose a person or an agent.',
    'meetings.errors.member_unreachable': 'Choose people and agents you may invite.',
    'meetings.errors.call_to_oneself': 'Choose someone else to call.',
    'meetings.errors.too_many_invited': 'Invite at most 100 people and agents at a time.',
    'meetings.errors.context_incomplete': 'Give the kind and the key of the record together.',
    'meetings.errors.ends_before_start': 'Choose an end after the start.',
    'meetings.errors.starts_too_late': 'Choose a start at most 12 months from now.',
    'meetings.errors.lasts_too_long': 'Choose an end at most 24 hours after the start.',
    'meetings.errors.guest_name_invalid': 'Enter your name, at most 80 characters.',
    'meetings.errors.guest_consent_required': 'Agree that your name, sound and picture are shared with the meeting.',
    'meetings.errors.guest_link_duration': 'A guest link lasts between 1 and 168 hours.',
    'meetings.errors.consent_kind_invalid': 'Choose recording or transcript.',
    'meetings.errors.answer_invalid': 'Choose accept or decline.',
    'meetings.errors.only_hosts': 'Only a host of this meeting can do that.',
    'meetings.errors.only_the_person': 'Only the person themselves can do that, not an agent.',
    'meetings.errors.meeting_ended': 'This meeting has ended.',
    'meetings.errors.call_declined': 'You declined this call.',
    'meetings.errors.call_not_ringing': 'This call isn’t ringing for you any more.',
    'meetings.errors.guests_not_allowed': 'This meeting doesn’t let guests in.',
    'meetings.errors.guest_waiting': 'A host hasn’t let you in yet.',
    'meetings.errors.guest_turned_away': 'A host didn’t let you in.',
    'meetings.errors.guest_link_expired': 'This link has expired. Ask the host for a new one.',
    'meetings.errors.last_host': 'A meeting keeps at least one host.',
    'meetings.errors.recording_not_allowed': 'This meeting was scheduled without recording.',
    'meetings.errors.recording_not_set_up': 'Recording isn’t possible right now.',
    'meetings.errors.meeting_not_started': 'Nobody has joined this meeting yet.',
    'meetings.errors.recording_running': 'Stop the recording before you delete it.',
    'meetings.errors.attendee_invalid': 'Choose a person, an agent or a guest.',
    'meetings.errors.records_invalid': 'Choose sound, transcript or both.',
    'meetings.errors.query_too_long': 'Search for at most 200 characters.',
    'meetings.errors.name_search_invalid': 'Search for a name of at most 100 characters.',
    'meetings.errors.transcripts_not_set_up': 'Transcripts aren’t possible right now.',
    'meetings.errors.transcript_running': 'Stop the recording before you delete its transcript.',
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
    'meetings.loading': 'Lädt…',
    'meetings.someone': 'Jemand',
    'meetings.guest': 'Gast',
    'meetings.agent': 'KI',
    'meetings.you': 'Du',
    'meetings.shelves.label': 'Welche Meetings',
    'meetings.shelves.open': 'Offen',
    'meetings.shelves.running': 'Läuft gerade',
    'meetings.shelves.past': 'Vergangen',
    'meetings.shelves.calls': 'Anrufe',
    'meetings.kinds.instant': 'Huddle',
    'meetings.kinds.scheduled': 'Meeting',
    'meetings.kinds.call': 'Anruf',
    'meetings.untitled_call': 'Anruf von :name',
    'meetings.untitled_huddle': 'Huddle von :name',
    'meetings.empty.open': 'Keine offenen Meetings',
    'meetings.empty.running': 'Gerade läuft nichts',
    'meetings.empty.past': 'Keine vergangenen Meetings',
    'meetings.empty.description': 'Plane ein Meeting oder starte ein Huddle in einer Unterhaltung des Chats.',
    'meetings.more': 'Ältere Meetings',
    'meetings.join': 'Beitreten',
    'meetings.running': 'Läuft',
    'meetings.ended': 'Beendet',
    'meetings.when.none': 'Ohne Zeit',
    'meetings.when.from': 'ab :start',
    'meetings.when.range': ':start – :end',
    'meetings.call.open': 'Anrufen',
    'meetings.call.title': 'Jemanden anrufen',
    'meetings.call.description':
        'Es klingelt bei der Person auf jeder Seite und auf dem Handy, bis sie abnimmt, 45 Sekunden lang.',
    'meetings.call.whom': 'Wen anrufen',
    'meetings.call.declined': ':name hat abgelehnt',
    'meetings.call.missed': ':name hat nicht abgenommen',
    'meetings.call.hung_up': 'Du hast aufgelegt, bevor :name abgenommen hat',
    'meetings.call.unanswered_description': 'Der Anruf ist beendet. Du kannst es noch einmal versuchen.',
    'meetings.call.again': 'Nochmal anrufen',
    'meetings.calls.title': 'Anrufe',
    'meetings.calls.description': 'Wen du angerufen hast, wer dich angerufen hat und was du verpasst hast.',
    'meetings.calls.none': 'Noch keine Anrufe',
    'meetings.calls.none_description': 'Hier stehen deine Anrufe, auch die verpassten.',
    'meetings.calls.new': 'Neu',
    'meetings.calls.call': ':name anrufen',
    'meetings.calls.older': 'Ältere Anrufe',
    'meetings.calls.incoming.accepted': 'Eingehender Anruf',
    'meetings.calls.incoming.declined': 'Von dir abgelehnt',
    'meetings.calls.incoming.missed': 'Verpasster Anruf',
    'meetings.calls.incoming.ringing': 'Ruft dich gerade an',
    'meetings.calls.outgoing.accepted': 'Ausgehender Anruf',
    'meetings.calls.outgoing.declined': 'Ausgehender Anruf, abgelehnt',
    'meetings.calls.outgoing.missed': 'Ausgehender Anruf, nicht angenommen',
    'meetings.calls.outgoing.ringing': 'Klingelt gerade',
    'meetings.settings.ringtone': 'Mit Ton klingeln',
    'meetings.schedule.open': 'Meeting planen',
    'meetings.schedule.title': 'Ein Meeting planen',
    'meetings.schedule.description': 'Alle, die du einlädst, finden es in ihren Meetings und bekommen seinen Chat.',
    'meetings.schedule.name': 'Titel',
    'meetings.schedule.starts_at': 'Beginn',
    'meetings.schedule.ends_at': 'Ende',
    'meetings.schedule.allows_guests': 'Die Leitung darf Gäste per Link einladen',
    'meetings.schedule.allows_recording':
        'Die Leitung darf den Ton aufnehmen oder mitschreiben; jede Person wird um ihre Zustimmung gefragt',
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
    'meetings.show.recording': 'Aufnahme',
    'meetings.show.recording_description':
        'Die Leitung darf den Ton dieses Meetings aufnehmen oder mitschreiben, was gesagt wird. Über beides entscheidest nur du.',
    'meetings.show.host': 'Leitung',
    'meetings.show.present': 'Im Raum',
    'meetings.show.invite': 'Einladen',
    'meetings.show.remove': ':name herausnehmen',
    'meetings.show.leave': 'Meeting verlassen',
    'meetings.show.leave_confirm': 'Das Meeting verlassen? Nur die Leitung kann dich wieder einladen.',
    'meetings.show.leave_alone':
        'Du bist allein – Meeting beenden oder offen lassen? Offen bleibt es bis zu seinem geplanten Ende, aber ohne dich.',
    'meetings.show.leave_open': 'Offen lassen',
    'meetings.show.end_meeting': 'Meeting beenden',
    'meetings.show.end': 'Für alle beenden',
    'meetings.show.end_confirm': 'Das Meeting für alle beenden? Danach kann niemand mehr beitreten.',
    'meetings.show.guest_link': 'Gastlink kopieren',
    'meetings.show.guest_link_hours': 'Gültig für',
    'meetings.show.guest_link_made': 'Der Gastlink, zum selbst Kopieren',
    'meetings.show.hours_one': ':count Stunde',
    'meetings.show.hours_other': ':count Stunden',
    'meetings.show.no_guests': 'Noch keine Gäste.',
    'meetings.guests.waiting': 'Wartet',
    'meetings.guests.admitted': 'Hereingelassen',
    'meetings.guests.turned_away': 'Abgewiesen',
    'meetings.guests.taken_out': 'Herausgenommen',
    'meetings.guests.ended': 'Meeting beendet',
    'meetings.guests.admit': ':name hereinlassen',
    'meetings.guests.turn_away': ':name abweisen',
    'meetings.guests.let_in': 'Hereinlassen',
    'meetings.guests.send_away': 'Abweisen',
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
    'meetings.devices.speaker': 'Lautsprecher',
    'meetings.devices.none_of_kind': 'Keins gefunden',
    'meetings.devices.unnamed': 'Gerät :number',
    'meetings.devices.switch_failed': 'Das Gerät ließ sich nicht wechseln. Nutzt es gerade eine andere App?',
    'meetings.room.label': 'Meeting-Raum',
    'meetings.room.connecting': 'Verbinde…',
    'meetings.room.reconnecting': 'Verbindung verloren. Verbinde neu…',
    'meetings.room.alone': 'Du bist allein hier.',
    'meetings.room.ringing': 'Es klingelt bei :name…',
    'meetings.room.hang_up': 'Auflegen',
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
    'meetings.room.no_chat': 'Dieses Meeting hat keinen Chat für dich.',
    'meetings.room.first_message': 'Der Chat des Anrufs beginnt mit der ersten Nachricht.',
    'meetings.room.message': 'Nachricht',
    'meetings.room.send': 'Senden',
    'meetings.room.failed': 'Der Raum ließ sich nicht betreten.',
    'meetings.room.blocked':
        'Ton und Bild kommen nicht zum Medienserver durch. Vermutlich lässt dieses Netz nur Web-Seiten zu. In einem anderen Netz, etwa über das Handy, kann es klappen.',
    'meetings.room.retry': 'Nochmal versuchen',
    'meetings.room.lost': 'Die Verbindung ist abgebrochen.',
    'meetings.room.reconnect': 'Neu verbinden',
    'meetings.room.raise_hand': 'Hand heben',
    'meetings.room.lower_hand': 'Hand senken',
    'meetings.room.hand_raised': ':name hebt die Hand',
    'meetings.room.hands': 'Hand gehoben: :names',
    'meetings.room.react': 'Reagieren',
    'meetings.room.reactions': 'Reaktionen',
    'meetings.room.react_with': 'Mit :reaction reagieren',
    'meetings.room.reacted': ':name reagiert mit :reaction',
    'meetings.room.speaker_view': 'Sprecheransicht',
    'meetings.room.devices': 'Geräte',
    'meetings.room.pages': 'Seiten der Kacheln',
    'meetings.room.page': 'Seite :page von :pages',
    'meetings.room.previous_page': 'Vorherige Seite',
    'meetings.room.next_page': 'Nächste Seite',
    'meetings.room.audio_blocked': 'Dein Browser hält den Ton zurück, bis du ihn erlaubst.',
    'meetings.room.start_audio': 'Ton einschalten',
    'meetings.recording.running': 'Aufnahme läuft',
    'meetings.recording.over': 'Aufnahme beendet.',
    'meetings.recording.question': 'Dürfen wir dich aufnehmen?',
    'meetings.recording.explained':
        'Es wird alles aufgenommen, was dein Mikrofon hört. Das ist freiwillig: Ohne deine Zustimmung wirst du nicht aufgenommen und nimmst trotzdem teil. Widerrufen kannst du jederzeit.',
    'meetings.recording.agree': 'Ich stimme zu',
    'meetings.recording.decline': 'Ich stimme nicht zu',
    'meetings.recording.given': 'Du hast zugestimmt, aufgenommen zu werden.',
    'meetings.recording.declined': 'Du hast nicht zugestimmt und wirst nicht aufgenommen.',
    'meetings.recording.withdrawn':
        'Du hast deine Einwilligung widerrufen. Du wirst nicht aufgenommen, und was in diesem Meeting von dir aufgenommen wurde, ist zum Löschen vorgemerkt.',
    'meetings.recording.unanswered': 'Du wurdest nicht aufgenommen: Du hast nicht zugestimmt.',
    'meetings.recording.withdraw': 'Einwilligung widerrufen',
    'meetings.recording.change': 'Antwort ändern',
    'meetings.recording.privacy_notice': 'Datenschutzhinweis öffnen',
    'meetings.recording.recorded': 'Wird aufgenommen',
    'meetings.recording.start': 'Aufnahme starten',
    'meetings.recording.stop': 'Aufnahme beenden',
    'meetings.recording.interrupted':
        'Die Aufnahme ist gestört: Der Medienserver nimmt gerade nicht auf. Sie geht weiter, sobald er wieder da ist.',
    'meetings.recording.records.title': 'Was aufnehmen',
    'meetings.recording.records.description':
        'Alle im Raum werden nur nach dem gefragt, was du wählst, und nur wer zustimmt, wird aufgenommen.',
    'meetings.recording.records.sound': 'Ton',
    'meetings.recording.records.sound_explained': 'Der Ton aller, die zustimmen, zum Anhören.',
    'meetings.recording.records.transcript': 'Mitschrift',
    'meetings.recording.records.transcript_explained':
        'Was alle sagen, die zustimmen, auf diesem Server aufgeschrieben. Kein Ton bleibt.',
    'meetings.recording.records.sound_and_transcript': 'Ton und Mitschrift',
    'meetings.recording.records.sound_and_transcript_explained': 'Beides; jede Person stimmt jedem einzeln zu.',
    'meetings.transcript.title': 'Mitschriften',
    'meetings.transcript.description':
        'Was gesagt wurde, auf diesem Server unter dem Namen der sprechenden Person aufgeschrieben. Wer im Raum war, während sie lief, darf sie lesen, durchsuchen und herunterladen; die Leitung löscht sie.',
    'meetings.transcript.question': 'Dürfen wir aufschreiben, was du sagst?',
    'meetings.transcript.explained':
        'Was dein Mikrofon hört, wird auf diesem Server mit deinem Namen und der Uhrzeit aufgeschrieben; nichts geht woandershin. Du entscheidest: Ohne deine Zustimmung wird nichts von dir aufgeschrieben, und du kannst sie jederzeit widerrufen.',
    'meetings.transcript.given': 'Du hast zugestimmt, dass aufgeschrieben wird, was du sagst.',
    'meetings.transcript.declined': 'Du hast nicht zugestimmt, darum wird nichts von dir aufgeschrieben.',
    'meetings.transcript.withdrawn':
        'Du hast deine Einwilligung widerrufen. Nichts von dir wird aufgeschrieben, und deine Zeilen in den Mitschriften dieses Meetings werden gelöscht.',
    'meetings.transcript.unanswered': 'Nichts von dir wurde aufgeschrieben: Du hast nicht zugestimmt.',
    'meetings.transcript.transcribed': 'Mitschrift',
    'meetings.transcript.running': 'Was hier gesagt wird, wird mitgeschrieben',
    'meetings.transcript.running_both': 'Dieses Meeting wird aufgenommen und mitgeschrieben',
    'meetings.transcript.ready': 'Die Mitschrift von „:title“ ist fertig.',
    'meetings.transcript.ready_untitled': 'Die Mitschrift eures Gesprächs ist fertig.',
    'meetings.transcript.states.writing': 'Wird geschrieben',
    'meetings.transcript.states.ready': 'Fertig',
    'meetings.transcript.waiting_one': ':count Teil wird noch aufgeschrieben.',
    'meetings.transcript.waiting_other': ':count Teile werden noch aufgeschrieben.',
    'meetings.transcript.missing_one': ':count Teil ließ sich nicht aufschreiben.',
    'meetings.transcript.missing_other': ':count Teile ließen sich nicht aufschreiben.',
    'meetings.transcript.speakers': 'Es sprechen: :names',
    'meetings.transcript.read': 'Lesen',
    'meetings.transcript.search': 'Suchen',
    'meetings.transcript.search_in': 'In dieser Mitschrift suchen',
    'meetings.transcript.search_all': 'Alle Mitschriften durchsuchen',
    'meetings.transcript.nothing_found': 'Keine Zeile enthält diese Wörter.',
    'meetings.transcript.no_lines': 'Noch ist nichts aufgeschrieben.',
    'meetings.transcript.none': 'Es gibt keine Mitschriften, die du lesen darfst.',
    'meetings.transcript.delete': 'Mitschrift löschen',
    'meetings.transcript.delete_confirm': 'Die Mitschrift vom :when wird mit allen Zeilen endgültig gelöscht.',
    'meetings.transcript.all': 'Mitschriften',
    'meetings.transcript.all_description':
        'Die Mitschriften aller Meetings, die du lesen darfst, die neuesten zuerst, und eine Suche darin.',
    'meetings.transcript.more': 'Weitere Zeilen',
    'meetings.transcript.older': 'Ältere Mitschriften',
    'meetings.kept.title': 'Aufnahmen',
    'meetings.kept.description':
        'Der Ton jeder Aufnahme, gemischt aus allen, die zugestimmt haben. Wer während der Aufnahme im Raum war, darf sie anhören; die Leitung lädt sie herunter und löscht sie.',
    'meetings.kept.none': 'Noch nichts aufgenommen.',
    'meetings.kept.states.recording': 'Läuft',
    'meetings.kept.states.processing': 'Wird verarbeitet',
    'meetings.kept.states.ready': 'Bereit',
    'meetings.kept.states.empty': 'Nichts aufbewahrt',
    'meetings.kept.empty':
        'Niemand, der zugestimmt hat, wurde aufgenommen, oder alle Einwilligungen wurden widerrufen.',
    'meetings.kept.missing_parts': 'Ein Teil fehlt: Der Medienserver hat ihn nicht geliefert.',
    'meetings.kept.recorded': 'Aufgenommen: :names',
    'meetings.kept.deleted_at': 'Wird am :date gelöscht',
    'meetings.kept.listen': 'Aufnahme vom :when',
    'meetings.kept.download': 'Herunterladen',
    'meetings.kept.delete': 'Löschen',
    'meetings.kept.delete_title': 'Aufnahme löschen',
    'meetings.kept.delete_confirm': 'Die Aufnahme vom :when wird mit allen Dateien endgültig gelöscht.',
    'meetings.kept.withdraw_for': 'Auf Wunsch löschen',
    'meetings.kept.withdraw_for_label': 'Was von :name aufgenommen wurde, auf Wunsch löschen',
    'meetings.kept.withdraw_for_confirm':
        'Die Einwilligung von :name wird auf Wunsch widerrufen: Was in diesem Meeting von dieser Person aufgenommen wurde, wird gelöscht, und der Rest wird neu gemischt.',
    'meetings.kept.all': 'Alle Aufnahmen',
    'meetings.kept.all_description': 'Die Aufnahmen aller Meetings, die neuesten zuerst, bis sie gelöscht werden.',
    'meetings.kept.meeting': 'Meeting :name',
    'meetings.kept.older': 'Ältere Aufnahmen',
    'meetings.ringing.title': 'Eingehender Anruf',
    'meetings.ringing.from': ':name ruft an',
    'meetings.ringing.accept': 'Annehmen',
    'meetings.ringing.decline': 'Ablehnen',
    'meetings.banner.label': 'Laufende Meetings',
    'meetings.banner.one': ':title läuft',
    'meetings.banner.other': ':count Meetings laufen',
    'meetings.huddle.start': 'Huddle starten',
    'meetings.huddle.join': 'Huddle beitreten',
    'meetings.lobby.title': ':title beitreten',
    'meetings.lobby.untitled': 'Dem Meeting beitreten',
    'meetings.lobby.description': 'Geben Sie Ihren Namen an. Die Leitung lässt Sie herein.',
    'meetings.lobby.name': 'Ihr Name',
    'meetings.lobby.consent':
        'Ich habe den Datenschutzhinweis gelesen und bin einverstanden, dass mein Name, Ton und Bild mit dem Meeting geteilt werden.',
    'meetings.lobby.consent_without_notice':
        'Ich bin einverstanden, dass mein Name, Ton und Bild mit dem Meeting geteilt werden.',
    'meetings.lobby.recording':
        'Wird dieses Meeting aufgenommen, darf alles aufgenommen werden, was mein Mikrofon hört. Freiwillig: Ich kann auch ohne Zustimmung beitreten und jederzeit widerrufen.',
    'meetings.lobby.transcript':
        'Wird dieses Meeting mitgeschrieben, darf auf diesem Server aufgeschrieben werden, was ich sage. Ich kann ohne Zustimmung teilnehmen und sie jederzeit widerrufen.',
    'meetings.lobby.ask': 'Beitritt anfragen',
    'meetings.lobby.waiting': 'Warten Sie, bis die Leitung Sie hereinlässt…',
    'meetings.lobby.turned_away': 'Die Leitung hat Sie nicht hereingelassen.',
    'meetings.lobby.ended': 'Dieses Meeting ist beendet.',
    'meetings.lobby.expired': 'Dieser Link ist abgelaufen. Bitten Sie die Leitung um einen neuen.',
    'meetings.lobby.left': 'Sie haben das Meeting verlassen. Sie können diese Seite schließen.',
    'meetings.lobby.taken_out': 'Die Leitung hat Sie aus dem Meeting genommen. Sie können diese Seite schließen.',
    'meetings.errors.member_invalid': 'Wähle eine Person oder einen Agenten.',
    'meetings.errors.member_unreachable': 'Wähle Menschen und Agenten, die du einladen darfst.',
    'meetings.errors.call_to_oneself': 'Wähle jemand anderen zum Anrufen.',
    'meetings.errors.too_many_invited': 'Lade höchstens 100 Menschen und Agenten auf einmal ein.',
    'meetings.errors.context_incomplete': 'Gib Art und Schlüssel des Datensatzes zusammen an.',
    'meetings.errors.ends_before_start': 'Wähle ein Ende nach dem Beginn.',
    'meetings.errors.starts_too_late': 'Wähle einen Beginn höchstens 12 Monate ab heute.',
    'meetings.errors.lasts_too_long': 'Wähle ein Ende höchstens 24 Stunden nach dem Beginn.',
    'meetings.errors.guest_name_invalid': 'Geben Sie Ihren Namen an, höchstens 80 Zeichen.',
    'meetings.errors.guest_consent_required':
        'Stimmen Sie zu, dass Ihr Name, Ton und Bild mit dem Meeting geteilt werden.',
    'meetings.errors.guest_link_duration': 'Ein Gastlink gilt zwischen 1 und 168 Stunden.',
    'meetings.errors.consent_kind_invalid': 'Wähle Aufnahme oder Mitschrift.',
    'meetings.errors.answer_invalid': 'Wähle annehmen oder ablehnen.',
    'meetings.errors.only_hosts': 'Das kann nur die Leitung dieses Meetings.',
    'meetings.errors.only_the_person': 'Das kann nur die Person selbst, kein Agent.',
    'meetings.errors.meeting_ended': 'Dieses Meeting ist beendet.',
    'meetings.errors.call_declined': 'Du hast diesen Anruf abgelehnt.',
    'meetings.errors.call_not_ringing': 'Dieser Anruf klingelt nicht mehr für dich.',
    'meetings.errors.guests_not_allowed': 'Dieses Meeting lässt keine Gäste herein.',
    'meetings.errors.guest_waiting': 'Die Leitung hat Sie noch nicht hereingelassen.',
    'meetings.errors.guest_turned_away': 'Die Leitung hat Sie nicht hereingelassen.',
    'meetings.errors.guest_link_expired': 'Dieser Link ist abgelaufen. Bitten Sie die Leitung um einen neuen.',
    'meetings.errors.last_host': 'Ein Meeting behält mindestens eine Person in der Leitung.',
    'meetings.errors.recording_not_allowed': 'Dieses Meeting wurde ohne Aufnahme geplant.',
    'meetings.errors.recording_not_set_up': 'Die Aufnahme ist gerade nicht möglich.',
    'meetings.errors.meeting_not_started': 'Bisher ist niemand in diesem Meeting.',
    'meetings.errors.recording_running': 'Beende die Aufnahme, bevor du sie löschst.',
    'meetings.errors.attendee_invalid': 'Wähle eine Person, einen Agenten oder einen Gast.',
    'meetings.errors.records_invalid': 'Wähle Ton, Mitschrift oder beides.',
    'meetings.errors.query_too_long': 'Suche nach höchstens 200 Zeichen.',
    'meetings.errors.name_search_invalid': 'Suche nach einem Namen mit höchstens 100 Zeichen.',
    'meetings.errors.transcripts_not_set_up': 'Mitschriften sind gerade nicht möglich.',
    'meetings.errors.transcript_running': 'Beende die Aufnahme, bevor du ihre Mitschrift löschst.',
    'meetings.errors.network': 'Keine Verbindung. Versuche es gleich noch einmal.',
    'meetings.errors.forbidden': 'Das darfst du nicht.',
    'meetings.errors.not_found': 'Dieses Meeting gibt es nicht, oder du nimmst nicht daran teil.',
    'meetings.errors.too_many': 'Zu viele Anfragen. Warte einen Moment.',
    'meetings.errors.unknown': 'Etwas ist schiefgegangen. Versuche es noch einmal.',
};

export const messages: Record<string, Record<MessageKey, string>> = { en, de };

// Members and guests share these texts, and German addresses a guest as “Sie”. An application overrides one of them
// under its key with `_guest`; the texts only guests see have no such second wording.
const deForGuests: Partial<Record<MessageKey, string>> = {
    'meetings.you': 'Sie',
    'meetings.devices.denied':
        'Der Browser darf Kamera oder Mikrofon nicht nutzen. Erlauben Sie es in der Adressleiste.',
    'meetings.devices.preview': 'Ihre Kamera',
    'meetings.room.alone': 'Sie sind allein hier.',
    'meetings.room.audio_blocked': 'Ihr Browser hält den Ton zurück, bis Sie ihn erlauben.',
    'meetings.recording.question': 'Dürfen wir Sie aufnehmen?',
    'meetings.recording.explained':
        'Es wird alles aufgenommen, was Ihr Mikrofon hört. Das ist freiwillig: Ohne Ihre Zustimmung werden Sie nicht aufgenommen und nehmen trotzdem teil. Widerrufen können Sie jederzeit.',
    'meetings.recording.given': 'Sie haben zugestimmt, aufgenommen zu werden.',
    'meetings.recording.declined': 'Sie haben nicht zugestimmt und werden nicht aufgenommen.',
    'meetings.recording.withdrawn':
        'Sie haben Ihre Einwilligung widerrufen. Sie werden nicht aufgenommen, und was in diesem Meeting von Ihnen aufgenommen wurde, ist zum Löschen vorgemerkt.',
    'meetings.recording.unanswered': 'Sie wurden nicht aufgenommen: Sie haben nicht zugestimmt.',
    'meetings.transcript.question': 'Dürfen wir aufschreiben, was Sie sagen?',
    'meetings.transcript.explained':
        'Was Ihr Mikrofon hört, wird auf diesem Server mit Ihrem Namen und der Uhrzeit aufgeschrieben; nichts geht woandershin. Sie entscheiden: Ohne Ihre Zustimmung wird nichts von Ihnen aufgeschrieben, und Sie können sie jederzeit widerrufen.',
    'meetings.transcript.given': 'Sie haben zugestimmt, dass aufgeschrieben wird, was Sie sagen.',
    'meetings.transcript.declined': 'Sie haben nicht zugestimmt, darum wird nichts von Ihnen aufgeschrieben.',
    'meetings.transcript.withdrawn':
        'Sie haben Ihre Einwilligung widerrufen. Nichts von Ihnen wird aufgeschrieben, und Ihre Zeilen in den Mitschriften dieses Meetings werden gelöscht.',
    'meetings.transcript.unanswered': 'Nichts von Ihnen wurde aufgeschrieben: Sie haben nicht zugestimmt.',
    'meetings.errors.network': 'Keine Verbindung. Versuchen Sie es gleich noch einmal.',
    'meetings.errors.forbidden': 'Das dürfen Sie nicht.',
    'meetings.errors.not_found': 'Dieses Meeting gibt es nicht, oder Sie nehmen nicht daran teil.',
    'meetings.errors.too_many': 'Zu viele Anfragen. Warten Sie einen Moment.',
    'meetings.errors.unknown': 'Etwas ist schiefgegangen. Versuchen Sie es noch einmal.',
};

export const messagesForGuests: Record<string, Partial<Record<MessageKey, string>>> = { de: deForGuests };

/** Whether the reader is a guest, whom the texts address as one. */
export const ReaderIsGuest = createContext(false);

function shared(translations: Translations | undefined, key: string): string | undefined {
    // laravel-rust-localization 0.9 shares every text by its whole key, earlier versions by groups.
    const whole = translations?.[key];
    if (typeof whole === 'string') {
        return whole;
    }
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
    const isGuest = useContext(ReaderIsGuest);
    const forGuest = (key: MessageKey) =>
        isGuest ? (shared(translations, `${key}_guest`) ?? messagesForGuests[language]?.[key]) : undefined;
    const t: Translate = (key, replace = {}) =>
        (
            forGuest(key) ??
            shared(translations, key) ??
            (Object.hasOwn(messages, language) ? messages[language] : en)[key]
        ).replace(/:(\w+)/g, (placeholder, name: string) =>
            Object.hasOwn(replace, name) ? String(replace[name]) : placeholder,
        );

    return {
        locale: language,
        t,
        /** The text for `count` of something: `key_one` for one, `key_other` for any other number. */
        tc: (key: string, count: number) => t(`${key}_${count === 1 ? 'one' : 'other'}` as MessageKey, { count }),
    };
}

// The server answers in the request's language. An English sentence of its messages the page shows in the reader's
// language; one it doesn't know, such as one the server translated already, it shows as it came.
const byServerText: Record<string, MessageKey> = Object.fromEntries(
    Object.entries(en)
        .filter(([key]) => key.startsWith('meetings.errors.'))
        .map(([key, text]) => [text.replaceAll('’', "'"), key as MessageKey]),
);

// What the framework answers where nobody gave a reason, always in English: the status says it in the reader's language.
const WITHOUT_A_REASON = ['Forbidden', 'This action is unauthorized.', 'Invalid signature.', 'Conflict'];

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
    // Only a refusal gives its reason; any other status answers with words of the framework.
    if ([403, 409].includes(reason.status) && reason.message && !WITHOUT_A_REASON.includes(reason.message)) {
        return reason.message;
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
