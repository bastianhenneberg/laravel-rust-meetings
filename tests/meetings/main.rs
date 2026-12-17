//! Meetings as an application uses them: huddles, scheduled meetings, calls, guests, consents, recordings, the media
//! server's reports, and what each change leaves in the database.

mod calls;
mod chat;
mod common;
mod concurrency;
mod consents;
mod guests;
mod huddles;
mod live;
mod livekit;
#[cfg(feature = "mcp")]
mod mcp;
mod measuring;
#[cfg(feature = "ui")]
mod pages;
mod recordings;
mod reports;
mod routes;
mod scheduling;
mod web;
mod worker;
