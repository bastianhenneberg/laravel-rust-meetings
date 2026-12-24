//! The meetings' messages in the application's language, with the German they bring.

use laravel::broadcast;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{MeetingAccount, NewMeeting, schedule};
use serde_json::json;

use crate::web::User;
use crate::web::mcp::{german, refused, rpc, token};

#[laravel::test(app = german)]
async fn a_german_application_answers_in_german(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).with_members(vec![grace.member()]);
    let m = schedule(ada.member(), review).await?.id;

    app.post("/meetings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "title": "Review", "starts_at": "2207-01-01T10:00:00Z" }))
        .await
        .assert_unprocessable()
        .assert_json_path(
            "errors.starts_at.0",
            "Wählen Sie einen Beginn höchstens 12 Monate ab heute.",
        );
    let end = |user: &User| {
        app.post(format!("/meetings/{m}/end"))
            .header("accept", "application/json")
            .acting_as(user)
    };
    end(&grace)
        .await
        .assert_forbidden()
        .assert_json_path("message", "Das kann nur die Leitung dieses Meetings.");
    end(&ada).await.assert_successful();
    app.post(format!("/meetings/{m}/token"))
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_status(409)
        .assert_json_path("message", "Dieses Meeting ist beendet.");

    let tools = rpc(&app, &token(&ada).await?, "tools/list", json!({})).await.json();
    let create = tools["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "meeting_create"));
    assert_eq!(
        create.map(|tool| tool["description"].clone()),
        Some(json!(
            "Plant ein Meeting mit Titel, Zeit und Personen oder Agenten, oder startet einen Huddle in einer Unterhaltung."
        ))
    );
    assert_eq!(
        refused(
            &app,
            &token(&grace).await?,
            "meeting_end",
            json!({ "meeting": m.get() })
        )
        .await,
        "Das kann nur die Leitung dieses Meetings."
    );
    Ok(())
}
