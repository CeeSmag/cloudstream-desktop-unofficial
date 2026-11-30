use std::collections::HashMap;

use slint::{Model, ModelRc};

use super::*;

fn rows<T: Clone + 'static>(model: &ModelRc<T>) -> Vec<T> {
    (0..model.row_count())
        .filter_map(|row| model.row_data(row))
        .collect()
}

#[test]
fn plugin_rows_show_the_version_and_the_trust_switch() {
    let ext = core_model::InstalledExtension {
        file_name: "Good.cs3".to_owned(),
        internal_name: "Good".to_owned(),
        version: 7,
        trusted: true,
        ..core_model::InstalledExtension::default()
    };
    let status = app_services::InstalledStatus {
        extension: ext,
        support: app_services::Support::Supported,
    };
    let [row] = rows(&plugin_rows(&[status], &HashMap::new()))
        .try_into()
        .expect("one");
    assert_eq!(
        (
            row.name.as_str(),
            row.detail.as_str(),
            row.file_name.as_str()
        ),
        ("Good", "v7", "Good.cs3")
    );
    assert!(row.trusted);
    assert!(row.supported);
    assert!(row.note.is_empty());
}

#[test]
fn plugin_rows_show_the_catalog_language_and_the_icon_address() {
    let status = app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            internal_name: "ExampleTube".to_owned(),
            version: 3,
            icon_url: Some("https://img.test/icon.png?s=%size%".to_owned()),
            ..core_model::InstalledExtension::default()
        },
        support: app_services::Support::Supported,
    };
    let languages = HashMap::from([("ExampleTube".to_owned(), "hi".to_owned())]);
    let [row] = rows(&plugin_rows(&[status], &languages))
        .try_into()
        .expect("one");
    assert_eq!(row.detail.as_str(), "v3 · 🇮🇳\u{a0}Hindi");
    assert_eq!(row.icon_url.as_str(), "https://img.test/icon.png?s=128");
    assert!(!row.has_icon, "the picture arrives later");
}

#[test]
fn a_plugin_that_is_not_video_says_why_and_one_not_judged_yet_shows_as_usual() {
    let status = |name: &str, support| app_services::InstalledStatus {
        extension: core_model::InstalledExtension {
            internal_name: name.to_owned(),
            file_name: format!("{name}.cs3"),
            ..core_model::InstalledExtension::default()
        },
        support,
    };
    let shown = rows(&plugin_rows(
        &[
            status(
                "ExampleGame",
                app_services::Support::NotVideo("not a video plugin (it declares Others)".into()),
            ),
            status("Old", app_services::Support::Unknown),
        ],
        &HashMap::new(),
    ));
    assert!(!shown[0].supported);
    assert_eq!(
        shown[0].note.as_str(),
        "Not loaded: not a video plugin (it declares Others). You can remove it."
    );
    assert!(
        shown[1].supported,
        "not judged yet: it loads, so it is shown as usual"
    );
}
