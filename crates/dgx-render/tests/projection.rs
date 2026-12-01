//! Project C's world-space geometry (`fb/<scene>.geom`) and compare with the
//! commands C's rasterizer received (`fb/<scene>.cmds`): every coordinate,
//! depth and attribute must match bit for bit (step 2.2).

mod common;

use dgx_golden::fb;
use dgx_render::Command;

#[test]
fn projecting_the_geometry_gives_c_commands() {
    if !fb::available() {
        eprintln!("tests/golden/fb not present; run scripts/sync-goldens.sh to check projection");
        return;
    }
    let mut report = Vec::new();
    for scene in common::raster_scenes() {
        let geometry = fb::load_geometry(&scene).expect("geometry dump present");
        let (frame, _) = fb::load(&scene).expect("command dump present");
        let projection = common::projection(&geometry);

        // C rasterizes all triangles first, then all segments.
        let mut ours: Vec<Command> = Vec::new();
        for t in &geometry.triangles {
            let shader = if t.attr_count > 0 {
                common::shader(t.shader)
            } else {
                dgx_render::Shader::Phong // unused for flat triangles
            };
            projection.triangle(
                &t.v,
                &t.attrs,
                t.attr_count,
                shader,
                t.flat_colour,
                &mut ours,
            );
        }
        for s in &geometry.segments {
            projection.segment(&s.a, &s.b, s.colour, &mut ours);
        }

        let theirs: Vec<Command> = frame.commands.iter().map(common::command).collect();
        if ours.len() != theirs.len() {
            report.push(format!(
                "{scene}: {} commands, C has {}",
                ours.len(),
                theirs.len()
            ));
            continue;
        }
        let differing: Vec<usize> = (0..ours.len())
            .filter(|&i| common::bits(&ours[i]) != common::bits(&theirs[i]))
            .collect();
        if let Some(&first) = differing.first() {
            report.push(format!(
                "{scene}: {} of {} commands differ; first #{first}:\n  ours {:?}\n  C    {:?}",
                differing.len(),
                ours.len(),
                ours[first],
                theirs[first]
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}
