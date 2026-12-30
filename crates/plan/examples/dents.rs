//! Teeth of a segmentation one by one, for a trial outside the window: `dents <file.nrrd>`. Writes nothing.
use plan::{Case, seg, teeth};
fn main() {
    let f = std::env::args().nth(1).expect("file.nrrd");
    let mut c = Case::default();
    let p = Default::default();
    seg::open(&mut c, seg::read(&std::fs::read(f).unwrap()).unwrap(), &p).unwrap();
    for k in [2, 3] {
        let id = c.seg.as_ref().unwrap().pieces[k].object;
        for level in [20.0, 30.0, 50.0, 60.0, 70.0] {
            c.seg.as_mut().unwrap().pieces[k].level = level;
            println!("  seuil {level} % : {:?}", teeth::split(&mut c, id, &p));
        }
        c.seg.as_mut().unwrap().pieces[k].level = 40.0;
        let whole = c.get(id).unwrap().mesh.clone();
        let t = std::time::Instant::now();
        let said = teeth::split(&mut c, id, &p);
        println!("{said:?} en {:.2} s", t.elapsed().as_secs_f64());
        let l: Vec<_> = teeth::of(&c, id).collect();
        println!("  {}", l.iter().map(|o| format!("{} {:.0}", o.name, o.mesh.volume())).collect::<Vec<_>>().join(", "));
        println!("  somme {:.0} mm3, arcade {:.0} mm3, toutes fermées : {}", l.iter().map(|o| o.mesh.volume()).sum::<f64>(), whole.volume(), l.iter().all(|o| kernel::repair::is_closed(&o.mesh.tris)));
        // The free surface must not move: each corner of the arch, against the nearest tooth.
        let mut d: Vec<f32> = whole.verts.iter().step_by(7).map(|v| l.iter().filter_map(|o| o.mesh.nearest_within(*v, 1.5)).map(|n| n.distance).fold(1.5, f32::min)).collect();
        d.sort_by(f32::total_cmp);
        println!("  écart de l'arcade aux dents : 50 % {:.3}, 95 % {:.3}, 99 % {:.3} mm", d[d.len() / 2], d[d.len() * 95 / 100], d[d.len() * 99 / 100]);
    }
}
