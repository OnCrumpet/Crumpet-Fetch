use super::*;
use serde_json::json;

fn range(text: &str) -> Range {
    Range::parse(text).unwrap_or_else(|| panic!("{text} should read"))
}

#[test]
fn a_range_says_which_versions_it_is_for() {
    assert!(range(">=0.11.0").fits("0.11.0"));
    assert!(range(">=0.11.0").fits("0.12.3"));
    assert!(!range(">=0.11.0").fits("0.10.1"));
    assert!(range(">=0.10.0, <0.11.0").fits("0.10.1"));
    assert!(!range(">=0.10.0, <0.11.0").fits("0.11.0"));
    assert!(range("<=0.10.1").fits("0.10.1") && !range("<0.10.1").fits("0.10.1"));
    assert!(range(">0.10.0").fits("0.10.1") && !range(">0.10.0").fits("0.10.0"));
    assert!(range("=0.10.1").fits("0.10.1") && !range("=0.10.1").fits("0.10.0"));
    // Fewer numbers stand for noughts; a build's own label is not looked at.
    assert!(range(">=0.11").fits("0.11.0-dev"));
    assert!(range("*").fits("9.9.9") && range("*").fits("not a version"));
    assert!(!range(">=0.1").fits("not a version"));
    // Two bounds on one side: the stricter holds, whatever the order.
    assert_eq!(range(">=0.10, >0.11"), range(">0.11, >=0.10"));
    assert!(!range(">=0.10, >0.11").fits("0.11.0"));
    assert_eq!(range("<0.12, <=0.11"), range("<=0.11, <0.12"));
}

#[test]
fn a_range_that_cannot_be_read_is_none() {
    for text in ["", "0.11.0", "~0.11", ">= x", ">=0.11.0,", "^1.2", ">=1.2.3.4", ">=-1"] {
        assert_eq!(Range::parse(text), None, "{text}");
    }
    assert_eq!(range_of(&json!({"fetch": 11})), None);
    assert_eq!(range_of(&json!({"id": "x"})), Some(Range::ANY));
}

#[test]
fn ranges_that_share_a_version_overlap() {
    assert!(!range("<0.11.0").overlaps(&range(">=0.11.0")));
    assert!(range("<=0.11.0").overlaps(&range(">=0.11.0")));
    assert!(range(">=0.10, <0.12").overlaps(&range(">=0.11")));
    assert!(!range("=0.10.0").overlaps(&range("=0.10.1")));
    assert!(range("*").overlaps(&range("=0.10.1")));
}

fn entry(id: &str, fetch: Option<&str>, note: &str) -> Value {
    let mut one = json!({"id": id, "note": note});
    if let Some(fetch) = fetch {
        one["fetch"] = json!(fetch);
    }
    one
}

/// What a reader does with an entry: reads its note, and cannot read one marked so.
fn note(entry: Value) -> Option<String> {
    let note = entry.get("note")?.as_str()?.to_string();
    (note != "unreadable").then_some(note)
}

#[test]
fn of_copies_side_by_side_each_version_takes_the_one_for_it() {
    let list = vec![
        entry("chrome", Some("<0.11.0"), "for 0.10"),
        entry("chrome", Some(">=0.11.0, <0.12.0"), "for 0.11"),
        entry("chrome", Some(">=0.12.0"), "for 0.12 on"),
        entry("vlc", None, "for every one"),
    ];
    let notes = |version: &str| choose(list.clone(), version, note).chosen;
    assert_eq!(notes("0.10.1"), ["for 0.10", "for every one"]);
    assert_eq!(notes("0.11.4"), ["for 0.11", "for every one"]);
    assert_eq!(notes("1.0.0"), ["for 0.12 on", "for every one"]);
    // Should two fit after all, the one that starts later is the newer word.
    let both = vec![entry("x", Some(">=0.10"), "older"), entry("x", Some(">=0.11"), "newer")];
    assert_eq!(choose(both, "0.11.0", note).chosen, ["newer"]);
}

#[test]
fn an_entry_for_newer_versions_only_is_left_out_and_said() {
    let list = vec![entry("new-thing", Some(">=0.12.0"), "later"), entry("old-thing", Some("<0.9"), "gone")];
    let chosen = choose(list, "0.11.0", note);
    assert!(chosen.chosen.is_empty() && chosen.unreadable.is_empty());
    assert_eq!(chosen.left_out, ["new-thing", "old-thing"]);
    assert_eq!(chosen.for_newer, ["new-thing"]);
}

#[test]
fn an_entry_that_cannot_be_read_is_skipped_alone_and_its_last_good_copy_stands() {
    let list = vec![
        entry("a", None, "a, new"),
        entry("b", None, "unreadable"),
        entry("c", Some("~0.11"), "c, new"),
        json!({"note": "no id at all"}),
        entry("d", None, "d, new"),
    ];
    let chosen = choose(list, "0.11.0", note);
    assert_eq!(chosen.chosen, ["a, new", "d, new"]);
    assert_eq!(chosen.unreadable, ["b", "c"]);
    // What last worked, by id: b and c stand, the gone one does not come back.
    let kept: Vec<(String, String)> =
        ["a", "b", "c", "gone"].iter().map(|id| (id.to_string(), format!("{id}, last good"))).collect();
    let listed = Chosen {
        chosen: chosen.chosen.iter().map(|n| (n[..1].to_string(), n.clone())).collect(),
        unreadable: chosen.unreadable.clone(),
        left_out: chosen.left_out.clone(),
        for_newer: chosen.for_newer.clone(),
    };
    let used: Vec<String> = with_last_good(Some(&listed), &kept, |one| &one.0).into_iter().map(|one| one.1).collect();
    assert_eq!(used, ["a, new", "d, new", "b, last good", "c, last good"]);
    // No list at all: every last good copy.
    assert_eq!(with_last_good(None, &kept, |one| &one.0), kept);
}

#[test]
fn an_unreadable_copy_beside_one_that_works_does_not_count_against_it() {
    let list = vec![entry("a", Some(">=0.11"), "unreadable"), entry("a", Some("<0.12"), "works")];
    let chosen = choose(list, "0.11.0", note);
    assert_eq!(chosen.chosen, ["works"]);
    assert!(chosen.unreadable.is_empty());
}

#[test]
fn a_list_in_a_newer_form_is_not_read_and_one_that_is_no_list_neither() {
    assert_eq!(entries(r#"{"format": 2, "recipes": [{"id": "a"}]}"#, "recipes").map(|e| e.len()), Some(1));
    // Fields of the list's own that this copy does not know are passed by.
    assert!(entries(r#"{"format": 1, "published": "today", "recipes": []}"#, "recipes").is_some());
    assert!(entries(r#"{"recipes": []}"#, "recipes").is_some());
    assert_eq!(entries(&format!(r#"{{"format": {}, "recipes": []}}"#, LIST_FORMAT + 1), "recipes"), None);
    assert_eq!(entries(r#"{"format": 0, "recipes": []}"#, "recipes"), None);
    assert_eq!(entries(r#"{"format": "two", "recipes": []}"#, "recipes"), None);
    assert_eq!(entries(r#"{"recipes": {"a": 1}}"#, "recipes"), None);
    assert_eq!(entries("<html>", "recipes"), None);
}

#[test]
fn the_checks_name_what_a_version_would_refuse_and_copies_that_overlap() {
    let list = json!({"format": 2, "recipes": [
        entry("a", Some("<0.11"), "fine"),
        entry("a", Some(">=0.11"), "unreadable"),
        entry("b", Some(">=0.10"), "fine"),
        entry("b", Some(">=0.12"), "fine"),
        entry("c", Some("soon"), "fine"),
    ]})
    .to_string();
    let why = |entry: &Value| note(entry.clone()).is_none().then(|| "it cannot be read".to_string());
    let said = problems(&list, "recipes", "0.11.0", why);
    assert_eq!(said.len(), 3, "{said:#?}");
    assert!(said[0].starts_with("a (entry 2): Crumpet Fetch 0.11.0 refuses it"), "{said:#?}");
    assert!(said[1].starts_with("b (entry 4): another entry of b"), "{said:#?}");
    assert!(said[2].starts_with("c (entry 5): its \"fetch\""), "{said:#?}");
    // For 0.10, the unreadable copy is not one it reads.
    assert_eq!(problems(&list, "recipes", "0.10.1", why).len(), 2);
    assert_eq!(problems("[]", "recipes", "0.11.0", why).len(), 1);
}

#[test]
fn a_kept_file_is_written_whole() {
    let dir = std::env::temp_dir().join(format!("crumpet-kept-{}", std::process::id()));
    let file = dir.join("deep").join("kept.json");
    keep(&file, "one").unwrap();
    keep(&file, "two").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
    assert!(!file.with_extension("json.part").exists());
    let _ = std::fs::remove_dir_all(dir);
}
