//! Meetings as an application uses them: huddles, scheduled meetings, calls, guests, consents, recordings, the media
//! server's reports, and what each change leaves in the database.

mod calls;
mod chat;
mod common;
mod concurrency;
mod consents;
mod expiring;
mod forgetting;
mod guests;
mod huddles;
mod kept;
mod live;
mod livekit;
#[cfg(feature = "mcp")]
mod mcp;
mod measuring;
#[cfg(feature = "ui")]
mod pages;
mod people;
mod recordings;
mod reports;
mod restoring;
mod routes;
mod scene;
mod scheduling;
mod stopping;
mod sweeping;
mod transcripts;
mod web;
mod worker;
