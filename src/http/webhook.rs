//! The media server's reports.

use laravel::http::NoContent;
use laravel::prelude::*;

use crate::media::Media;

/// `POST /webhooks/media`: keeps what the media server reports, once its signature holds; `401` otherwise, before
/// anything is read.
pub(crate) async fn store(request: Request) -> laravel::Result<NoContent> {
    let body: &[u8] = request.content().map_or(&[], |body| body.as_ref());
    let event = laravel::resolve::<Media>()
        .await?
        .read_webhook(request.header("authorization"), body)?;
    crate::reports::keep(event).await?;
    Ok(NoContent)
}
