# laravel-rust-meetings

An open-source Laravel for Rust package for meetings: huddles, scheduled meetings and calls for people, AI agents and
guests, on a media server the application runs, in the application's own database. The crate is meant to be read and
reused by others, so it is held to library standards, not application standards. It follows the
`laravel-rust-packages` pattern of all our packages: a headless core with routes, optional features for the pages and
MCP, the same layout, CI and README as the others.

## Layout

- The crate is the repository root: `src/`, tests of the public API in `tests/`, inner workings in the modules' own
  tests.
- `.agents/skills/` — agent skills (see Skills below).

## Commands

- Lint: `cargo clippy --all-targets --all-features --locked -- -D warnings`
- Test: `cargo test --all-features --locked`, against the database `DATABASE_URL` names: PostgreSQL, MySQL, MariaDB
  or SQLite (`-- --test-threads=1`), each test on a copy of its own. The SQL is meant for all four; CI tests each.
- Format: `cargo fmt --all`
- Docs:
  `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --features laravel-rust/database-postgres --locked`
- No `cargo package`: the crate goes to applications by its tag, not to crates.io, and depends on laravel-rust-chat by
  its tag, which `cargo package` refuses.
- Dependencies: `cargo deny check`; `scripts/deny-like-ci.sh` runs it as CI does (needs Docker). `cargo shear
  --deny-warnings --locked` finds crates nothing uses.
- Every combination of the features: `scripts/check-features.sh` lints the library and its tests with each, as CI's
  job Features.
- CI's Rust: `scripts/rust-like-ci.sh` runs the Rust, Core alone, Features and database jobs with the Rust CI pins
  (`.github/rust-version`), in Docker, against databases of its own. Core alone checks the crate without its
  features, as an application without Inertia gets it: `cargo clippy --all-targets --locked -- -D warnings` and
  `cargo test --locked`.
- Changes at the same time: `scripts/concurrency.sh` runs the ignored tests of `tests/meetings/concurrency.rs` on
  databases of its own. `tests/meetings/live.rs` runs against a real LiveKit server, as its documentation says.

## Skills

Load the relevant skill under `.agents/skills/` (Claude Code finds them through `.claude/skills`; `skills-lock.json`
pins the ones installed with `npx skills add`):

- `writing-laravel-rust-apps` — locating the version-matched framework docs (`node scripts/docs-path.mjs`),
  structure and Rust style. Never guess a Laravel for Rust API from Laravel for PHP.
- `database-and-models`, `validation-and-input`, `queues-and-workflows`, `testing-laravel-rust-apps` — the framework
  parts this crate builds on.
- `rust-best-practices` — general Rust: borrowing, errors, clippy, docs.

When skills disagree, the Laravel for Rust skills win for anything the framework covers.

## Rules for the crate

- Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html) and the
  [Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines/). The public API reads like Laravel's:
  names say the effect, no boolean arguments, every public item documented.
- Lints live in `Cargo.toml` (the Pragmatic Rust Guidelines' set, plus: no `unsafe`, no
  `unwrap`/`expect`/`panic!`/`todo!` outside tests, no `#[allow]`); `lib.rs` adds `missing_docs` and
  `missing_debug_implementations`. Fix a lint rather than silencing it; when silencing is right, use
  `#[expect(.., reason = "..")]`.
- Standards first: a token follows RFC 7519 and LiveKit's open protocol, a guest link is a signed URL of the
  framework, and a test names the case the standard decides.
- A value is a type made only by parsing, never a string checked later: what isn't valid can't be stored.
- Every text the package answers with goes through `laravel::lang`, its English as the key, and its German is in
  `lang/de.json`.
- The package knows nothing of an application's people, agents, roles or records: a member is a key of the chat, a
  context a kind and a key, and who may do what the application answers (`MeetingAccount`, `MeetingDirectory`).
- Live sound and pictures never pass the application; only a recording does, once the media server wrote it: sealed
  on a local disk as soon as it arrives (`src/sealing.rs`), in plain text after that only for the mix, in a private
  folder that is deleted afterwards, and played only after the right and the recording are checked. The media server
  is behind the trait `MediaServer`; nothing of LiveKit leaves `src/livekit.rs`, and its API secret is never printed,
  logged or serialized.
- Every new dependency is justified (license, maintenance, why the framework doesn't cover it) in a comment next to
  it; `cargo deny check` stays green, and an ignored advisory says why and when it goes.
- Every change of a meeting keeps one order: transaction, lock the meeting's row, read, check, write. The ignored tests
  in `tests/meetings/concurrency.rs` run changes at the same time on each database, in CI and with
  `scripts/concurrency.sh`. A route and an MCP tool check the rights and the meeting before they read their input.
- Nobody is recorded without a `Consented`, and nothing starts before the room shows that it is recorded. What is
  recorded follows the database through `SyncRecording` alone; no other code starts or stops a capture. Stopping comes
  first in it and waits for no other step. A request whose answer got lost isn't one that was refused: its row and file
  name stay. No token of a browser may administer a room.
- What a change means for the media server runs in a queued job after the commit, never in the request's transaction.
- The database checks each kind column against the variants of its enum. A new variant of `MeetingKind`, `Role`,
  `CallState`, `ConsentKind` or `RecordingState` comes with a new migration that replaces the check; the old migrations
  stay as they are.
- No dead code, leftovers or comments that narrate the code; comments only for a non-obvious *why*.
- Every text exists in English and German: the package's German is in `lang/de.json`; the README
  in both.
- Semver: anything public (types, functions, routes, translation keys, tables) changes only in a new minor version
  while the crate is 0.x, with a `CHANGELOG.md` entry.
