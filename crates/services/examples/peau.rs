//! The skin and the pharynx of a CBCT by their gray values, without a window:
//!   peau <folder with the CBCT> <folder for the two STL> [HU]
use kernel::Progress;
use plan::case::{Case, Role};
use std::time::Instant;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    let (mut c, p) = (Case::default(), Progress::default());
    println!("{}", services::import::everything(vec![a[1].clone().into()])(&mut c, &p)?);
    c.objects.clear();
    let t = Instant::now();
    println!("{}\n{:.1} s", plan::tissue::make(&mut c, a.get(3).and_then(|x| x.parse().ok()), &p)?, t.elapsed().as_secs_f64());
    for (r, f) in [(Role::Skin, "peau.stl"), (Role::Airway, "air.stl")] {
        let Some(o) = c.of_role(r).next() else { println!("{f}: none"); continue };
        println!("{f}: {} triangles, closed {}, pieces {}, {:.2} cm³", o.mesh.tris.len(), kernel::repair::is_closed(&o.mesh.tris), kernel::topology::components(o.mesh.verts.len(), &o.mesh.tris).1, o.mesh.volume() / 1000.0);
        std::fs::write(std::path::Path::new(&a[2]).join(f), kernel::mesh::write_stl(&o.mesh)).map_err(|e| e.to_string())?;
    }
    Ok(())
}
