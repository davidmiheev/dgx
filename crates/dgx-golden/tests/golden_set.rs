//! The committed golden set is complete, parses, and is pinned to a clean
//! DGraphX commit.

use std::collections::BTreeSet;
use std::fs;

#[test]
fn every_scene_has_numeric_data_and_nothing_else() {
    let script = fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    let mut expected: BTreeSet<String> = dgx_golden::scene_names(&script).into_iter().collect();
    assert!(!expected.is_empty());
    expected.insert("expressions".to_owned());

    let found: BTreeSet<String> = fs::read_dir(dgx_golden::dir().join("numeric"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .map(|name| {
            name.strip_suffix(".txt")
                .expect("only .txt files")
                .to_owned()
        })
        .collect();
    assert_eq!(found, expected);

    for name in &found {
        let golden = dgx_golden::load(name);
        assert!(golden.names().count() > 0, "{name} is empty");
    }
}

#[test]
fn every_scene_records_state_and_camera() {
    let script = fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    for scene in dgx_golden::scene_names(&script) {
        let golden = dgx_golden::load(&scene);
        let dim = golden.value("state.dim").scalar();
        assert!(dim == 2.0 || dim == 3.0, "{scene}: dim {dim}");
        let rotation = golden.value("camera.rotation");
        assert_eq!((rotation.rows, rotation.cols), (3, 3), "{scene}");
    }
}

#[test]
fn source_is_a_clean_commit() {
    let source = fs::read_to_string(dgx_golden::dir().join("SOURCE")).unwrap();
    let commit = source.trim();
    assert!(
        commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "SOURCE must be a full commit hash from a clean checkout, got '{commit}'"
    );
}
