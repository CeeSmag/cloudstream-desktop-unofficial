//! Every setting can be found: each row of a `SettingGroup` has a name and is part of the group's
//! `shown`, otherwise a search that leaves only that row would show it without its heading.

/// The files that hold the settings, one category per component.
const CATEGORIES: [(&str, &str); 2] = [
    (
        "settings_watching.slint",
        include_str!("../ui/settings_watching.slint"),
    ),
    (
        "settings_system.slint",
        include_str!("../ui/settings_system.slint"),
    ),
];

/// The name of the row a line starts: `Some(None)` for a row without one.
fn row_of(line: &str) -> Option<Option<&str>> {
    let line = line.trim();
    let element = line.strip_suffix(" {")?;
    let (name, kind) = match element.split_once(" := ") {
        Some((name, kind)) => (Some(name), kind),
        None => (None, element.rsplit(' ').next()?),
    };
    matches!(kind, "SettingRow" | "SettingBlock").then_some(name)
}

/// What is wrong with the groups of one file.
fn problems(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    // The text before the first group holds no rows.
    for group in source.split("SettingGroup {").skip(1) {
        let title = group
            .lines()
            .find(|line| line.trim().starts_with("title:"))
            .unwrap_or("a group without a title")
            .trim();
        let shown: Vec<&str> = group
            .lines()
            .find_map(|line| line.trim().strip_prefix("shown:"))
            .unwrap_or_default()
            .trim()
            .trim_end_matches(';')
            .split(" || ")
            .collect();
        for row in group.lines().filter_map(row_of) {
            match row {
                Some(name) if shown.contains(&format!("{name}.shown").as_str()) => {}
                Some(name) => found.push(format!("{title} {name} is not in `shown`")),
                None => found.push(format!("{title} has a row without a name")),
            }
        }
    }
    found
}

#[test]
fn every_row_is_named_in_its_groups_shown() {
    for (file, source) in CATEGORIES {
        assert!(source.contains("SettingGroup {"), "{file} has groups");
        assert_eq!(problems(source), Vec::<String>::new(), "{file}");
    }
}

#[test]
fn a_forgotten_row_is_noticed() {
    let source = "SettingGroup {\n title: \"A\";\n shown: one.shown;\n one := SettingRow {\n }\n \
                  two := SettingBlock {\n }\n if x: SettingRow {\n }\n}";
    assert_eq!(problems(source).len(), 2);
}
