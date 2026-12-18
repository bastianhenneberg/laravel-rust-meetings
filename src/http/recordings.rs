//! The routes of a meeting's kept recordings: the list, their sound, deleting one, and withdrawing an attendee's
//! consent on their request.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel_rust_chat::Member;

use crate::http::consent_kind;
use crate::kept::sound;
use crate::{Attendee, GuestId, KeptRecording, MeetingId, MeetingUser, RecordingId};

/// `GET /{meeting}/recordings`: the recordings the user may listen to, the newest first.
pub(crate) async fn index<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Json<Vec<KeptRecording>>> {
    Ok(Json(crate::recordings_of(id, &*user).await?))
}

/// Which page of the recordings of every meeting.
#[cfg(not(feature = "ui"))]
#[laravel::query]
pub(crate) struct AllQuery {
    /// The last recording of the page before.
    before: Option<RecordingId>,
}

/// `GET /recordings`: a page of the recordings of every meeting, the newest first, for whoever may manage them.
#[cfg(not(feature = "ui"))]
pub(crate) async fn all<U: MeetingUser>(
    user: Authenticated<U>,
    Query(AllQuery { before }): Query<AllQuery>,
) -> laravel::Result<Json<Vec<KeptRecording>>> {
    Ok(Json(crate::all_recordings(&*user, before).await?))
}

/// Whether the sound is to keep, rather than to listen to.
#[laravel::query]
pub(crate) struct AudioQuery {
    #[default]
    download: bool,
}

/// `GET /{meeting}/recordings/{recording}/audio`: the sound, from the part the `Range` header asks for; with
/// `?download=1`, as a file to keep.
pub(crate) async fn show_audio<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, recording)): Params<(MeetingId, RecordingId)>,
    Query(AudioQuery { download }): Query<AudioQuery>,
    request: Request,
) -> laravel::Result<Response> {
    sound(id, recording, &*user, request.header("range"), download).await
}

/// `DELETE /{meeting}/recordings/{recording}`: deletes the recording with all its files.
pub(crate) async fn destroy<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, recording)): Params<(MeetingId, RecordingId)>,
) -> laravel::Result<NoContent> {
    crate::delete_recording(id, recording, &*user).await?;
    Ok(NoContent)
}

/// `DELETE /{meeting}/participants/{member}/consents/{kind}`: withdraws a participant's consent on their request, and
/// deletes what was recorded with it.
pub(crate) async fn destroy_member_consent<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, member, kind)): Params<(MeetingId, String, String)>,
) -> laravel::Result<NoContent> {
    let member = member.parse::<Member>().ok().or_abort(404)?;
    crate::withdraw_consent_for(id, Attendee::Member(member), consent_kind(&kind)?, &*user).await?;
    Ok(NoContent)
}

/// `DELETE /{meeting}/guests/{guest}/consents/{kind}`: withdraws a guest's consent on their request, and deletes what
/// was recorded with it.
pub(crate) async fn destroy_guest_consent<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, guest, kind)): Params<(MeetingId, GuestId, String)>,
) -> laravel::Result<NoContent> {
    crate::withdraw_consent_for(id, Attendee::Guest(guest), consent_kind(&kind)?, &*user).await?;
    Ok(NoContent)
}
