//! Check against the add-on: fuse <teeth.stl> <scan.stl> <pose.json>.
use kernel::{Mesh, Progress, mesh};
use plan::json::{Data, Json};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let read = |p: &str| mesh::read(p, &std::fs::read(p).unwrap()).unwrap();
    let (t, s) = (read(&a[1]), read(&a[2]));
    let j = Json::parse(&std::fs::read_to_string(&a[3]).unwrap()).unwrap();
    let pose = kernel::glam::DAffine3::load(j.get("pose")).unwrap();
    println!("teeth {} {} scan {} {}", t.verts.len(), t.tris.len(), s.verts.len(), s.tris.len());
    // With the mandible: the crowns proposed from a pose 0.4 mm off, as after pairs of points, then written out.
    let mut chosen = vec![];
    if let Some(bone) = a.get(4) {
        let mut c = plan::Case::default();
        let off = kernel::glam::DAffine3::from_translation(kernel::glam::DVec3::new(0.2, 0.2, 0.25));
        let i = { let o = c.add("bas", plan::case::Role::Scan, Mesh::new(s.verts.clone(), s.tris.clone())); o.pose = off * pose; o.id };
        c.add("Dents du bas", plan::case::Role::Teeth, Mesh::new(t.verts.clone(), t.tris.clone()));
        c.add("Mandibule", plan::case::Role::Bone, read(bone));
        println!("{}", plan::registration::suggest(&mut c, i).unwrap());
        chosen = plan::registration::of(&c, i).crowns.0.to_vec();
        std::fs::write(format!("{}.v", a[5]), s.verts.iter().flat_map(|v| v.to_array()).flat_map(f32::to_le_bytes).collect::<Vec<u8>>()).unwrap();
        std::fs::write(&a[5], chosen.iter().map(|w| (*w > 0.5) as u8).collect::<Vec<u8>>()).unwrap();
    }
    let f = plan::fusion::fuse(&s, &chosen, &pose, &t, &Progress::default()).unwrap();
    println!("exact {} {} mean {} p95 {} max {} tris {} crown {}", f.exact, f.note, f.fit.mean, f.fit.p95, f.max, f.mesh.tris.len(), f.crowns.iter().filter(|c| **c > 0.5).count());
}
