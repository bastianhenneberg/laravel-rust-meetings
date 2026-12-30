//! Meetings as an application uses them: huddles, scheduled meetings, calls, guests, consents, recordings, the media
//! server's reports, and what each change leaves in the database.

mod allowing;
mod calls;
mod chat;
mod common;
mod concurrency;
mod consents;
mod conversations;
mod expiring;
mod forgetting;
mod guests;
mod huddles;
mod kept;
#[cfg(feature = "mcp")]
mod languages;
mod live;
mod livekit;
#[cfg(feature = "mcp")]
mod mcp;
mod measuring;
mod messages;
#[cfg(feature = "ui")]
mod pages;
mod people;
mod rechecking;
mod recordings;
mod reports;
mod restoring;
mod routes;
mod scene;
mod scheduling;
mod settings;
mod stopping;
mod sweeping;
mod transcripts;
mod web;
mod worker;
