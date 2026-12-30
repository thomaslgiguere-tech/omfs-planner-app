//! Where the cuts between the teeth are proposed on arches given alone, without a CBCT, for a trial outside the window:
//! `traits <arch.stl> [turned | net]` (net: borders cleaned as in step 1). Prints each contact in the scan's coordinates; writes nothing.
use kernel::glam::{DAffine3, DMat3, DVec3};
use plan::case::{Case, Role};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut m = kernel::mesh::read_stl(&std::fs::read(&a[1]).unwrap()).unwrap();
    let mut back = DAffine3::IDENTITY;
    if a.len() > 2 && a[2] != "net" { // the patient's axes: left, posterior, superior
        let r = DAffine3::from_mat3(DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y));
        (m, back) = (m.moved(&r), r.inverse());
    }
    let mut c = Case::default();
    let id = c.add("Arcade", Role::Scan, m).id;
    c.occlusion.upper = Some(id);
    if a.len() > 2 && a[2] == "net" { let o = c.get_mut(id).unwrap(); o.mesh = kernel::fringe::clean(&o.mesh, 1.0, 60.0, 0.02).0.into(); }
    let t = std::time::Instant::now();
    match plan::segments::setup(&c) {
        Ok(s) => { println!("# {} traits, {:?}", s.cuts.len(), t.elapsed()); for k in &s.cuts { let p = back.transform_point3(k.point); println!("{:.2} {:.2} {:.2} {:.1} {}", p.x, p.y, p.z, k.s, k.central as u8); } }
        Err(e) => println!("# {e}"),
    }
}
