//! The package's pages and components for the application's frontend. They come with the crate, so `cargo update`
//! brings the pages that belong to the handlers; `laravel meetings:ui` writes them into the application, where Vite
//! builds them with its own pages.
//!
//! The pages are built from the application's shadcn/ui components, which shadcn puts at `@/components/ui/<name>` in
//! every application, so they look like the rest of it. The room talks to the media server with livekit-client, which
//! the application installs: the command checks both before it writes anything.

use std::path::Path;

use laravel::config::Section;
use laravel::config::app::App;
use laravel::console::{Console, command};
use laravel_rust_support::Pages;

/// Every file the package writes, by its path under `resources/js`, the same in this repository and in the
/// application. A test checks the list against the folders.
const PAGES: Pages = laravel_rust_support::pages![
    "pages/vendor/meetings/Calls.tsx",
    "pages/vendor/meetings/Guest.tsx",
    "pages/vendor/meetings/Index.tsx",
    "pages/vendor/meetings/Recordings.tsx",
    "pages/vendor/meetings/Room.tsx",
    "pages/vendor/meetings/Show.tsx",
    "pages/vendor/meetings/Transcripts.tsx",
    "vendor/meetings/answers.ts",
    "vendor/meetings/api.ts",
    "vendor/meetings/call.tsx",
    "vendor/meetings/devices.tsx",
    "vendor/meetings/frame.tsx",
    "vendor/meetings/huddle.tsx",
    "vendor/meetings/i18n.ts",
    "vendor/meetings/icons.tsx",
    "vendor/meetings/kept.tsx",
    "vendor/meetings/people.tsx",
    "vendor/meetings/ready.tsx",
    "vendor/meetings/realtime.ts",
    "vendor/meetings/recording.tsx",
    "vendor/meetings/ringing.tsx",
    "vendor/meetings/room-devices.tsx",
    "vendor/meetings/room.tsx",
    "vendor/meetings/running.tsx",
    "vendor/meetings/schedule.tsx",
    "vendor/meetings/settings.tsx",
    "vendor/meetings/shelves.tsx",
    "vendor/meetings/shown.ts",
    "vendor/meetings/signals.ts",
    "vendor/meetings/slots.tsx",
    "vendor/meetings/stage.tsx",
    "vendor/meetings/toasts.ts",
    "vendor/meetings/tones.ts",
    "vendor/meetings/transcripts.tsx",
];

/// The version of livekit-client the room is written and tested against, which the application installs exactly.
pub const LIVEKIT_CLIENT: &str = "2.26.3";

/// Write the package's pages into `resources/js`, replacing what an earlier version wrote there.
///
/// Writes nothing while the application's `package.json` doesn't name livekit-client at [`LIVEKIT_CLIENT`], while a
/// shadcn/ui component the pages use is missing, or while a file of the application's own or a symbolic link is
/// where a page goes, and says what to do.
#[command("meetings:ui")]
pub async fn write(app: Section<App>, console: &mut Console) -> laravel::Result<u8> {
    let package_json = app.base_path.join("package.json");
    if let Some(missing) = livekit_client_missing(&package_json).or_else(|| sonner_missing(&package_json)) {
        console.error(missing);
        return Ok(1);
    }
    match PAGES.write(&app.resource_path("js")) {
        Ok(written) => {
            console.success(written.to_string());
            Ok(0)
        }
        Err(refusal) => {
            console.error(refusal.to_string());
            Ok(1)
        }
    }
}

/// What to do when `package_json` doesn't name livekit-client at [`LIVEKIT_CLIENT`] among its dependencies.
fn livekit_client_missing(package_json: &Path) -> Option<String> {
    match named_version(package_json, "livekit-client") {
        Some(version) if version == LIVEKIT_CLIENT => None,
        Some(version) => Some(format!(
            "The room is written for livekit-client {LIVEKIT_CLIENT}, but package.json names {version}: run \
             `npm install --save-exact livekit-client@{LIVEKIT_CLIENT}`, then this command again."
        )),
        None => Some(format!(
            "The room needs livekit-client: run `npm install --save-exact livekit-client@{LIVEKIT_CLIENT}`, then \
             this command again."
        )),
    }
}

/// What to do when `package_json` doesn't name sonner, which shows a ringing call's toast in the application's toaster.
fn sonner_missing(package_json: &Path) -> Option<String> {
    named_version(package_json, "sonner").is_none().then(|| {
        "The toast of a ringing call needs sonner, the toaster of shadcn/ui: run `npx shadcn@latest add sonner`, show \
         its `<Toaster />` in the application's layout, then run this command again."
            .to_owned()
    })
}

/// The version `package_json` names for `package` among its dependencies.
fn named_version(package_json: &Path, package: &str) -> Option<String> {
    let named: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(package_json).ok()?).ok()?;
    ["dependencies", "devDependencies"]
        .iter()
        .find_map(|group| named[group][package].as_str().map(str::to_owned))
}

/// Fails the test when the application's copy of the pages, in `resources_js`, isn't the one of this version.
///
/// Call it in a test of the application, so `cargo update` turns the suite red until `laravel meetings:ui` ran.
///
/// ```no_run
/// #[test]
/// fn the_pages_of_the_packages_are_current() {
///     laravel_rust_meetings::assert_ui_current("resources/js");
/// }
/// ```
///
/// # Panics
///
/// When a file is missing, differs, or doesn't belong to the package.
pub fn assert_ui_current(resources_js: impl AsRef<Path>) {
    PAGES.assert_current(resources_js.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_every_file_of_the_package_folders() -> std::io::Result<()> {
        let unlisted = PAGES.unlisted(&Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/js"))?;

        assert!(unlisted.is_empty(), "not in PAGES: {unlisted:?}");
        Ok(())
    }

    #[test]
    fn the_pages_need_the_shadcn_components_they_import() {
        assert_eq!(
            PAGES.shadcn_components().into_iter().collect::<Vec<_>>(),
            [
                "avatar", "badge", "button", "checkbox", "dialog", "empty", "field", "input", "select", "switch"
            ]
        );
    }

    #[test]
    fn the_package_json_of_this_repository_pins_the_client_the_room_is_written_for() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("package.json");

        assert_eq!(livekit_client_missing(&here), None);
        assert_eq!(sonner_missing(&here), None);
    }

    #[test]
    fn an_application_without_the_client_or_with_another_is_told_what_to_run() {
        let dir = std::env::temp_dir().join(format!("meetings-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let package = dir.join("package.json");

        std::fs::write(&package, r#"{ "dependencies": { "react": "^19" } }"#).unwrap();
        let missing = livekit_client_missing(&package).unwrap();
        let no_toaster = sonner_missing(&package).unwrap();
        std::fs::write(&package, r#"{ "dependencies": { "livekit-client": "^2.20.0" } }"#).unwrap();
        let other = livekit_client_missing(&package).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(
            missing.contains("npm install --save-exact livekit-client@2.26.3"),
            "{missing}"
        );
        assert!(other.contains("names ^2.20.0"), "{other}");
        assert!(no_toaster.contains("npx shadcn@latest add sonner"), "{no_toaster}");
    }
}
