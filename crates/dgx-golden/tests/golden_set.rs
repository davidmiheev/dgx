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

/// The rasterizer dumps are not committed; check them when they were synced.
#[test]
fn raster_dumps_parse_when_present() {
    if !dgx_golden::fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check it");
        return;
    }
    let script = fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    let raster: Vec<&str> = script
        .lines()
        .filter_map(|l| l.strip_prefix("raster "))
        .map(str::trim)
        .collect();
    assert!(!raster.is_empty(), "the scene script has no raster scenes");
    for scene in raster {
        let (frame, buffers) = dgx_golden::fb::load(scene).expect("dump present");
        assert!(!frame.commands.is_empty(), "{scene}: no commands");
        assert_eq!(buffers.colour.len(), frame.width * frame.height, "{scene}");
        let geometry = dgx_golden::fb::load_geometry(scene).expect("geometry present");
        assert_eq!(
            (geometry.width, geometry.height),
            (frame.width, frame.height),
            "{scene}"
        );
        assert!(!geometry.triangles.is_empty(), "{scene}: no triangles");
    }
}

/// C's window image is its framebuffer with text drawn on top: identical
/// where no text is drawn, within the image tolerance where it is (the text
/// is small); different scenes do not pass.
#[test]
fn window_images_match_their_framebuffers_within_tolerance() {
    use dgx_golden::image::{self, Image, SOLVER_TIME_LABEL, Tolerance};
    if !dgx_golden::fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check it");
        return;
    }
    let framebuffer = |scene: &str| {
        let (frame, buffers) = dgx_golden::fb::load(scene).unwrap();
        Image {
            width: frame.width,
            height: frame.height,
            pixels: buffers.colour,
        }
    };
    let script = fs::read_to_string(dgx_golden::dir().join("scenes.txt")).unwrap();
    for scene in script
        .lines()
        .filter_map(|l| l.strip_prefix("raster "))
        .map(str::trim)
    {
        let window = image::load(scene).expect("image present");
        let c = image::compare(
            &window,
            &framebuffer(scene),
            &[SOLVER_TIME_LABEL],
            Tolerance::default(),
        );
        // Only these scenes draw text over the 3D frame: axis labels, and
        // the solver's grid size, error and iteration count.
        let has_text = matches!(scene, "3d-1-axes" | "3d-2-axes" | "3d-3-axes")
            || ["3d-5", "3d-6", "3d-7"]
                .iter()
                .any(|solver| scene.starts_with(solver));
        assert_eq!(c.differing > 0, has_text, "{scene}: {:?}", c.bbox);
        assert!(
            c.passes(),
            "{scene}: {} of {} pixels differ",
            c.differing,
            c.compared
        );
    }
    let c = image::compare(
        &image::load("3d-1").unwrap(),
        &framebuffer("3d-2"),
        &[],
        Tolerance::default(),
    );
    assert!(
        !c.passes(),
        "different scenes must not pass ({:.1}% differ)",
        100.0 * c.fraction()
    );
}
