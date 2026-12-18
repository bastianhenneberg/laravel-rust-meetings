//! The meetings' routes, answered as JSON, and the authorization of their channels.
//!
//! Each route for signed-in accounts first asks the application whether the user may use meetings and do what it does
//! ([`MeetingAccount::may`]), then whether they take part in the meeting the path names, and only then reads its input:
//! who may not, or doesn't take part, learns nothing from the answer to input they send.

pub(crate) mod channels;
pub(crate) mod guests;
pub(crate) mod meetings;
#[cfg(feature = "ui")]
pub(crate) mod pages;
pub(crate) mod recordings;
pub(crate) mod transcripts;
pub(crate) mod webhook;

use std::marker::PhantomData;

use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use laravel_rust_chat::{Member, ParseError};

use crate::messages::CONSENT_KIND_INVALID;
use crate::refused::invalid;
use crate::{ConsentKind, MeetingAbility, MeetingUser};

/// The largest body a route reads: a list of invited members at its longest is a few kilobytes.
pub(crate) const BODY_LIMIT: usize = 64 * 1024;

/// Lets through only someone who may do `ability`, before a route reads its input: `403` for everyone else. Behind
/// the framework's `Authenticate`, which turns a guest away.
pub(crate) struct Allows<U> {
    ability: MeetingAbility,
    user: PhantomData<fn() -> U>,
}

impl<U> Allows<U> {
    pub(crate) const fn to(ability: MeetingAbility) -> Self {
        Self {
            ability,
            user: PhantomData,
        }
    }
}

impl<U: MeetingUser> Middleware for Allows<U> {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let user = request.user::<U>().await?.or_abort(401)?;
        laravel::abort_unless(user.may(self.ability).await?, 403)?;
        Ok(next.run(request).await)
    }
}

/// `value`, or a validation error (`422`) under `field` with the message of why it isn't one.
pub(crate) fn parsed<T>(field: &str, value: Result<T, ParseError>) -> laravel::Result<T> {
    value.map_err(|error| invalid(field, error.message()))
}

/// The members `texts` name, such as `p:12`; a validation error under `field` for one that names none.
pub(crate) fn members_of(field: &str, texts: &[String]) -> laravel::Result<Vec<Member>> {
    texts.iter().map(|text| parsed(field, text.parse::<Member>())).collect()
}

fn kind_of_consent(kind: &str) -> Option<ConsentKind> {
    match kind {
        "recording" => Some(ConsentKind::Recording),
        "transcript" => Some(ConsentKind::Transcript),
        _ => None,
    }
}

/// The kind of consent a path names; `404` for none.
pub(crate) fn consent_kind(kind: &str) -> laravel::Result<ConsentKind> {
    kind_of_consent(kind).or_abort(404)
}

/// The kind of consent an argument names; a validation error under `kind` for none.
pub(crate) fn consent_kind_argument(kind: &str) -> laravel::Result<ConsentKind> {
    kind_of_consent(kind).ok_or_else(|| invalid("kind", CONSENT_KIND_INVALID))
}
