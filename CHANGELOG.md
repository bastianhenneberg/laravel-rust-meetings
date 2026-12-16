# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org).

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
