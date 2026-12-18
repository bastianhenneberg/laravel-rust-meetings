//! The routes of a meeting's transcripts: the list, the lines of one with a search in them, the text to download, and
//! deleting one; and the search through every transcript the user may read.

use laravel::http::NoContent;
use laravel::prelude::*;

use crate::{MeetingId, MeetingUser, Transcript, TranscriptId, TranscriptLine};

/// `GET /{meeting}/transcripts`: the transcripts the user may read, the newest first, without their lines.
pub(crate) async fn index<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Json<Vec<Transcript>>> {
    Ok(Json(crate::transcripts_of(id, &*user).await?))
}

/// The words a line is to have.
#[laravel::query]
pub(crate) struct LinesQuery {
    q: Option<String>,
}

/// `GET /{meeting}/transcripts/{transcript}`: the lines of the transcript in the order they were said; with `?q=`,
/// those that have the words.
pub(crate) async fn show<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, transcript)): Params<(MeetingId, TranscriptId)>,
    Query(LinesQuery { q }): Query<LinesQuery>,
) -> laravel::Result<Json<Vec<TranscriptLine>>> {
    Ok(Json(
        crate::read_transcript(id, transcript, &*user, q.as_deref()).await?,
    ))
}

/// `GET /{meeting}/transcripts/{transcript}/text`: the transcript as a text file to keep, a line each as
/// `[hh:mm:ss] Name: words`.
pub(crate) async fn show_text<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, transcript)): Params<(MeetingId, TranscriptId)>,
) -> laravel::Result<Response> {
    let text = crate::transcript_text(id, transcript, &*user).await?;
    Ok(Response::new(text)
        .with_header("content-type", "text/plain; charset=utf-8")
        .with_header(
            "content-disposition",
            format!("attachment; filename=\"transcript-{}.txt\"", transcript.get()),
        )
        .with_header("cache-control", "private, no-store")
        .with_header("x-content-type-options", "nosniff"))
}

/// `DELETE /{meeting}/transcripts/{transcript}`: deletes the transcript with all its lines.
pub(crate) async fn destroy<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, transcript)): Params<(MeetingId, TranscriptId)>,
) -> laravel::Result<NoContent> {
    crate::delete_transcript(id, transcript, &*user).await?;
    Ok(NoContent)
}

/// Words to search every transcript for, and the page.
#[laravel::query]
pub(crate) struct SearchQuery {
    pub(crate) q: Option<String>,
    /// The last line of the page before.
    pub(crate) before: Option<i64>,
}

/// `GET /transcripts?q=`: the lines of every transcript the user may read that have the words, the newest first.
#[cfg(not(feature = "ui"))]
pub(crate) async fn search<U: MeetingUser>(
    user: Authenticated<U>,
    Query(SearchQuery { q, before }): Query<SearchQuery>,
) -> laravel::Result<Json<Vec<crate::TranscriptHit>>> {
    let words = q.unwrap_or_default();
    Ok(Json(crate::search_transcripts(&*user, &words, before).await?))
}
