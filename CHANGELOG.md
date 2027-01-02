# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org).

## Unreleased

The API, the routes, the pages and the tables are those of 0.17.4; there is nothing to do when upgrading.

### Changed

- CI's job Features lints the tests, too, not only the library, with every combination of the features
  (`scripts/check-features.sh`), so a break that only the tests of some of them show comes out at once.

## 0.17.4 – 2027-01-01

The API, the routes and the tables are those of 0.17.3.

### Upgrading

Raise the tag to `v0.17.4` and run `laravel meetings:ui`, which writes the page header anew.

### Fixed

- A long name of a meeting breaks within the title of its page and the guests' lobby instead of running out of the
  screen on a phone.

## 0.17.3 – 2027-01-01

The API, the routes, the pages and the tables are those of 0.17.2.

### Upgrading

Raise the tag to `v0.17.3`. An application that names laravel-rust-chat itself raises it to the tag `v0.11.1` in the same
step: with two tags, Cargo builds the chat twice, and the members of one aren't those of the other.

### Changed

- Built on laravel-rust-chat 0.11.1 (tag `v0.11.1`), so an application that raises the chat keeps one copy of it.

## 0.17.2 – 2026-12-31

The table `meeting_suspended_members` goes. Since 0.17.0 nothing reads it: the application answers who may be in
meetings.

### Upgrading

1. Raise the tag to `v0.17.2` and run `laravel migrate`: it drops `meeting_suspended_members` with its rows. 0.17.0 and
   0.17.1 still run on the database afterwards, 0.16.0 doesn't.
2. An application that comes from 0.16.0 raises to `v0.17.1` first, and to this version once that one runs: 0.16.0 asks
   the table whenever someone joins, and fails between the migration and the switch to the new release.
3. An application that wrote down nowhere else whom it suspended reads the table before it migrates: `admitted` has to
   know them.
4. A migration or a test of the application's own that uses the table: a migration keeps working when its name sorts
   before `2027_01_07_100000`, a test that looks into the table goes.

### Removed

- The table `meeting_suspended_members`.

## 0.17.1 – 2026-12-30

### Changed

- `RecheckRooms` takes fewer statements when many people lose the right at once: the jobs for the media server go into
  the queue together, and only who is in a room takes a statement of their own to leave it. It still has the media
  server take out everyone who may not be in a meeting that goes on, whether or not it reported them in the room.

## 0.17.0 – 2026-12-30

Whoever loses the right to use meetings leaves the room they are in, and switching meetings off ends every one that runs.
The package asks the application who may be in meetings, where it kept a list of who is suspended before: that list
could differ from what the application would answer.

### Upgrading

1. Raise the tag to `v0.17.0` and run `laravel meetings:ui`. There is no migration: `meeting_suspended_members` stays
   with its rows, unused, so that the release before still runs on the database, and goes with a later version. After a
   way back to 0.16.0, an account that was switched on again since is still suspended: switch it off and on once.
2. Implement `MeetingDirectory::admitted`: which of these members may be in meetings now, the answer
   `MeetingAccount::may` gives to `Use`. `reachable` can usually start from it.
3. Replace `suspend(member)` by `RecheckRooms::of(member).dispatch()` and drop `reinstate(member)`: `admitted` says who is
   back. Dispatch it, too, wherever someone loses the right to use meetings, and `RecheckRooms::everyone()` where a role
   loses it or the application switches meetings off.
4. An application that can switch meetings off mounts `media_server_routes` beside that switch and `attendee_routes`
   behind it, instead of `routes`.
5. A job `meetings.leave_rooms` that still waits in the queue is unknown to the new release and fails: let the queue run
   empty before the worker restarts.

### Added

- `MeetingDirectory::admitted`, a required method, asked when someone comes into a room, when a meeting needs another
  host, and by the job `RecheckRooms`.
- `RecheckRooms::of(member)` and `RecheckRooms::everyone()`: whoever may not be in meetings any more leaves every room.
- `attendee_routes` and `media_server_routes`, the two parts of `routes`.

### Changed

- A meeting that runs ends once nobody who takes part may be in meetings, where its guests stayed among themselves
  before, and a call ends once at most one who may be in it is left.
- `join` no longer answers `403` for a suspended member: the routes and tools ask `MeetingAccount::may` before it.

### Removed

- `suspend`, `reinstate`, `LeaveRooms`, `ACCOUNT_SUSPENDED` and its texts.

## 0.16.0 – 2026-12-30

Who the application switches off leaves the meeting they are in, too: ending someone's sessions doesn't end the media
server's connection.

### Upgrading

1. Raise the tag to `v0.16.0` and run `laravel migrate`: it adds `meeting_suspended_members`. Run
   `laravel meetings:ui`: the pages say why someone can't join.
2. Call `suspend(member)` where the application switches an account off, and `reinstate(member)` where it switches one
   on, in the same transaction and wherever it calls `ForgetMember` for a deleted one: for people and for agents.
   Without these calls nothing changes. Call `suspend` once for every account that is switched off already.
3. An application that keeps a log of the meetings' events may hear `HostReplaced` for an account that is switched off
   now, not only for a deleted one.

### Added

- `suspend(member)`: the job `LeaveRooms` takes the member out of every room that runs. A call that rings for them is
  missed, a call between two ends, and any other meeting goes on; where nobody else could host one, also before it
  begins, the person invited first hosts it, too. As long as they are suspended, `join` answers `403`, “Your account is
  switched off.”, and who comes with a token from before is taken out again. Their places, consents and recordings stay.
- `reinstate(member)` lets them back in. A job of their suspension that runs only then takes them out of nothing: who is
  switched off and on again before it ran stays in the room they are in.

### Fixed

- A call that is missed after its caller's account was deleted isn't noted as a missed call from whom it rang for.

## 0.15.0 – 2026-12-28

Calls and huddles can be recorded, with everyone's own consent, and a host can let a scheduled meeting be recorded after
all.

### Upgrading

1. Raise the tag to `v0.15.0` and run `laravel migrate`: it adds who started it to `meeting_transcripts`. Transcripts
   from before keep none; they are of scheduled meetings, whose hosts may delete them.
2. Run `laravel meetings:ui` and `laravel wayfinder:generate`.
3. Calls and huddles stay without recording until the application says
   `MeetingsServiceProvider::recording_calls_and_huddles()`. Check its privacy notice and the wording of the right to
   record first: they may say that calls and huddles are never recorded, or that only a host records. The notice should
   also say that a host may allow recording while a meeting runs. If it quotes the room's notice, that one reads “What is
   said here is being recorded” in English now, where it read “This meeting is being recorded”.
4. `start_recording`, its route and its tool answer `409` while a recording runs, where they answered with the running
   one before.
5. An application that keeps a log of the meetings' events adds `RecordingAllowed`; one that counts the tools finds 31
   instead of 29.

### Added

- `recording_calls_and_huddles()`: whoever takes part, is in the room and may `Record` starts recording a call or a
  huddle, and stops it, as does whoever hosts. Only who consents is recorded, as in a scheduled meeting. Whoever started
  it, and who may `ManageRecordings`, downloads and deletes it and its transcript and withdraws a consent on request.
- `allow_recording` and `disallow_recording`, `PUT` and `DELETE /{meeting}/recording/permission` and the tool
  `meeting_recording_allow`: a host who may record allows it in a scheduled meeting afterwards, in the room or on the
  meeting's page, and takes it back while nothing was recorded. Everyone who takes part hears `RecordingAllowed`.
- The tool `meeting_transcripts_list` lists every transcript the holder may read. It and the search say what kind of
  meeting each is of and when it was recorded (`TranscriptHit::kind`): a call and a huddle have no title.
- The room says that a recording runs and who started it, to everyone who may stop it.

### Changed

- One recording at a time says so: a second start answers `409`, “A recording is already running, started by Ada.”
- `RecordingUnavailable` and `RecordingResumed` reach who started the recording, too, not only the hosts.
- The room asks everyone while it is recorded, also who came before recording was allowed, guests included.
- The room's notice and the texts about consent name no meeting any more: they are about calls and huddles, too.
- The room turns the browser's echo cancellation on explicitly, so that no microphone records the voice of someone who
  didn't consent from a loudspeaker.

### Fixed

- The lists of recordings and transcripts call a call “Call” and a huddle “Huddle”, not “Meeting Call”.
- A name in the list of participants is never cut off on a phone: what doesn't fit beside it goes below.
- A recording is kept as soon as the media server reports its file as written. When the file was done only after the
  stop, it waited for the sweep, up to five minutes, and its transcript with it.

## 0.14.0 – 2026-12-28

The meetings run on laravel-rust 0.7.

### Upgrading

1. This release requires laravel-rust 0.7. Upgrade the application to it first, as its `docs/upgrade.md` describes
   for 0.6 and 0.7, and raise this dependency to `0.14` in the same step, with laravel-rust-chat 0.11,
   laravel-rust-support 0.3, laravel-rust-mcp-access 0.16 and laravel-rust-wayfinder 0.6, as their upgrade notes
   describe: an application on laravel-rust 0.7 can't use a crate built for 0.5.
2. Run `laravel chat:ui`, `laravel meetings:ui` and `laravel wayfinder:generate` again, as after every update.

No table and no route parameter of this crate has another name: the meetings name their tables themselves, and the
framework's new rules for plurals and singulars (its 0.6) don't reach them. There is no migration, and the meetings'
code and the README's examples stay the same.

### Changed

- **Breaking:** built on laravel-rust 0.7, laravel-rust-chat 0.11, laravel-rust-support 0.3,
  laravel-rust-mcp-access 0.16 and, with `ui`, laravel-rust-wayfinder 0.6.

## 0.13.0 – 2026-12-26

A call rings in the middle of the page, with a sound and a toast that stays, and a list keeps the calls and counts the
missed ones. Who was in a meeting hears that its transcript is ready, and German addresses guests as “Sie”.

### Upgrading

1. Raise laravel-rust-chat to 0.10 and laravel-rust-mcp-access to 0.15.2 in the same step, as their upgrade notes
   describe, and run `laravel migrate`: it adds `is_unseen` to `meeting_participants` and the table
   `meeting_member_settings`. Calls missed before count as seen.
2. Run `npx shadcn@latest add sonner switch avatar`, unless the application has them, and show sonner's `<Toaster />` in
   its layout. `laravel meetings:ui` writes nothing while `package.json` doesn't name sonner or the switch is missing.
3. Run `laravel meetings:ui`. It adds `Calls.tsx`, `ready.tsx`, `settings.tsx`, `shelves.tsx` and `tones.ts` and takes
   `ringback.ts` away.
4. `TranscriptReady` is broadcast now, holds the meeting's title and its recipients, and is no longer `Copy`: a listener
   that used it twice borrows or clones it.
5. Put `TranscriptReadyToast` beside `IncomingCall` into the application's frame, and `unseen_missed_calls` beside the
   menu entry, where the application wants them.

### Added

- The page `GET /calls` lists whom the reader called and who called them, how it went and which they missed, and calls
  back. `calls_of`, `unseen_missed_calls` and `see_missed_calls` do it from Rust, `meeting_calls_list` and
  `meeting_calls_seen` over MCP, and `MissedCallsSeen` tells the reader's other pages that they looked.
- A missed call between two people stands in their direct conversation, once, written by the job `NoteMissedCall` after
  the call ended.
- A call rings with a sound, made by Web Audio without a file, in one of the reader's tabs and once they acted on the
  page. Everyone turns it off for themselves: `settings_of`, `change_settings`, `GET` and `PUT /settings`,
  `meeting_settings_get` and `meeting_settings_update`, and the component `RingtoneSetting`.
- `TranscriptReady` reaches the hosts and who was in the room and still takes part, and `TranscriptReadyToast` shows it.
  Who may read a transcript only because they manage recordings or moderate hears nothing.

### Changed

- `IncomingCall` shows a window in the middle, with the caller's picture, and a toast with the same buttons that stays
  for as long as the call rings. The window takes the focus itself, so who is typing doesn't answer by accident; Escape
  closes only the window. Two calls at once no longer hide each other, and the time counts from when the page shows the
  call, not against the server's clock.
- Leaving the room of a call between two hangs up for both, whoever of them leaves, and the other one's page says who
  ended it. In a call with more people, in a huddle and in a planned meeting, one still only leaves the room. `hang_up`
  does it from Rust, `POST /{meeting}/hang-up` over HTTP and `meeting_hang_up` over MCP; closing the tab hangs up
  nothing.
- German addresses guests as “Sie”, on their page and in what the server says to them. A text members see, too, has a
  wording of its own for guests, which an application overrides under the key with `_guest`.
- Where a network keeps sound and picture from the media server, the room says that it probably only lets web pages
  through. The README names the ports LiveKit needs.
- A tool refuses a field it doesn't know, by its name.

### Fixed

- A call that a single person still takes part in ends, whether the other one left it or was taken out. Leaving the
  room of a call that still rings hangs up before it disconnects, and a window that rings for someone taken out closes.
- A refusal shows the reason the server gave in the reader's language, not only that it isn't allowed.
- Deleting an account ends and deletes the open meetings it created and left as the last one.

## 0.12.0 – 2026-12-26

The tools run on laravel-rust-mcp-access 0.15, whose areas are abilities with an English label made by `text!`, and on
laravel-rust-chat 0.9.

### Upgrading

Raise laravel-rust-mcp-access to 0.15 together with laravel-rust-api-tokens 0.10, as their upgrade notes describe, and
laravel-rust-chat to 0.9. The meetings' code stays the same.

### Changed

- Built on laravel-rust-mcp-access 0.15, laravel-rust-chat 0.9 and laravel-rust-support 0.2.1.

### Documentation

- `mcp::tools` names the three tools an agent at an MCP entrance can't use: `meeting_consent_give`,
  `meeting_join_token` and `meeting_guest_admit`.

## 0.11.0 – 2026-12-25

The tools run on laravel-rust-mcp-access 0.14, whose entrances let in agents the application checks itself, and on
laravel-rust-chat 0.8, which does too.

### Upgrading

Raise laravel-rust-mcp-access to 0.14 and laravel-rust-chat to 0.8 in the same step and run `laravel migrate`, as their
upgrade notes describe. The tools need nothing more: an agent at an entrance acts as the person its entrance names,
with that person's rights.

### Added

- An agent at an entrance can't give a person's consent to a recording or a transcript (`meeting_consent_give`), get a
  token to join the room under their name (`meeting_join_token`), nor let a guest in (`meeting_guest_admit`), as it
  could come as one itself: it reads `ONLY_THE_PERSON`, also in German, and the call is logged as denied. Declining and
  withdrawing a consent, answering a call and turning a guest away stay open to it.

### Changed

- Built on laravel-rust-mcp-access 0.14 and laravel-rust-chat 0.8.

## 0.10.3 – 2026-12-25

### Upgrading

1. Run `laravel meetings:ui` again. It writes one more file, `vendor/meetings/ringback.ts`.

### Added

- While a call rings, the caller's room says for whom, with a quiet ringback and a button that hangs up for both.
  The ringback is the one of German telephones, 425 Hz for a second in five, made by Web Audio without a sound file; it
  plays only once the caller acted on the page, as browsers want, and falls silent the moment the one called comes in,
  or when the call ends. While it rings, leaving the room hangs up for both too, and „End for everyone“ waits until
  someone came in; before, leaving let the call ring on, and who answered sat alone in the room.
- A call that is declined or rings out says so by name in a toast („Grace Hopper didn’t answer.“) instead of „The
  meeting has ended.“, and the call's page offers who called to call again. Who hung up themselves reads „You hung up
  before Grace Hopper answered“ there, in the same tab.

### Changed

- A host alone in a planned meeting may leave it too; the button was missing for them. It asks „You are alone – end
  the meeting or leave it open?“: ending it is „End for everyone“, and left open the meeting runs without anyone until
  its planned end. Who is alone in it without hosting it confirms that they leave, as anyone else does. A guest in the
  room counts: with one there, the host is not alone.

## 0.10.2 – 2026-12-25

### Upgrading

1. Run `laravel meetings:ui` again.

### Added

- A participant leaves a planned meeting on its page, at their own name, once they confirm: only a host invites them
  again. The toast „You left the meeting.“ had no way to show before. The page offers it while the meeting isn't over
  and has another participant; someone alone in it ends it for everyone instead. A call and a huddle have no such
  button, and neither has the room, where leaving means leaving the call.

### Changed

- Built on laravel-rust-chat 0.7.2 (tag `v0.7.2`), so an application that raises the chat keeps one copy of it.

### Fixed

- The chat in the room scrolls its history and keeps where to write in view. It grew with every message before, the
  whole side panel scrolled, and the newest message, the reader's own after catching up, stood below its edge.

## 0.10.1 – 2026-12-25

### Upgrading

1. Run `laravel meetings:ui` again: the pages' German texts changed.

### Changed

- The German texts address the reader as „du“, as the chat's do: the pages, the toasts, the messages and the tools'
  descriptions. An application that wants „Sie“ overrides them in its own `lang/de.json` and in the translations it
  shares with its pages.

### Fixed

- The German descriptions of the consent tools say „Mitschrift“ and „Leitung“ like every other text, name the
  argument `attendee`, and the one that stops a recording says that the meeting goes on.
- The crate documentation says what 0.10.0 left out: a function that may answer with a refusal or a validation
  error takes its text from `lang::get!`, and like it, panics outside a running application.

## 0.10.0 – 2026-12-24

The meetings' messages come with their German translation, in the language of the request.

### Upgrading

1. `MESSAGES` is gone, and with it the names an application translated the messages under. Delete the translations
   under `validation.meetings_…`: German comes with the package. For another language or your own wording, add the
   English text to your `lang/<locale>.json`, which wins over the package's. The language is the framework's,
   `APP_LOCALE` or `lang::set_locale`, which laravel-rust-localization sets from 0.8.1 on.
2. `MeetingHolder::translate_tool` and `MeetingHolder::translate_message` are gone: delete them from your holder. A
   tool's description and the reason it turns the holder away come in the language `McpHolder::speaking` sets, from
   the same translations.
3. `Refused` and `NotNow` are no longer `Copy`. Their `message` stays the English text; they display in the request's
   language.
4. Run `laravel meetings:ui` again: the comment of `vendor/meetings/i18n.ts` changed with the language the server
   answers in.

### Added

- The German translation of every message, `lang/de.json`, looked up by the framework.

### Changed

- Built on laravel-rust-support 0.2, with `mcp` laravel-rust-mcp-access 0.13, and on laravel-rust-chat 0.7, which uses
  them too; the lockfile takes laravel-rust-wayfinder 0.5.1. An application raises laravel-rust-mcp-access to
  0.13 and laravel-rust-api-tokens to 0.9 in the same step, as their upgrade notes describe. A tool's refusal with a
  reason other than `403`, `404` and a validation error, such as `409` for a meeting that has ended, now reaches the
  client with that reason and is logged as `denied`.
- A validation error (`422`), a refusal (`403`), a change the meeting's state doesn't allow now (`409`), an expired
  guest link (`410`) and a tool's description come in the request's language, through `lang::get!`, instead of in
  English for the application to translate afterwards, which laravel-rust-localization 0.9 no longer does.

### Fixed

- The meetings' pages show the wording an application overrides with laravel-rust-localization 0.9 as well, which shares
  every text by its whole key (`"meetings.title"`) instead of in groups. Both forms work.

### Removed

- `MESSAGES`, `MeetingHolder::translate_tool` and `MeetingHolder::translate_message`.

## 0.9.0 – 2026-12-23

### Changed

- Built on laravel-rust 0.5, laravel-rust-wayfinder 0.5 with `ui`, laravel-rust-mcp-access 0.12 with `mcp` and
  laravel-rust-chat 0.6; the lockfile takes laravel-rust-support 0.1.4. An application moves to laravel-rust 0.5
  together with the packages; meetings for 0.4 don't fit beside them.
- A meeting that is over and that nobody takes part in any more goes with its recordings, their files, its transcripts,
  its consents and its guests, as when its time is up: nobody who took part is left. Until then, whoever may manage
  recordings can still listen to them and read them. Before, a recorded meeting whose last participant's account was
  deleted stayed until the end of its retention. `PruneRecordings`, `PruneTranscripts` and `PruneMeetings` take such a
  meeting as due, and `ForgetMember` chains the three at once when it leaves one behind. A track the media server still
  writes, or one that still waits to be written down, holds it up until a later daily prune. Its `MeetingDeleted` says
  `expired: false`, as for one that was never recorded.
- When the media server answered but no way for sound and picture came about, as in a network that lets only port 443
  through, the room says so and that another network may work, instead of only that it couldn't be joined.

### Fixed

- A browser without a microphone, such as WebKit without devices, joins without an unhandled error in the console:
  livekit-client reserved the microphone's place on the media server before asking the browser for one, and left the
  cancelled reservation's rejection unhandled. The room now turns the microphone on only where the browser lists one,
  on joining and with its button.
- Firefox shows no empty strip above the player of a recording: it stretched the player in its grid to the height of a
  video.

## 0.8.3 – 2026-12-23

### Added

- The README says what an application's security headers must allow the room: `connect-src` for the media server, and
  `camera`, `microphone`, `display-capture` and `screen-wake-lock` for `(self)`. Without `screen-wake-lock` the browser
  refuses the wake lock without an error, and a phone's screen goes dark in a long meeting.

### Fixed

- A track stopped less than a second after it started ends `empty`: the media server had written nothing of it yet.
  Before, it failed, and the recording listed a missing part and its transcript a gap, as when a consent to the
  transcript followed the one to the recording within moments and a track of both replaced it. An empty track is
  neither kept nor waited for and goes with its recording. A track the media server breaks off by itself is missing
  however short it ran. A migration lets `meeting_recording_tracks.state` hold `empty` and adds `stopped_at`, when the
  media server was asked to stop the track: how long it takes to answer doesn't count. A stop that failed, or a track
  wanted again before it stopped, doesn't count either: the track records on and is missing if it breaks off later.
- Who is in the room when a host ends the meeting for everyone lands on the meeting's page, without the error page in
  between. Before, the end, the media server closing the room and a reload of the room came at the same moment: the
  second visit cancelled the first, and the reload got `404`. The room goes to the meeting's page once and asks for
  nothing after; `GET /{meeting}/room` of a meeting that ended sends its participants to the meeting's page (`302`),
  Inertia's requests included, where it answered `404` before. Who doesn't take part still hears `404`.

## 0.8.2 – 2026-12-22

### Added

- `MeetingPresent::asked_recording` and `asked_transcript`: whether the viewer was in the room while a recording asked
  them whether they may be recorded, or their words written down. One more query for a meeting that was recorded.

### Fixed

- After a meeting ended, its page speaks of the reader's answer about the sound or the transcript only when they gave
  one or were asked in the room and left it open, and leaves out the sections that would then be empty. Before, after a
  recording of the sound alone it said “Nothing you said was written down: you didn’t agree to it.”, and of a meeting
  that was never recorded “You weren’t recorded: you didn’t agree to it.”, though nobody had asked them.
- A meeting's page shows its lists of recordings and transcripts only with something in them; while they load, a
  meeting that was recorded keeps their place. Before, a meeting that allowed recording showed both empty, with “There
  is no recording here that you may listen to.” and “There is no transcript here that you may read.”; the two texts
  (`meetings.kept.none_to_hear`, `meetings.transcript.none_to_read`) are gone with them.

## 0.8.1 – 2026-12-21

### Added

- `MeetingHolder::translate_message`, with a default that keeps the English: the tools translate a refusal (`403`)
  by its name in `MESSAGES` before the client shows it, as `translate_tool` does for their descriptions. Before, a
  holder who reads German got the reason in English, such as “This meeting was scheduled without recording.”

### Changed

- The German wording addresses everyone as “Sie”, as a privacy notice does: the pages, the messages, the toasts and the
  labels for screen readers. The English stays as it was.
- The room asks for consent only while it is recorded, and only in a meeting that allows recording. Before, it asked
  about the transcript in a room that wasn't recorded at all, a member as well as a guest.
- A meeting scheduled without recording keeps no consent to one. `give_consent`, and with it the routes and the tool
  `meeting_consent_give`, refuses it (`403`, `RECORDING_NOT_ALLOWED`); a guest's arrival that consents ahead answers
  `422` under `recording` or `transcript` and keeps no guest. Declining and withdrawing still always go.
- The dialog that deletes a recording is called “Delete recording” (`meetings.kept.delete_title`), as the one of a
  transcript is.
- The README says that the guests' routes run the application's session middleware: the lobby sets the session cookie,
  and database sessions keep the guest's IP address and user agent. It said they had none.
- `EndScheduled` says that for a meeting deleted in between, as when its last member's account went, it succeeds
  without doing anything, as it did already; a test holds it.

## 0.8.0 – 2026-12-20

### Added

- `MeetingDirectory::search`, a required method: up to `limit` people and agents whose names match, whom someone may
  invite or call, as `reachable` would keep them. An application with a directory of its own implements it.
- `GET /people?q=`, `find_people` and the MCP tool `meeting_people`: up to `PEOPLE_FOUND` (20) people and agents found
  by the application's directory, with the right to use meetings, not the chat's; nobody finds themselves. The route
  allows 120 searches a minute. Text that is no `NameSearch` (nothing, more than `MAX_NAME_SEARCH_CHARS` (100)
  characters, a control character or text that turns around) answers `422` under `q`, or `name` for the tool
  (`NAME_SEARCH_INVALID`).
- The MCP schema of `meeting_create` names the limits of `starts_at` and `ends_at`.

### Changed

- The field that invites people on the pages searches with `GET /people` rather than the chat's search: who may use
  meetings but not the chat finds whom they may invite, and the field shows nobody an invitation would refuse. The
  pages' `people_url` points there.
- A meeting that started refuses joins, arriving guests and invitations (`409`) from the moment it is over by itself,
  `KEPT_OPEN_MINUTES` after its planned end, rather than only once its job or the sweep ended it.
- The scheduling dialog shows the start and the end one below the other, so that a long date fits, and its pickers
  offer nothing beyond the limits: the end at most 24 hours after the start, also on a day the clocks change, as the
  server counts it. A time typed beyond them gets the server's message at its field, never the browser's.
- A meeting scheduled more than 12 months ahead before 0.7.0 misses its time 12 months and a day after it was
  scheduled, before the time it names, and nobody is told: its hosts schedule it anew.

## 0.7.0 – 2026-12-19

### Added

- A meeting's time: `MeetingsServiceProvider::keeping_meetings_for(RetentionDays)`, by default a year after it ended.
  The daily job `PruneMeetings` deletes its guests and when anyone came and left (`AttendanceExpired`), and the meeting
  with who took part and every consent and answer once none of its recordings and transcripts is left
  (`MeetingDeleted { expired: true }`). An index on `meetings.ended_at` (new migration).
- `erase_again(Erasure, logged_at)`: withdraws a consent or deletes a recording or transcript again that the
  application's log says went, after an older backup was restored; it leaves what came after the log's entry alone
  (`Erased::Newer`).
- Every meeting ends: the job `SweepMeetings`, every minute, ends a scheduled meeting that never started when it
  missed its time (its `ended_at` is that moment, so its time counts from there), one that started should its
  `EndScheduled` have been lost, a huddle or a call `HUDDLE_OR_CALL_HOURS` (24) after it began, with its room closed
  and whoever is in it taken out, and a huddle or a call whose room the media server no longer has, once nobody
  joined or was invited to it for `ROOM_ASKED_AFTER_MINUTES`, should the report that it closed have been lost.
- A scheduled meeting without a planned time misses its time `UNTOUCHED_DAYS` (30) after anything last happened to
  it: a guest link handed out, a guest arrived, let in or turned away, someone invited, taken out or joined. The new
  column `meetings.last_activity_at` keeps that moment (three new migrations); for a meeting from before, it is the
  latest arrival, admission, turning away or invitation its rows still tell, its creation without one.
- A scheduled meeting starts at most `MAX_MONTHS_AHEAD` (12) months ahead and ends at most `MAX_MEETING_HOURS` (24)
  after its start: `schedule`, and with it the route and the tool, refuses more with `422` under `starts_at`
  (`STARTS_TOO_LATE`) or `ends_at` (`LASTS_TOO_LONG`), and the scheduling dialog shows it at the field. A meeting
  scheduled beyond them before keeps to them all the same: it misses its time and ends as if it started twelve months
  after it was scheduled at the latest and ended a day after its start.
- `MediaServer::open_rooms`, which of some rooms are open; `LiveKit` asks its room service (`ListRooms`). A media
  server of the application's own implements it, as there is no default: one that took every room for open would let
  no meeting end.

### Changed

- `MeetingDeleted` says whether the meeting's time was up (`expired`).
- A scheduled meeting that never started refuses joins, arriving guests and everything else that a meeting that ended
  refuses (`409`) from the moment it missed its time; before, it could be started late and guests could arrive in its
  lobby for good. From then on its lobby and its guests' state say it ended, and a guest let in early gets no token.
  The lists show it as past once it ended, rather than by its planned time.
- A huddle or a call refuses joins (`409`) once it ran `HUDDLE_OR_CALL_HOURS`; before, it ran for as long as anyone
  stayed in its room.
- A guest link that ran out to a meeting that is over answers `409` "This meeting has ended.", and its lobby says the
  meeting ended, rather than ask for a new link that no host could hand out.

### Removed

- `TranscriptionRequest::words`, empty in every request since 0.6.1; `TranscriptionRequest::new` takes no words.

## 0.6.1 – 2026-12-19

### Changed

- `search_transcripts`, and with it `GET /transcripts?q=` and `meeting_transcripts_search`, tells the log that a
  transcript was read (`TranscriptAccessed`), once for each transcript a page has lines of; neither the query nor the
  lines are in it.
- `TranscribeTrack` no longer looks up words to listen out for, three statements for each track that no transcriber
  used: the transcriber gets none.
- Built on laravel-rust-chat 0.5.1 (tag `v0.5.1`), so an application that raises the chat keeps one copy of it.
- The lockfile takes laravel-rust-api-tokens 0.7.2, laravel-rust-mcp-access 0.11.2, laravel-rust-wayfinder 0.4.1,
  rmcp 3.16, zip 9.10, inventory 0.3.27, cc 1.15 and block-buffer 0.12.3. What the crate asks for stays the same.
- The agent skills under `.agents/skills` are those of laravel-rust 0.4.0, which find the framework's documentation
  with `docs-path.mjs`.
- README.de.md describes the transcripts as README.md does.

### Deprecated

- `TranscriptionRequest::words`: always empty; it goes in 0.7.

## 0.6.0 – 2026-12-18

### Added

- Transcripts: `MeetingsServiceProvider::transcribe_with(Transcriber)` writes down what attendees say who consented to
  a transcript, with a speech-to-text service the application runs itself; nothing else leaves the application. The
  job `TranscribeTrack`, on the queue `transcripts`, writes a kept track down in blocks, one job for each track, and
  goes on where it was after a crash; a busy service puts it back without a failure (`TranscriberError::Busy`).
  Without a worker for the queue `transcripts`, no transcript is written.
- `Records`: the host chooses whether a recording keeps the sound, a transcript or both, and everyone is asked only
  about that. The room's notice says what is kept and whose words are written down (`Recorded::records`,
  `Recorded::transcribed`).
- Reading: `transcripts_of`, `read_transcript`, `transcript_text`, `search_transcripts` and `all_transcripts`; the
  routes `GET /transcripts`, `GET /{meeting}/transcripts`, `GET /{meeting}/transcripts/{transcript}`, its `/text`, and
  `DELETE /{meeting}/transcripts/{transcript}`; the MCP tools `meeting_transcripts_search`, `meeting_transcript_read`
  and `meeting_transcript_delete`. Hosts, managers and who was in the room while it ran and still takes part read a
  transcript.
- Deleting: `delete_transcript`, and the daily job `PruneTranscripts` a year after the recording stopped
  (`keeping_transcripts_for`).
- The events `TranscriptReady`, `TranscriptPartFailed`, `TranscriptAccessed`, `TranscriptLinesDeleted` and
  `TranscriptDeleted`.
- `TranscriptionRequest::new`, for an application's tests of its own `Transcriber`.
- `Present::transcript_answer`; a guest consents to the transcript in the lobby with `transcript`.
- With the feature `ui`: the host's choice of what to record, the question about the transcript in the room, on the
  meeting's page and in the lobby, the transcripts on the meeting's page, and the page `vendor/meetings/Transcripts`.

### Changed

- `RecordingStarted` says what the recording keeps (`records`).
- `start_recording` takes the `Records` to keep, and `POST /{meeting}/recording` and `meeting_recording_start` read
  `records` (by default `sound`) after asking whether the account hosts.
- Withdrawing the consent to a transcript deletes the attendee's lines in the meeting, and a transcript that waited for
  their part alone is ready; withdrawing the sound keeps their track until it is written down, out of every mix.
- Deleting a recording whose transcript is still written down leaves the parts not written down yet missing; the
  transcript stays.
- `PruneRecordings` leaves a recording whose sound still waits to be written down.
- A meeting is deleted with its last participant only when it has no transcript either.

### Fixed

- A track the media server left empty, or whose sound ffmpeg can't read, no longer fails every mix of its recording
  again and again: it is lost like a file that never came, the others are mixed, the recording shows that a part is
  missing, and its part of the transcript counts as missing. The empty file goes at once.
- A sealed file whose seal broke on the disk no longer fails every mix, or a transcript five times: its track is lost
  at once, without another try, and the file stays until its recording is deleted. The migration
  `keep_damaged_track_files` lets a lost track keep its file and key.

## 0.5.0 – 2026-12-18

### Added

- Keeping recordings: `MeetingsServiceProvider::keeping_recordings(RecordingStore)` names the local disk the media
  server writes into and the one recordings are kept on; without it nothing is recorded, and a disk that isn't there or
  isn't local stops the application from starting. The job `StoreRecordings` seals each track's file with a key of its
  own (AES-256-GCM in the STREAM construction, in blocks of 64 KiB) and deletes the plain one, and mixes every
  recording into one Ogg Opus file with ffmpeg (`RecordingStore::mixing_with`).
- Listening: `GET /{meeting}/recordings` and `recordings_of`, the recordings an account may hear: hosts and who may
  `ManageRecordings` all of them, a participant those they were in the room for while it ran.
  `GET /{meeting}/recordings/{recording}/audio` plays the mix from any point (single ranges, RFC 9110); `?download=1`
  for hosts and managers.
- Deleting: `DELETE /{meeting}/recordings/{recording}`, `delete_recording` and the MCP tool `meeting_recording_delete`;
  the job `PruneRecordings` deletes recordings daily once `RecordingStore::kept_for` (`RetentionDays`, by default 30)
  has passed since they ended.
- `GET /recordings`, `all_recordings` and the MCP tool `meeting_recordings_list`: the recordings of every meeting, for
  the new ability `MeetingAbility::ManageRecordings`.
- Withdrawing on request: `DELETE /{meeting}/participants/{member}/consents/{kind}`,
  `DELETE /{meeting}/guests/{guest}/consents/{kind}`, `withdraw_consent_for`, and `attendee` in
  `meeting_consent_withdraw`, for hosts and managers. The table `meeting_consent_answers` keeps every answer, by whom
  and when, and `ConsentChanged` names who withdrew on someone's request.
- The command `meetings:recordings-drain`, to run before the media server's recording service restarts.
- The events `RecordingResumed`, `TrackLost`, `RecordingAccessed` and `RecordingDeleted`.
- With the feature `ui`: the recordings on the meeting's page, after the page, with a player, downloading and deleting;
  the page `vendor/meetings/Recordings`; and in the room, that the recording is interrupted.

### Changed

- A withdrawal deletes what was recorded of the attendee, files included, and the rest is mixed anew, instead of marking
  it for the application to delete.
- A media server that refuses a track or can't be reached no longer fails `SyncRecording`: the track waits in its row,
  under its file name, and is asked for again after one, two, five and then every fifteen minutes. The room says that
  the recording is interrupted until it records again. `Recorded` has `interrupted`.
- A capture the media server lists as running whose recorder left the room, as when its worker died, counts as over:
  its track ends, and the attendee is recorded in a new one.
- Starting a recording answers `409`, and the pages offer none, without `keeping_recordings`.
- The two disks of `RecordingStore` belong to the recordings alone. `PruneRecordings` also deletes, once they are an
  hour old, the files on them that no row keeps any more: plain ones left by a withdrawal, a failed track or a crashed
  run, and encrypted ones a crashed run left. It takes only what is named as this crate names its files, and leaves
  everything else. Two disks that share a folder, or one inside the other's, stop the application from starting.

### Fixed

- A consent given between the withdrawal of a deleted account's consents and its leaving a meeting is withdrawn too.

## 0.4.0 – 2026-12-17

### Added

- Recording the sound of a scheduled meeting that allows it: `start_recording`, `stop_recording`, the routes `POST`
  and `DELETE /{meeting}/recording`, the MCP tools `meeting_recording_start` and `meeting_recording_stop`, and the
  ability `MeetingAbility::Record`, which starting takes; whoever hosts may stop it. Each attendee is asked and
  recorded on a track of their own only once they consented (`Consented`); everyone in the room sees before that the
  meeting is recorded, and who is (`RoomNotice`). Withdrawing stops the attendee's track and marks all of theirs in
  the meeting, whatever else fails. Recorded files aren't read, encrypted or deleted yet.
- `NewMeeting::allowing_recording`, `Meeting::allows_recording`, and `allows_recording` in `POST /` and
  `meeting_create`, which take `Record`.
- The job `ForgetMember` for a deleted account of a person or an agent: it withdraws every consent they gave, takes
  them out of every meeting, hands a meeting without a host to the person invited first, or to an agent where no
  person is left, and ends and deletes one nobody is left in unless it was recorded. The withdrawal stays even when
  the rest fails.
- The jobs `SyncRecording` and, every five minutes, `SweepRecordings`, which bring the media server in line with what
  should be recorded and close a track whose webhook never came.
- `LiveKit::recording_into(folder)`, recording with LiveKit Egress. `MediaServer` has methods for recording with a
  default that says the media server can't: `can_record`, `announce`, `microphones`, `start_recording`, `captures` and
  `stop_recording`.
- `ConsentAnswer`: who declined is kept apart from who wasn't asked or withdrew. `Present::recording_answer` and
  `Present::recording`.
- The events `RecordingStarted`, `RecordingEnded`, `RecordingUnavailable`, `TrackRecordingStarted` and
  `TrackRecordingEnded`, and `HostReplaced` and `MeetingDeleted` after an account was deleted.
- `MeetingsServiceProvider::privacy_notice(url)`, the privacy notice the pages link to beside a consent.
- With the feature `ui`: allowing a recording when scheduling, starting and stopping it, the question in the room, in
  the lobby and on the meeting's page, where it is withdrawn after the meeting, too, and who is recorded among the
  people.

### Changed

- `DELETE /{meeting}/consents/{kind}`, the same for guests and `meeting_consent_withdraw` decline for who hadn't
  consented.
- Someone who left, was taken out or turned away may still withdraw a consent they gave in the meeting.
- The room reads the meeting again only for the reader's own consent, not for everyone's.
- A guest confirms to have read the privacy notice only where there is one; `GUEST_CONSENT_REQUIRED` asks for what the
  box says.
- An answer of LiveKit's that can't be read is an error, not an empty list.

### Security

- A host's join token no longer administers the room on the media server (LiveKit's `roomAdmin`): with it a browser
  could have rewritten the room's notice that it is recorded. Hosts take out, let in and end through the package as
  before. `Grants::moderate` is gone.

### Upgrading

- Breaking: `arrive` takes the consents a guest gives on arrival as its third argument: `arrive(id, name, &[])`.
- Breaking: `Grants::for_role(role)` is `Grants::for_participant()`, and `Grants` has no `moderate`. A client of the
  application's own that moderated the room with its join token does it through the package's routes.
- Dispatch `ForgetMember` wherever the application deletes an account, beside the chat's.
- A media server of the application's own records once it implements the new methods of `MediaServer` and reports
  `MediaEvent::MicrophoneOn` and `MediaEvent::Captured`; without them it goes on as before.
- Run the migrations: `meetings.allows_recording`, `meeting_consents.declined_at` with `given_at` nullable, and the
  tables `meeting_recordings` and `meeting_recording_tracks`. Consents that are there stay as they are.
- Run the scheduler beside the queue worker. Answer `Record` in `MeetingAccount::may`, run `laravel meetings:ui`, and
  translate the new `MESSAGES`.

## 0.3.0 – 2026-12-17

### Changed

- Built on laravel-rust 0.4, laravel-rust-chat 0.5, laravel-rust-wayfinder 0.4 with `ui` and laravel-rust-mcp-access
  0.11 with `mcp`. The meetings' own behavior stays the same.
- `schedule`, `invite` and `remove` box their transaction, so the future an application awaits stays small, and
  clippy's `large_futures` doesn't ask the application to box it.

### Tests

- A queue worker ends a scheduled meeting at its time and marks a call nobody answers missed, in a debug build, where
  laravel-rust 0.4 runs a job deep in its own frames: the jobs get through without overflowing the thread's stack.

### Upgrading

- Breaking: raise laravel-rust to `0.4` as its `docs/upgrade.md` describes, laravel-rust-chat to the tag `v0.5.0`, with
  `ui` laravel-rust-wayfinder to `0.4` and with `mcp` laravel-rust-mcp-access to `0.11`, and take this crate with the
  tag `v0.3.0`. An application on laravel-rust 0.3 stays on `v0.2.0`.

## 0.2.0 – 2026-12-16

### Added

- The meeting's chat: a scheduled meeting opens a group of the chat with its participants, which follows who is
  invited, taken out or leaves; a huddle's is the conversation it runs in. A call opens its group only with the first
  message, titled with the names of who takes part (`send_message`, `POST /{meeting}/messages`, the MCP tool
  `meeting_message`), and tells the others with the event `ChatOpened`. Writing there takes the new
  `MeetingAbility::Chat`; who lacks it sees the room without the chat.
- The shelf `Shelf::Running`: the meetings that run now, with the huddles of the member's conversations they haven't
  joined. `GET /` and the MCP tool `meetings_list` take it as `shelf`.
- With the feature `ui`: the pages `vendor/meetings/Index`, `Show`, `Room` and `Guest`, the components
  `IncomingCall`, `RunningMeetings`, `HuddleButton` and `MeetingSlots`, the route `GET /{meeting}/room`,
  and `laravel meetings:ui` with `assert_ui_current`, which checks for livekit-client at `LIVEKIT_CLIENT`. The room
  pages its cameras (nine at a desk, four on a phone), has a speaker view and shows a shared screen large; raised
  hands and reactions over the data channel; switching devices in the room; a button for sound a browser holds back;
  and a phone's screen kept on.
  A guest who comes by the link after the meeting ended or the link ran out sees the lobby say so (`409`, `410`).
  A connection the client can't win back leaves the reader, a guest too, in the room with "Reconnect"; only being
  taken out, the room closing or joining elsewhere sends them out.
- With the feature `typescript`: the types the pages show, with a `Meeting` prefix.
- `MeetingCreated::by_profile`, how the application shows who created the meeting, for a page that shows who calls.
- `ringing_for`, the call that rings for a member now, for a page that opens while it rings; `IncomingCall` takes it
  as `ringing` and stops ringing when the call rang out, should the event that ends it be lost.

### Changed

- A huddle tells at most `HUDDLE_ANNOUNCED_TO_AT_MOST` (200) members of its conversation.
- A scheduled meeting that never started is past once its time is over: at its planned end, or a day after its
  planned start without one.
- `GET /` takes `?shelf=open|past|running` in place of `?past=true`, and the MCP tool `meetings_list` `shelf` in place
  of `past`.
- A scheduled meeting no longer ends when its room closes: the job `EndScheduled`, dispatched when it starts, ends it
  and closes its room `KEPT_OPEN_MINUTES` (60) past its planned end, or a day after its planned start without one.
  A run that comes early, on a worker whose clock is behind, puts itself back until then. Calls and huddles still end
  with their room.
- Ending a meeting marks who was in its room as gone at once, not when the media server reports the room closed; a
  guest a host took out is shown as taken out, not as turned away.
- The meeting's page asks no consent to a recording or a transcript until recording comes; the API and the MCP tools
  still take one.
- laravel-rust-chat 0.4.0 and laravel-rust-mcp-access 0.10.1.

## 0.1.0 – 2026-12-16

### Added

- Meetings of three kinds, each with a room of its own on the media server: huddles in a conversation of
  laravel-rust-chat, one running at a time however many start at once (`start_huddle`); scheduled meetings with a
  title, a time, invited people and agents and the record they belong to (`schedule`, `NewMeeting`); and calls that
  ring for 45 seconds and are missed when nobody answers (`call`, `answer_call`, `MarkMissed`).
- Taking part: join tokens for one minute (`join`), inviting, taking out and leaving (`invite`, `remove`), ending
  (`end`), with at least one host while others take part. The media server's report of someone who comes into a
  room without a place in its meeting takes them out again, and of a room that opened for a meeting that ended
  closes it again.
- Guests without an account: signed guest links of 1 to 168 hours that answer `410` once they ran out, a lobby the
  package keeps outside the media server's room, and hosts who let guests in or turn them away (`arrive`, `admit`,
  `turn_away`, `guest_join`).
- Consents to a recording or a transcript, for each attendee, to give and to withdraw (`give_consent`,
  `withdraw_consent`).
- `MediaServer`, the media server as the package needs it, and `LiveKit`, its implementation for a LiveKit server the
  application runs: HS256 join tokens, the room service's `CreateRoom`, `DeleteRoom` and `RemoveParticipant` in a queued
  job (`TellMediaServer`), and webhooks checked by their key, their expiry and the SHA-256 of their body.
- JSON routes for signed-in accounts, for guests and for the media server's webhooks (`routes`), the private channel
  `meetings.members.person.{id}` (`channels`), and events for every change.
- With the feature `mcp`: 15 MCP tools for laravel-rust-mcp-access, which check the holder's rights and the meeting
  before they read their arguments.
