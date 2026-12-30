//! The guide workshop against the add-on's own code: the same shell, the same clicks, the figures Blender 5.2.2 gave
//! (essais/parite_guide says how they were made). Synthetic bone only.
#[allow(dead_code)]
#[path = "../examples/parite_guide.rs"]
mod both;
use rayon::prelude::*;

/// Read when it runs: the test program may have been taken to another computer (Windows).
fn kept_in() -> String { std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into()) + "/tests/parite_guide" }

#[test]
fn every_part_has_the_figures_of_blender() {
    let at = kept_in();
    let kept = both::json(format!("{at}/blender.json"));
    both::NAMES.par_iter().for_each(|name| {
        let (parts, said) = both::parts(&at, name);
        assert_eq!(said, "", "{name}");
        for (file, m) in parts {
            let (mine, theirs): (Vec<f64>, Vec<f64>) = (both::figures(&m), kept.get(&file).list().iter().map(|n| n.num().unwrap()).collect());
            assert!((mine[0] / theirs[0] - 1.0).abs() < 1e-4, "{file}: volume {} / {}", mine[0], theirs[0]); // 0.01 %
            for k in 2..8 { assert!((mine[k] - theirs[k]).abs() < 1e-3, "{file}: box {} / {}", mine[k], theirs[k]); } // 0.001 mm
            assert!(kernel::repair::is_closed(&m.tris), "{file}: open");
            assert_eq!(kernel::topology::components(m.verts.len(), &m.tris).1, if file == "complet_chape" { 2 } else { 1 }, "{file}: pieces");
        }
    });
}

#[test]
fn the_shell_stops_where_blender_stops_it() {
    let dir = std::env::temp_dir().join(format!("omfs_parite_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = dir.to_str().unwrap();
    both::bone(at, None);
    let (mut c, bone) = both::case(at);
    both::paint(at, &mut c, bone);
    std::fs::remove_dir_all(&dir).unwrap();
    plan::guide::extract(&mut c, &Default::default()).unwrap();
    let id = plan::guide::target(&c, None).unwrap();
    let area = plan::guide::shell(&c, id).unwrap().sheet.area();
    // Blender: 386.85 mm² for 439.19 mm² painted. One edge of this bone (0.78 mm) all around would be 60 mm².
    assert!((area - 386.85).abs() < 30.0, "{area}");
}
