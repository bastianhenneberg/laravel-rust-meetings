# Laravel Rust Meetings

Meetings for Laravel for Rust applications: huddles in a conversation of the chat, scheduled meetings and calls, for
people, AI agents and guests, on a media server the application runs itself, such as LiveKit.

This is a community package. It is not made, maintained or endorsed by Laravel. Deutsch: [README.de.md](README.de.md)

The crate holds who meets when, who takes part, who waits in the lobby and who consented to what, as a Rust API, as
JSON routes with their channels, and as MCP tools. Live sound and pictures never pass the application: a browser
connects to the media server with a token the package signs, and the media server reports who came and went by a signed
webhook. Only what it recorded comes to the application afterwards, which keeps it encrypted and plays it to who may
hear it. With the feature `ui` it brings its pages too: the list, the meeting before its room, the room with the
meeting's chat beside it, a guest's lobby, and the parts an application puts into its frame.

Version 0.17.4. As a product package it doesn't go to crates.io: an application takes a release by its tag in this
repository, and `Cargo.lock` holds its commit. It builds on
[laravel-rust-chat](https://github.com/bastianhenneberg/laravel-rust-chat), whose members and conversations it uses.

```toml
[dependencies.laravel-rust-meetings]
git = "https://github.com/bastianhenneberg/laravel-rust-meetings.git"
tag = "v0.17.4"
features = ["mcp", "ui"]
```

Report vulnerabilities as described in
[SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-meetings/blob/main/SECURITY.md).

## Meetings

A meeting is one of three kinds, each with a room of its own on the media server, named at random:

- A **huddle** (`MeetingKind::Instant`) runs in a conversation of the chat: `start_huddle(conversation, member)`. A
  conversation has one running huddle at a time; who starts one while one runs takes part in that one, however many
  start at the same moment. Its members hear of it and take part once they join.
- A **scheduled meeting** has a title, an optional time, the people and agents it invites, the record of the application
  it belongs to (`Context`, such as a project) and whether guests may come:
  `schedule(member, NewMeeting::titled(title).at(starts, ends).with_members(…).of(context).letting_guests_in())`. With
  `allowing_recording()`, or once a host [allows it afterwards](#recording), its hosts may record it.
- A **call** rings for one person or agent for `RING_SECONDS` (45 s): `call(caller, callee)`. The callee accepts or
  declines (`answer_call`), or joins, which accepts. A call nobody answers is missed, and a call to one person that is
  declined or missed ends, as does one that a single person still takes part in. Hanging up (`hang_up`), as leaving
  its room does, ends a call between two for both; from a call that more people were invited to, one only leaves the
  room and can come back until it is empty.

Whoever creates a meeting hosts it. A host invites (`invite`), takes participants out (`remove`), lets guests in and
ends the meeting (`end`); a participant leaves with `remove` of themselves. A meeting keeps at least one host while
others take part. Someone who [may](#what-the-application-answers) `Moderate` acts as a host in every meeting they take
part in.

`join(meeting, account)` hands out the media server's address and a token for one minute (`JOIN_TOKEN_SECONDS`),
enough to connect: the media server checks it only then, and keeps the connection open on tokens of its own. Each
join opens the room with the package's `RoomOptions` once its change is committed, which changes nothing for a room
that is open; joining after the end answers `409`.

## The list of calls

`calls_of(member, before)` lists the calls of a member, 50 a page with one query: whom they called or who called them
(`PlacedCall`), when, and how it went for the one called, unless their account is gone. A missed call is unseen until
the member looks: `unseen_missed_calls(member)` counts them for a menu entry, and `see_missed_calls(member)` marks them
as seen, which `MissedCallsSeen` tells the member's other pages.

A call between two people that was missed also stands in their direct conversation of the chat, which the job
`NoteMissedCall` writes after the call ended, once. A chat that can't be written to never keeps a call from ending.

What a member set for themselves is `settings_of(member)`, and `change_settings` changes it: `MeetingSettings`, whether
a call that rings plays a sound, which it does until they turn it off.

## The meeting's chat

Each meeting has a conversation of the chat. A huddle's is the one it runs in. A scheduled meeting opens a group of its
own with its participants when it is scheduled; a call only with its first message (`send_message`), titled with the
names of who takes part, so that calls nobody wrote in leave no empty groups behind. The group follows who is invited,
taken out or leaves, and stays after the end; a host changes its members as a moderator of the chat
(`add_members_as_moderator`), without owning it. Who left the group keeps their place in the meeting, and the
meeting's changes go on.

A huddle that starts tells the members of its conversation, up to `HUDDLE_ANNOUNCED_TO_AT_MOST` (200) of them; a
larger conversation finds it on the list of what runs, the next time it looks.

## Attendees

Who is in a room is an `Attendee`: a `Member` of the chat, `p:12` for a person or `a:3` for an agent, or a guest,
`g:7`. The room names them so, which lets the media server's reports find them again. An AI agent joins with its own
token, as itself, through the MCP tool `meeting_join_token`.

## Guests and the lobby

A host of a meeting that lets guests in hands out a guest link (`POST /{meeting}/guest-link`, or the MCP tool), signed
and lasting 1 to 168 hours, 24 without. A guest needs no account:

1. The link shows the meeting's title. After it ran out, it answers `410 Gone` with `GUEST_LINK_EXPIRED`; a link that
   was changed answers `403`.
2. The guest gives a name (`GuestName`: 1 to 80 characters, no control characters, nothing that turns the text
   around), agrees that their name, sound and picture are shared, having read the privacy notice if there is one, and
   waits. The hosts hear of them (`GuestWaiting`).
3. A host lets them in (`admit`) or turns them away (`turn_away`), which also takes them out of the room.
4. The guest asks where they stand and fetches a token through addresses of their own, signed for them, for 12 hours.

The lobby is the package's, not the media server's: a guest gets a token for the room only once a host let them in, so
someone waiting sees nothing of the room, not even who is there. A guest may send camera and microphone, not their
screen. Nobody's token moderates the room, a host's neither: the package checks who takes someone out or ends the
meeting and tells the media server itself, so no browser can take the notice of a recording out of the room.

## Consents

Whoever is recorded or transcribed must have consented to it (§ 201 StGB; Art. 6 and 7 GDPR). Each attendee answers for
themselves, also before the meeting and after it: `give_consent` consents, `withdraw_consent` declines or, for who had
consented, withdraws. The package keeps one row per attendee, meeting and kind with the latest answer (`ConsentAnswer`)
and its time; withdrawing sets a time and deletes nothing. An AI agent answers for itself, through the MCP tools, like
anyone else.

A meeting scheduled without recording keeps no consent to one: `give_consent` refuses it (`403`,
`RECORDING_NOT_ALLOWED`), and so does a guest's arrival that consents ahead (`422` under `recording` or `transcript`),
whatever the browser sends. Saying no is never refused.

The question names what is recorded. An application links its privacy notice to it and to the lobby with
`MeetingsServiceProvider::privacy_notice(url)`; without one the pages show no link.

## Recording

A host records a scheduled meeting that allows it: `start_recording(meeting, account, records)` and
`stop_recording(meeting, account)`. Starting takes `Record`; whoever hosts may stop it, also without. One recording runs
at a time: a second start answers `409` and says who started the one that runs. `Records` says what the recording keeps:
the sound (`Records::Sound`), a [transcript](#transcripts) (`Records::Transcript`), or both; everyone is asked only
about that, and each kind needs its own consent. A transcript takes a transcriber; without one, asking for it answers
`409`.

A meeting scheduled without recording can still be allowed one: `allow_recording(meeting, account)`, as a host who may
`Record`, before it starts or while it runs. That starts nothing, and everyone is asked for their consent as ever, who
came before included. `disallow_recording` takes it back as long as nothing was recorded; after that it answers `409`
until every recording and transcript of the meeting is gone, so that whoever may hear, read or withdraw still finds
them. Everyone who takes part hears of the change (`RecordingAllowed`).

**Calls and huddles** are recorded only where the application says so:

```rust,ignore
providers.add(MeetingsServiceProvider::on(livekit).keeping_recordings(store).recording_calls_and_huddles());
```

They have no one who leads them. Whoever takes part, is in the room and may `Record` starts the recording; whoever hosts
or may `Record` stops it. It belongs to whoever started it: they, and who may `ManageRecordings`, download and delete it
and its transcript, and withdraw someone's consent on their request. Everyone who was in the room while it ran hears and
reads it; who called or started the huddle but wasn't there doesn't. A call or a huddle that began before the switch
stays without recording. Before switching it on, let the application's privacy notice say so.

- **Only who consented is recorded.** Everyone is recorded on a track of their own, and a track needs a `Consented`,
  which only the package makes, from a consent that is given now; the table of the tracks refers to the consent, too.
  Who hasn't answered isn't recorded, and takes part all the same. Someone whose microphone carries the others' voices
  records them as well: the question says that everything the microphone hears is recorded.
- **Everyone sees it first.** The package writes into the room that it is recorded and who is (`RoomNotice`), and starts
  a track only after the media server took that on. The room's metadata reaches guests, too, whom no channel of the
  application does.
- **Withdrawing stops the attendee's own track** and deletes every track of theirs in this meeting, the ones that ended
  included: its file, its key and its row; what is left of a recording is mixed anew. A host, in a call or a huddle
  whoever recorded it, or who may `ManageRecordings`, withdraws on someone's request, such as a guest's after the
  meeting, and the log keeps who did. Every answer is kept in `meeting_consent_answers`, by whom and when.
- **Leaving, being taken out or turned away, the end of the meeting and an empty room** stop what they concern. So does
  [an account that is deleted](#deleted-accounts).
- **Stopping waits for nothing.** A notice the room can't be shown keeps a track from starting, never from stopping.
  A track stopped less than a second after it started, as when a consent to the transcript follows the one to the
  recording within moments, ends empty: the media server had written nothing of it yet, so no part of the recording
  is missing. A track the media server breaks off by itself is missing however short it ran, and so is one it
  recorded on because stopping it failed or it was wanted again.

What should be recorded is in the database, and the job `SyncRecording` brings the media server in line with it after
every change. The job `SweepRecordings` does the same every five minutes for each running recording and open track, so a
webhook that never came leaves none open: a track the media server no longer records is over, one it never answered for
is asked for again after a minute, and one that is still open a day after its recording ended has failed. Each request
is a row with a file name of its own, also one whose answer got lost: the media server may have written the file all
the same, and a withdrawal deletes it like the others.

When the media server refuses a track or can't be reached, that is no failure of the job: the track waits, and is asked
for again after one, two, five and then every fifteen minutes, in the same row and under the same file name. The room
says that the recording is interrupted, the hosts and who started it hear `RecordingUnavailable` once, and
`RecordingResumed` once it records again. A capture the media server still lists as running, a minute after it started,
whose recorder isn't in the room any more died with its worker: its track ends, and the next run records the attendee in
a new one. Run the scheduler (`schedule:run` or `schedule:work`) beside the queue worker.

With LiveKit, its service Egress records: `LiveKit::recording_into(folder)` names the folder as Egress sees it, and each
track becomes one Ogg file with a random name in it. Without `recording_into`, or without
[a place to keep recordings](#keeping-recordings), `start_recording` answers `409`, no meeting is scheduled that allows
a recording (`422` under `allows_recording`), and the pages offer none. Another media server implements the trait's
methods for recording, which by default say that it can't.

Before Egress restarts, run `meetings:recordings-drain`: it stops every track, waits up to a minute (`--wait`) until
Egress has finished their files, and holds off new tracks for two minutes, during which the rooms say that the
recording is interrupted. The runs after that record whoever consented again, in new tracks of the same recordings.

A meeting that was recorded can't be deleted from the database while its recordings are there
(`ON DELETE RESTRICT`), so no file loses the row that says whose it is. The package itself deletes a meeting only when
its last participant's account is gone, and never one that was recorded.

## Deleted accounts

Wherever the application deletes an account, of a person or an agent, it dispatches the job `ForgetMember` in the same
transaction, as it does the chat's:

```rust,ignore
laravel_rust_meetings::ForgetMember::new(Member::Person(user.id)).dispatch().await?;
```

It counts as withdrawing every consent the member gave: their tracks stop, none starts again, and all that was recorded
of them is deleted, in meetings that are over, too. That comes first in each meeting and stays, even when what follows
fails. They leave every meeting, and the media server takes them out of a room they are in. Where they were the last
host, the person invited first takes over, an agent only where no person is left (`HostReplaced`). A meeting nobody is
left in ends and is deleted with its guests (`MeetingDeleted`). One that was recorded goes with its recordings, their
files, its transcripts and its consents at the next prunes, which `ForgetMember` starts at once: nobody who took part is
left. Until then, whoever may manage recordings can still listen to them and read them. A track the media server still
writes, or one that still waits to be written down, holds it up until a later daily prune. In a meeting someone is left
in, the rows of their consents stay as the record of when they were given and withdrawn, with the key of an account that
is gone and no name. An open meeting they created and left as the last one goes, too, and so does what they set for
themselves.

## Who may no longer be in meetings

The application's answer to `MeetingDirectory::admitted` decides who may be in meetings: an account that is switched on
and has the right, while the application has meetings switched on. The package keeps no copy of it. Wherever the answer
may turn to no, the application dispatches `RecheckRooms` in the same transaction:

```rust,ignore
// An account is switched off or loses the right, of a person or an agent.
RecheckRooms::of(Member::Person(user.id)).dispatch().await?;
// A role loses the right, or the application switches meetings off.
RecheckRooms::everyone().dispatch().await?;
```

Ending someone's sessions or taking their right doesn't end the call they are in: the media server keeps a connection
open on its own tokens. The job takes them out of every room once the change is committed, so that a media server that
can't be reached holds nothing up:

- A call that rings for them is missed. A call ends once at most one who may be in it is left.
- Any other meeting goes on without them. Where nobody else could host one, also before it begins, the person invited
  first hosts it, too (`HostReplaced`).
- A meeting that runs ends once nobody who takes part may be in meetings, and its guests leave with it. That is what
  switching meetings off does to all of them, and what a role changed by mistake does when everyone in the meeting has
  it: it doesn't open again, and has to be scheduled anew.

`RecheckRooms::everyone()` looks at the meetings that are open, so it costs the same for a role of ten people and of a
thousand; only who leaves a room or a call that rings takes statements of their own. For everyone who has to leave a
meeting that goes on, the media server gets a job (`TellMediaServer`), also when it never reported them in the room: a
report can get lost.

Nothing is deleted: their place, their role, their calls, their consents and what was recorded are there when they may
be in meetings again, which needs no call. A meeting that hasn't begun keeps them invited.

Limits:

- `join` doesn't ask `admitted`: the package's routes and tools ask `MeetingAccount::may` before it, and so should code
  of the application that calls it. Whoever comes into a room with a token from before is taken out again as soon as the
  media server reports them, within about a second.
- Who may be in meetings again before the job ran stays in the room they are in: the job counts the answer when it runs.
- The media server is asked five times over some four minutes. When it can't be reached for longer, the job
  `TellMediaServer` fails and they stay in the room until it is run again, or the meeting ends.
- When everyone in a meeting that hasn't begun was out at once and only someone who doesn't host it comes back, nobody
  hosts it until a host is back or `RecheckRooms` runs again.

## A meeting's time

`keeping_meetings_for(RetentionDays)`, by default a year after a meeting ended, the daily job `PruneMeetings` forgets
it. A scheduled meeting that never started ended when it missed its time, a huddle or a call at the latest a day after
it began ([`SweepMeetings`](#the-media-server)). The time of a meeting that is over and that nobody takes part in any
more is up at once, and so is the time of its recordings and transcripts: `PruneRecordings`, `PruneTranscripts` and
`PruneMeetings` delete them at their next run.

- Its guests go, their names included, and when anyone came into its room and left (`AttendanceExpired`).
- The meeting goes with who took part and every consent and answer once none of its recordings and transcripts is left
  (`MeetingDeleted` with `expired`). A consent is the proof of what was kept with it, so it stays as long as that is
  kept: past the meeting's time only while a sound still waits to be written down, or when the application keeps
  meetings shorter than transcripts.

A guest whose name went can still have their consent withdrawn by a host (`withdraw_consent_for`), as long as it stays;
the host then no longer sees which guest it was. The events carry the meeting's key alone.

## After restoring a backup

A backup older than the database brings back what was deleted or withdrawn since. What was deleted as its time was up,
and every recording file no row knows any more, the daily jobs delete again. For the rest the application's log is the
record: `erase_again(Erasure, logged_at)` withdraws a consent again (`ConsentChanged`), or deletes a recording or a
transcript again (`RecordingDeleted`, `TranscriptDeleted`), with nobody who did it. It answers `Erased::Already` when
there is nothing left to do, and `Erased::Newer` and changes nothing when what is there came after the log's entry: a
recording or transcript started later, under a key the backup gave out again, or a consent given again since. A
recording still recorded answers `409` until it ended. A deleted account the application deletes again, which
`ForgetMember` follows.

Only what went is done again, not what was given since. Someone who withdrew a consent after the backup and gave it
again later finds it withdrawn: the backup's row is older than the withdrawal, and the consent given since isn't in it.
They give it once more.

## Keeping recordings

`MeetingsServiceProvider::keeping_recordings(RecordingStore::new(inbox, store))` names two local disks of the
application's filesystem: `inbox`, the folder the media server writes into, and `store`, where recordings are kept.
Both have to be local, as the media server writes files and a player reads from any point; the application doesn't
start otherwise. Without `keeping_recordings` nothing is recorded.

The two disks belong to the recordings alone: give each a folder of its own, not a disk the application keeps other
files on. The daily prune deletes what is named like a recording and kept by no row once it is an hour old (a track
file `<token>.ogg` in the inbox, `<recording>/….sealed` or `.partial` in the store), and leaves everything else. Two
disks that share a folder, or one inside the other's, stop the application from starting.

```rust,ignore
let store = RecordingStore::new("meeting-inbox", "meeting-recordings").kept_for(RetentionDays::new(30)?);
providers.add(MeetingsServiceProvider::on(livekit).keeping_recordings(store));
```

- **Encrypted on disk.** Once a track ended, the job `StoreRecordings` seals its file with a key of its own and deletes
  the plain one: AES-256-GCM in the STREAM construction (RustCrypto's aead-stream), in blocks of 64 KiB, so that a
  player reads from any point and a changed, swapped or missing block is refused. The key is kept in the database,
  encrypted with the application's `APP_KEY`. A file that isn't there yet is fetched by the next sweep; one that still
  hasn't come two minutes after its track ended is marked lost, and the hosts hear `TrackLost`; if it comes after all,
  the sweep keeps it then. An empty file counts as none, and goes once its track is lost. A track ffmpeg can't read is
  lost when its recording is mixed: its file is deleted, and the others are mixed without it. So is one whose seal broke
  on the disk, without another try, but its file stays until its recording is deleted, so that the disk can be looked
  into. No job puts itself back on the queue, so an application on the `sync` queue doesn't wait in a loop. Two runs at
  once each seal into a file of their own, and only the one that finds the track still waiting keeps it. What a crashed
  run leaves behind, plain or sealed, the daily prune deletes once it is an hour old.
- **One mix to listen to.** Once every track of a recording is kept, ffmpeg mixes them, each at the time it started,
  into one Ogg Opus file (64 kbit/s, mono), sealed the same way. `mixing_with(path)` names the program; the mix runs in
  a folder only the application may read, which is deleted afterwards. A withdrawal mixes anew.
- **Who hears it.** A scheduled meeting's hosts, and who may `ManageRecordings`, every recording of the meeting; a
  participant, while they take part, only those they were in the room for while it ran, voices of the others who
  consented included. Who joined only before it started, or never, hears nothing.
  `GET /{meeting}/recordings/{recording}/audio` answers single ranges of bytes (RFC 9110: `206`, `416`), checks the
  right and the recording before every read, and is never cached; `?download=1` is for those hosts and managers, and in
  a call or a huddle for whoever started it. The event `RecordingAccessed` tells the log who listened or downloaded.
- **Deleted in time.** `RecordingStore::kept_for` (`RetentionDays`, 1 to 365, by default 30) after it ended, the job
  `PruneRecordings` deletes a recording with every file and row (`RecordingDeleted`), daily. Whoever may
  download it deletes it earlier; a running one first has to be stopped (`409`).
- **The `APP_KEY`.** Keys sealed with a key in `APP_PREVIOUS_KEYS` still open: keep the old key there for as long as
  recordings are kept. Without it, the recordings can't be read.

## Transcripts

`MeetingsServiceProvider::transcribe_with(transcriber)` writes down what attendees say who consented to a transcript,
with a speech-to-text service the application runs itself, such as a Whisper server of its own: a `Transcriber` gets
the sound of one track and answers its segments as a stream. Nothing else leaves the application. Without a transcriber
no recording asks for a transcript and the pages offer none.

- **One track per attendee, as for the sound.** A track carries the consent to the transcript it started with; a track
  that only a transcript asked for is never mixed and is deleted once it is written down. A change of someone's
  consents stops their track, and the next one records what they consent to now.
- **In the background.** Once a track is kept, the job `TranscribeTrack` on the queue `transcripts` writes it down, one
  job for each track: run a worker for that queue, or no transcript is written. It keeps what it wrote in blocks of 20
  segments or 30 seconds, and after a crash goes on where it was, without a line twice. A busy service
  (`TranscriberError::Busy`) puts the job back, without counting as a failure; sound it can't read (`Unreadable`)
  leaves that part missing, and the transcript says so, as does a track that failed five times: it uses up its own
  tries, and the others are written down all the same. The sweep queues again what a run left waiting for six hours. A
  track whose file came after it was taken for lost is written down after all, and is missing no more.
- **One conversation.** The lines of every track of a recording read as one, each at its time from the start of the
  recording, under the name of who said it (`Speaker`), in a transcript per recording (`Transcript`), which is ready
  once no part of it waits to be written down any more, whether it was written down, given up or withdrawn
  (`TranscriptReady`). A recording deleted before every part was written down leaves those parts missing; the transcript
  stays.
- **Who reads it.** A scheduled meeting's hosts, who may `ManageRecordings`, and who was in the room while it ran and
  still takes part, as for the sound: whoever is removed from the meeting finds nothing of it any more, not in a search
  either. `transcripts_of`, `read_transcript` with a search in it, and `transcript_text`, the text to download, a line
  each as `[hh:mm:ss] Name: words`. `search_transcripts` searches every transcript the account may read, full-text on
  PostgreSQL (German), MySQL and MariaDB. Each read, download and search is told to the log (`TranscriptAccessed`): a
  search once for each transcript it found lines in, without what it searched for.
- **Withdrawing deletes the lines** of whoever withdrew in this meeting, at once and in a run that is under way
  (`TranscriptLinesDeleted`); withdrawing the sound leaves the transcript alone. A deleted account takes its lines
  along.
- **Deleted in time.** `keeping_transcripts_for(RetentionDays)`, by default a year after the recording stopped, the
  daily job `PruneTranscripts` deletes a transcript with its lines (`TranscriptDeleted`); a host or a manager deletes
  it earlier, once its recording stopped (`delete_transcript`, `409` before). A sound still waiting to be written down
  outlasts its own time until it is.

## The media server

`MediaServer` is the media server as the package needs it: join tokens, opening, emptying and closing rooms, which of
them are open, [recording](#recording), and reading its webhooks. The package brings `LiveKit`, LiveKit's open
protocol on a server the application runs; nothing of LiveKit Cloud. Any other media server is a type of the
application that implements the trait.

```rust
use laravel_rust_chat::ChatServiceProvider;
use laravel_rust_meetings::{ApiSecret, LiveKit, MeetingsServiceProvider};

let secret = ApiSecret::new(std::env::var("LIVEKIT_API_SECRET")?);
let livekit = LiveKit::new("wss://media.example.com", "meetings", secret)?;
providers.add(ChatServiceProvider::new());
providers.add(MeetingsServiceProvider::on(livekit).directory(Directory));
```

LiveKit's join tokens and the tokens of its room service are JSON Web Tokens (RFC 7519) signed with HS256 by the API
key's secret, which never leaves the application. LiveKit has no webhooks per room: its configuration names one
address for all, signed with one of its keys, which the application gives the package:

```yaml
webhook:
  api_key: meetings
  urls:
    - https://app.example.com/meetings/webhooks/media
room:
  auto_create: false
```

The browsers send sound and picture to LiveKit themselves, over UDP: open its range of ports, 50000 to 60000 unless the
configuration names another. Where a network blocks UDP, they fall back to TCP on port 7881 (`rtc.tcp_port`), and
LiveKit's own TURN server on port 5349 (`turn.tls_port`) carries them over TLS. Who sits in a network that lets only web
pages through reaches none of the three: the room says so, and that another network may work.

With `auto_create: false`, LiveKit opens only the rooms the package opens, so a token kept from before doesn't open the
room of a meeting that ended. A webhook passes only with a token of that key, neither expired nor early, whose claim
`sha256` is the SHA-256 of the body it came with; anything else answers `401` and changes nothing. A report comes once
or more often: who came, who left and that a room closed are kept once, and a room that closed ends its call or huddle.
A scheduled meeting stays open while its room is empty: who drops out, everyone at once included, comes back into the
same meeting. The job `EndScheduled`, dispatched when it starts, ends it and closes its room `KEPT_OPEN_MINUTES` (60)
past its planned end, a day after its planned start without one, and never before it ran that long; a run that comes
early, on a worker whose clock is behind, puts itself back on the queue until then. Who comes into a
room without a place in its meeting, taken out, turned away or never let in, is taken out again, and a room that opens
for a meeting that ended is closed again.

A scheduled meeting starts at most `MAX_MONTHS_AHEAD` (12) months after it is scheduled and ends at most
`MAX_MEETING_HOURS` (24) hours after its start: scheduling one beyond answers `422` under `starts_at` or `ends_at`
(`STARTS_TOO_LATE`, `LASTS_TOO_LONG`), by the routes and the tools alike, so that a slip in the year can't keep its
guests for decades. A meeting with a time beyond them, scheduled before these limits or written in another way, keeps
to them all the same: its start counts as twelve months after it was scheduled at the latest, its end as a day after
its start.

Every meeting ends, also when nobody ends it and a report gets lost. The job `SweepMeetings` runs every minute:

- A scheduled meeting that never started ends when it missed its time, and its time limit counts from there
  ([A meeting's time](#a-meetings-time)). That is its planned end, a day after its planned start without one, and
  `UNTOUCHED_DAYS` (30) after anything last happened to it without a planned time: a host handed out a guest link, a
  guest arrived, was let in or turned away, someone was invited, taken out or joined. From that moment nobody joins it
  and no guest arrives (`409`), before the sweep came by too, and no guest link is handed out that would keep it open.
  A guest link lasts a week at most, so by then every one has run out.
- One that started ends as `EndScheduled` would, should that job have been lost.
- A huddle or a call ends `HUDDLE_OR_CALL_HOURS` (24) after it began: its room closes, and whoever is still in it is
  taken out. Nobody joins it from that moment. It ended when the sweep ended it, as everyone was in it until then.
- A huddle or a call that nobody joined or was invited to for `ROOM_ASKED_AFTER_MINUTES` (10) ends once the media
  server no longer has its room, as if it had reported that the room closed. The media server is asked once a run,
  for all of them at once (`MediaServer::open_rooms`). Under the meeting's lock the sweep looks again: someone who
  joined since keeps it, even when their join hasn't opened the room yet, and a room the media server has again keeps
  it too. While it can't answer, nothing ends; the error is reported without the rooms.

The package tells the media server what a change means for its room, closing it or taking someone out, in a queued
job (`TellMediaServer`) after the change is committed: the request doesn't wait for it, and a media server that is down
for a moment is asked again. A call that rings out is marked by the job `MarkMissed`. Run a queue worker.

The browser's client, livekit-client, sends its join token in the query of the WebSocket address (`access_token`).
Let the proxy in front of LiveKit log its requests without the query, or with the token cut out, as it does for
signed links: a token in a log lets whoever reads it into the room until it expires.

## What the application answers

The application gives the package its accounts and its rights:

- `MeetingAccount`: who acts (`member`), the name the room shows (`display_name`), and whether they `may` do a
  `MeetingAbility`: `Use` meetings at all, `Schedule` meetings, `InviteGuests` (hand out guest links), `Moderate`,
  `Record` (allow a recording when scheduling or afterwards, and start it: as a host, in a call or a huddle as anyone in
  the room) and `Chat` (write in the meeting's chat
  and see it beside the room; answer it as whether they may use the chat).
- `MeetingUser`: the account that signs in, `MeetingAccount + Authenticatable<Id = i64>`. With the feature `ui` the
  routes want a `MeetingRoutesUser`, which is a `ChatUser` of the chat too: the room shows the meeting's conversation.
- `MeetingDirectory`: who may be in meetings at all now (`admitted`,
  [above](#who-may-no-longer-be-in-meetings)), whom someone may invite or call (`reachable`), and whom of them a search
  by name finds (`search`), given with `MeetingsServiceProvider::directory`. Without one, nobody can be invited, called
  or found, only huddles start, and everyone may be in them.

## Routes

`routes::<User>` answers JSON, for an application to mount under a prefix of its choice. With the feature `ui`, `GET /`,
`GET /calls`, `GET /recordings`, `GET /{meeting}` and the guest link answer a browser with a page, and a request that
asks for JSON as before; `GET /{meeting}/room` is the room, for participants of a meeting that hasn't ended, and sends
them to the meeting's page once it ended, Inertia's requests included. Each route for signed-in accounts asks first
whether the account may `Use` meetings and do what it does, then whether they take part in the meeting it names, and
only then reads its input: everyone else hears `403` or `404`, as for a meeting that isn't there. Input that doesn't
pass answers `422` under its field, with one of the package's messages in the request's language.

An application that can switch meetings off while it runs mounts the two parts of `routes` by themselves, under the same
prefix: `attendee_routes::<User>` behind its switch, and `media_server_routes` beside it, so that the media server still
reports who left the rooms that end.

| Route | Ability besides `Use` | Does |
|---|---|---|
| `GET /` | | the account's open meetings, `?shelf=past` those that ended or missed their time, `?shelf=running` those that run now with the huddles of their conversations, 50 a page, `?before=` the next |
| `POST /` | `Schedule` | schedules a meeting |
| `POST /huddles` | | starts a huddle in a conversation, or takes part in the one running there |
| `POST /calls` | | calls a person or an agent |
| `GET /calls` | | the account's calls, 50 a page, `?before=` the next; with the feature `ui`, the page of the calls |
| `POST /calls/seen` | | marks the calls the account missed as seen |
| `GET`, `PUT /settings` | | what the account set for itself; `ring_sound`: whether a call plays a sound |
| `GET /people` | | `?q=` up to 20 people and agents whose names match, whom the account may invite or call, at most 120 searches a minute |
| `GET /recordings` | `ManageRecordings` | the recordings of every meeting, 50 a page, `?before=` the next |
| `GET /transcripts` | | `?q=` the lines of every transcript the account may read that have the words, 50 a page, `?before=` the next; with the feature `ui`, the page of the transcripts |
| `GET /{meeting}` | | the meeting with its participants, its consents and, to a host, its guests; with the feature `ui`, after the page, the recordings the reader may hear |
| `GET /{meeting}/room` | | with the feature `ui`: the room, and right after it the meeting's chat |
| `POST /{meeting}/token` | | the media server's address and a token |
| `PUT /{meeting}/answer` | | accepts or declines a call |
| `POST /{meeting}/participants` | | invites, as a host |
| `POST /{meeting}/messages` | `Chat` | writes in the meeting's chat; a call's first message opens it |
| `DELETE /{meeting}/participants/{member}` | | takes out, as a host, or leaves |
| `POST /{meeting}/hang-up` | | hangs up: a call between two ends for both, one with more people goes on; answers `ended` |
| `POST /{meeting}/end` | | ends the meeting, as a host |
| `POST /{meeting}/recording` | `Record` | starts recording, as a host, in a call or a huddle from its room; `records`: `sound`, `transcript` or `sound_and_transcript`; `409` with who started it while one runs |
| `DELETE /{meeting}/recording` | `Use` | stops recording, as a host, in a call or a huddle also with `Record` |
| `PUT`, `DELETE /{meeting}/recording/permission` | `Record` | lets a scheduled meeting be recorded, as a host, or no more while nothing was |
| `POST /{meeting}/guest-link` | `InviteGuests` | a guest link, as a host |
| `GET /{meeting}/guests` | | the guests, as a host |
| `PUT`, `DELETE /{meeting}/guests/{guest}/admission` | | lets a guest in, or turns them away, as a host |
| `PUT`, `DELETE /{meeting}/consents/{recording\|transcript}` | | gives the account's consent, or declines or withdraws it |
| `DELETE /{meeting}/participants/{member}/consents/{kind}`, `DELETE /{meeting}/guests/{guest}/consents/{kind}` | | withdraws someone's consent on their request, as a host, as whoever recorded the call or the huddle, or with `ManageRecordings` |
| `GET /{meeting}/recordings` | | the recordings the account may hear |
| `GET /{meeting}/recordings/{recording}/audio` | | the recording's sound, from any point; `?download=1` for who may delete it |
| `DELETE /{meeting}/recordings/{recording}` | | deletes a recording that is over, as a host, as whoever started it in a call or a huddle, or with `ManageRecordings` |
| `GET /{meeting}/transcripts` | | the transcripts the account may read, without their lines |
| `GET /{meeting}/transcripts/{transcript}` | | its lines; `?q=` those that have the words |
| `GET /{meeting}/transcripts/{transcript}/text` | | the text to download |
| `DELETE /{meeting}/transcripts/{transcript}` | | deletes a transcript whose recording stopped, as a host, as whoever started it in a call or a huddle, or with `ManageRecordings` |

Without signing in and without CSRF tokens: the signed address is what lets a request in. The application's session
middleware runs on them all the same, as on every page: the lobby sets the session cookie, and sessions kept in the
database store the guest's IP address and user agent until the session expires.

| Route | Opens with | Does |
|---|---|---|
| `GET /guests/{meeting}` | the guest link | the meeting's title; with the feature `ui`, the lobby, which after the end (`409`) or once the link ran out (`410`) says so |
| `POST /guests/{meeting}` | the guest link | a guest arrives, at most 10 a minute from one address |
| `GET /guests/{meeting}/{guest}` | the guest's address | where the guest stands |
| `POST /guests/{meeting}/{guest}/token` | the guest's address | a token, once a host let them in |
| `PUT /guests/{meeting}/{guest}/consents` | the guest's address | gives, declines or withdraws a consent |
| `POST /webhooks/media` | the media server's signature | keeps what the media server reports |

## MCP tools

With the feature `mcp`, `mcp::tools::<User>(area)` gives the routes as tools for MCP clients on
laravel-rust-mcp-access, for the same accounts: an AI agent uses them with its own token, as itself. The account
behind a token is `MeetingHolder::meeting_account`. An agent at one of the application's entrances (`McpEntrance`),
which comes without a token, uses them as the person the entrance names, with that person's rights.
Three tools stay the person's own: `meeting_consent_give`, as consent to a recording is their declaration (GDPR
Art. 7), `meeting_join_token`, which would let the agent into the room under their name, and `meeting_guest_admit`, as
it could let itself in as a guest. An agent hears "Only the person themselves can do that, not an agent."
(`ONLY_THE_PERSON`); declining or withdrawing a consent and turning a guest away are open to it.

| Tool | Ability besides `Use` | Does |
|---|---|---|
| `meetings_list` | | lists the holder's open, past or running meetings |
| `meeting_get` | | shows a meeting |
| `meeting_create` | `Schedule`, but not for a huddle | schedules a meeting, or starts a huddle with `conversation` |
| `meeting_call` | | calls a person or an agent |
| `meeting_calls_list` | | lists the holder's calls and which they missed and haven't seen |
| `meeting_calls_seen` | | marks the missed ones as seen |
| `meeting_settings_get`, `meeting_settings_update` | | shows or changes what the holder set for themselves, such as their ringtone |
| `meeting_people` | | finds up to 20 people and agents by name whom the holder may invite or call, with their keys |
| `meeting_answer` | | accepts or declines a call |
| `meeting_invite` | | invites, as a host |
| `meeting_message` | `Chat` | writes in the meeting's chat; a call's first message opens it |
| `meeting_remove` | | takes out, as a host, or leaves |
| `meeting_join_token` | | the media server's address and a token |
| `meeting_hang_up` | | hangs up a call, which ends one between two for both |
| `meeting_end` | | ends a meeting, as a host |
| `meeting_recording_allow` | `Record` | lets a scheduled meeting be recorded, as a host, or with `allowed: false` no more while nothing was |
| `meeting_recording_start` | `Record` | starts recording, as a host, in a call or a huddle from its room |
| `meeting_recording_stop` | `Use` | stops recording, as a host, in a call or a huddle also with `Record` |
| `meeting_guest_link` | `InviteGuests` | a guest link, as a host |
| `meeting_guests_list` | | the guests, as a host |
| `meeting_guest_admit`, `meeting_guest_turn_away` | | lets a guest in, or turns them away, as a host |
| `meeting_consent_give`, `meeting_consent_withdraw` | | gives the holder's consent, or declines or withdraws it; with `attendee`, withdraws someone's on their request, as a host, as whoever recorded the call or the huddle, or with `ManageRecordings` |
| `meeting_recordings_list` | | the recordings the holder may hear; without `meeting`, of every meeting, with `ManageRecordings` |
| `meeting_recording_delete` | | deletes a recording, as a host, as whoever started it in a call or a huddle, or with `ManageRecordings` |
| `meeting_transcripts_list` | | every transcript the holder may read, 50 at a time, the newest first: which kind of meeting, when, and who speaks |
| `meeting_transcripts_search` | | the lines of every transcript the holder may read that have the words, each with its kind of meeting and when it was |
| `meeting_transcript_read` | | a transcript of a meeting, the newest without `transcript`, its lines or those with `query`, up to 500 from `from_line` |
| `meeting_transcript_delete` | | deletes a transcript, as a host, as whoever started it in a call or a huddle, or with `ManageRecordings` |

A tool that changes something locks the meeting it names first, then asks for the rights, then whether the holder takes
part and hosts where it is for hosts, and only then reads its arguments. A token that only reads gets `meetings_list`,
`meeting_get`, `meeting_calls_list`, `meeting_settings_get`, `meeting_people`, `meeting_guests_list`,
`meeting_recordings_list`, `meeting_transcripts_list`, `meeting_transcripts_search` and `meeting_transcript_read`. A
field a tool doesn't know is refused by its name. The descriptions, and the reason a tool gives when it turns the holder
away (`403`) or the meeting's state doesn't allow it now (`409`), come in the language `McpHolder::speaking` sets.

## Real time

`channels::<User>` authorizes the private channel `meetings.members.person.{id}` for that person alone, while they may
use meetings. Each change tells the application by an event once its transaction commits, broadcast on the channels of
the members it is for: `MeetingCreated`, `Invited`, `ParticipantRemoved`, `CallAnswered`, `ChatOpened`, `MeetingEnded`,
`GuestWaiting`, `GuestAnswered` (to the hosts), `ConsentChanged` (of someone who declined only to themselves),
`RecordingAllowed`, `RecordingStarted`, `RecordingEnded`, `RecordingUnavailable` and `RecordingResumed` (to the hosts
and who started it), `TranscriptReady` (to a scheduled meeting's hosts and who was in the room and still takes part) and
`MissedCallsSeen` (to who saw them). `MeetingCreated` names its creator as the application shows them (`by_profile`), so
a page shows who calls without asking. `AttendeeJoined` and `AttendeeLeft`, from the media server's reports,
`TrackRecordingStarted`, `TrackRecordingEnded`, `TrackLost`, `RecordingAccessed` and `RecordingDeleted`, and
`HostReplaced`, after a host's account was deleted or they may not be in meetings any more, and `MeetingDeleted` are for
the application's own listeners and aren't broadcast.

## Pages

With the feature `ui`, `laravel meetings:ui` writes the pages and components into `resources/js` of the application, as
`laravel chat:ui` does the chat's, and `assert_ui_current` fails a test of the application until it ran again after an
update. They use the application's shadcn/ui components and, for the room, livekit-client at exactly `LIVEKIT_CLIENT`
(2.26.3): the command writes nothing until `package.json` names it (`npm install --save-exact livekit-client@2.26.3`),
and sonner, shadcn/ui's toaster, whose `<Toaster />` the application's layout shows (`npx shadcn@latest add sonner`).
Only the room's chunk carries the client; a guest's lobby loads it once a host let them in.

| Page | Shows |
|---|---|
| `vendor/meetings/Index` | the reader's meetings on a shelf: open, running now, past; scheduling, and calling someone |
| `vendor/meetings/Calls` | the reader's calls, with a button that calls back, and the switch of their ringtone; opening it marks the missed ones as seen |
| `vendor/meetings/Show` | camera and microphone before the room, the participants with a host's controls and, at the reader's own name, leaving once they confirm, guests; a host's switch whether the meeting may be recorded; whether the reader may be recorded and written down, which they withdraw here after the meeting, too; the recordings they may hear, with a player, and for who may, downloading, deleting and deleting someone's tracks on request; the transcripts they may read, with a search in each and the text to download, and for who may, deleting |
| `vendor/meetings/Transcripts` | the transcripts of every meeting the reader may read, and a search through all of them |
| `vendor/meetings/Recordings` | the recordings of every meeting, for who may `ManageRecordings` |
| `vendor/meetings/Room` | everyone's camera and screen with sound, the reader's buttons, the chat and the people beside it; while it is recorded, that it is or that it is interrupted, who is recorded and whose words are written down, and the question whether the reader agrees to what is kept; for who may record, the choice of what to keep, or who started the recording that runs; for a host, allowing it where it isn't |
| `vendor/meetings/Guest` | a guest's name, their consent and, apart from it, whether they may be recorded and written down, waiting until a host lets them in, then the room |

`vendor/meetings/Show` offers to leave only in a meeting that was scheduled and isn't over; a call and a huddle offer no
such button. A host alone in it is asked whether to end it or leave it open: left open, it runs without anyone until its
planned end, and nobody can invite them again. A guest in the room counts, one who waits does not.

While a call rings, the caller's room says for whom, with a quiet ringback (425 Hz, a second in five, once the caller
acted on the page, as browsers want) and a button that hangs up for both; leaving the room hangs up too, and „End for
everyone“ waits until someone came in. A call declined or missed says so by name in a toast, and the call's page offers
who called to call again; who hung up themselves reads that they did, in the same tab.

In the room, cameras come a page at a time, nine at a desk and four on a phone; a shared screen, or in the speaker
view whoever speaks, is shown large with four cameras beside it. A tile that isn't shown has no element for its video,
so the client subscribes to no video it doesn't draw. Raised hands and reactions go from browser to browser over the
room's data channel, and the application keeps none of them; someone who comes in later hears of a raised hand from
its owner. The reader switches microphone, camera and, where the browser allows it, speaker without leaving; is
offered a button when the browser holds the sound back until a click, as Safari does; and a phone's screen stays on
while the room is open.

What the application puts into its own frame comes from `resources/js/vendor/meetings/`:

- `IncomingCall` (`ringing.tsx`): the calls that ring, over every page: a window in the middle with who calls, and a
  toast with the same buttons, which stays when Escape closes the window. Accepting opens the room. It rings with a
  sound in one of the reader's tabs, once they acted on the page, unless they turned it off, and vibrates where the
  device can.
- `RingtoneSetting` (`settings.tsx`): the switch of that sound, for the application's own settings page.
- `TranscriptReadyToast` (`ready.tsx`): says that the transcript of a meeting the reader was in is ready, with a button
  that opens the meeting.
- `RunningMeetings` (`running.tsx`): a banner while the reader's meetings run, from
  `meetings_of(member, Shelf::Running, None)`, which the application shares with its pages; their count beside the
  menu entry is the application's own, so the frame of every page doesn't load the meetings' texts.
- `HuddleButton` (`huddle.tsx`): for the head of a conversation, through the chat's `ChatSlots`.
- `MeetingSlots` (`slots.tsx`): the application hands the room the chat's `ConversationPanel`, so the meetings carry
  no chat of their own.

The texts come in German and English, and an application overrides any of them under the same key in the
translations it shares with its pages. German addresses members as “du” and guests as “Sie”: of a text both see, such
as the question for a consent, an application overrides the guest's wording under the key with `_guest`, such as
`meetings.recording.question_guest`.

What the server says, a field's validation, a refusal and the tools' descriptions, comes in the request's language,
the framework's `APP_LOCALE` or `lang::set_locale`. German comes with the package, `lang/de.json`, under the English
text; for another language or your own wording, add the English text to your `lang/<locale>.json`, which wins over the
package's.

## What the browser must allow

The room sends the camera, the microphone and a shared screen to the media server, and keeps a phone's screen on. An
application that sends security headers lets the room's pages do so:

- `Content-Security-Policy`: `connect-src` names the media server, `wss://` and `https://` (livekit-client asks both),
  beside the application's own origin.
- `Permissions-Policy`: `camera`, `microphone`, `display-capture` and `screen-wake-lock`, each for `(self)`. A strict
  policy without `screen-wake-lock` shows no error: the browser refuses the wake lock, and in a long meeting the
  phone's screen goes dark.

## Rules every change keeps

- Each change is one function, which a route, an MCP tool and the application's own code all call. It runs in one
  transaction that locks the meeting's row first, then reads, checks and writes: a host who lets a guest in and another
  who turns them away, a join and the end, an answer to a call and the job that marks it missed take turns, and a
  refusal comes before anything is written. On SQLite, which has no row locks, a write that changes nothing takes the
  database's lock first. The ignored tests in `tests/meetings/concurrency.rs` run such changes at the same time on
  PostgreSQL, MySQL, MariaDB and SQLite.
- Two huddles can't run in one conversation: the column `running_key` is unique, and the second start takes part in
  the first.
- Who doesn't take part gets `404`, so a meeting's existence stays hidden. A participant who may not do something gets
  `Refused` (`403`), and a change that comes too late `NotNow` (`409`), each with one of the package's messages.
- Reading takes the same statements however many meetings and participants there are: the list one, a meeting four, a
  fifth for a host's guests, one more for the recording of a meeting that allows one, and one more for what the
  recordings asked the reader when it was recorded. Its recordings take three
  more, with their tracks and whose they are, and the list of every recording four, with the meetings' titles. Its
  transcripts take three, with their speakers and what is still waiting.

## Limitations

- One application database: the tables have no column for a tenant.
- The media server's webhooks come through one address and one key for the whole application.
- Only sound is recorded, and only onto local disks. A file is decrypted for the mix and for its transcript only, the
  mix in a private folder that is deleted afterwards.
- A transcript is text alone: no summary, and no notice to who took part when it is ready.
- Muting others in the room comes in a later version; guests don't see the meeting's chat.
- Someone taken out or turned away who connects again within the minute their token lasts is in the room until the
  media server's report of it arrives and the package takes them out again, a moment later.

## Developing

- `cargo test --all-features --locked` against the database `DATABASE_URL` names: PostgreSQL, MySQL, MariaDB or SQLite
  (`-- --test-threads=1`), each test on a copy of its own.
- Without features, as an application without Inertia gets the crate, CI's job Core alone:
  `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`. With every combination of the
  features, CI's job Features: `scripts/check-features.sh` lints the library and its tests with each.
  `scripts/rust-like-ci.sh` runs CI's Rust, Core alone, Features and database jobs in Docker with the Rust CI pins.
- The tests of changes at the same time empty their database: the suite leaves them out, and they run only when
  `MEETINGS_CONCURRENCY` names the same database as `DATABASE_URL`. `scripts/concurrency.sh` runs them on databases of
  its own; CI runs them, too. On MySQL and MariaDB a full-text search finds only lines that are committed, which a
  test of the suite never is: there, the search of transcripts is tested among them.
- `npm ci`, then `npm test`, `npm run types:check` and `npm run check` for the pages. `MEETINGS_BLESS=1 cargo test
  --all-features pages::` writes the page types in `resources/js/wayfinder` anew.
- `tests/meetings/live.rs` runs against a real LiveKit server and its client `lk`, as its documentation says; the suite
  and CI leave it out.

## License

MIT, see [LICENSE](LICENSE).
