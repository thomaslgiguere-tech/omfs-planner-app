//! The printed model cut here and in the mini OMFS Planner (essais/parite_segments), from the same scan and the same closed
//! model. Run the Blender script first, then this with the same folder. Synthetic shapes only.
use kernel::glam::DVec3;
use kernel::mesh::read_stl;
use kernel::{Mesh, repair, topology};
use plan::json::{Data, Json};
use plan::pieces::{Arch, Mark};

fn turned(v: DVec3) -> f64 { v.x.atan2(v.y).to_degrees() }

/// (left, anterior) of the synthetic arch at t mm from its midline: where the teeth really touch.
fn on(t: f64) -> DVec3 { let (r, half) = (22.0, 11.0 * std::f64::consts::PI); if t.abs() <= half { DVec3::new(r * (t / r).sin(), r * (t / r).cos(), 0.0) } else { DVec3::new(t.signum() * r, half - t.abs(), 0.0) } }

fn main() {
    let folder = std::env::args().nth(1).expect("folder");
    let j = Json::parse(&std::fs::read_to_string(format!("{folder}/blender.json")).unwrap()).unwrap();
    let stl = |n: &str| read_stl(&std::fs::read(format!("{folder}/{n}.stl")).unwrap()).unwrap();
    let point = |j: &Json| DVec3::load(j).unwrap();
    let gap = |a: &Mesh, b: &Mesh| { b.verts.iter().map(|v| a.nearest(*v).distance).fold(0.0, f32::max) };
    let (mut worst, mut open) = ([0.0f64; 5], 0);
    for name in ["horseshoe", "palate"] {
        let b = j.get(name);
        let up = point(b.get("up"));
        let (scan, model) = (stl(&format!("{name}_scan")), stl(&format!("{name}_model")));
        let t = std::time::Instant::now();
        let alone = Arch::read(&scan, &model, up).unwrap();
        let read = t.elapsed();
        // The rest is compared from the same direction: the other reading of it has its own error.
        let a = Arch::facing(&scan, &model, up, Some(point(b.get("anterior")))).unwrap();
        let theirs: Vec<DVec3> = b.get("contacts").list().iter().map(point).collect();
        let off = |p: DVec3, q: DVec3| { let d = p - q; (d - d.dot(up) * up).length() };
        let ours: Vec<DVec3> = alone.proposed.iter().map(|c| alone.frame.at(c.point, 0.0)).collect();
        let truth = |l: &[DVec3]| (1..12).map(|k| on((k as f64 - 6.0) * 7.6)).map(|p| l.iter().map(|q| off(p, *q)).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
        let (d, e) = (truth(&ours), truth(&theirs));
        worst[0] = worst[0].max(turned(alone.frame.anterior).abs());
        worst[1] = worst[1].max(d);
        println!("avant de l'arcade, écart avec le vrai : {:.3}° ici, {:.3}° mini planner", turned(alone.frame.anterior), turned(point(b.get("anterior"))));
        println!("{name}: {} / {} traits proposés, au pire à {d:.2} / {e:.2} mm du vrai contact ; lecture {read:?}", ours.len(), theirs.len());
        for f in b.get("free").list() {
            let c = a.cut(a.place(a.frame.flat2(point(f.get("at"))), &[]).unwrap(), true);
            worst[2] = worst[2].max(off(a.frame.at(c.point, 0.0), point(f.get("point"))));
        }
        for key in ["three", "one_side", "four", "centrals", "five"] {
            let s = b.get("sets").get(key);
            let marks: Vec<Mark> = s.get("wanted").list().iter().map(|w| on(w.num().unwrap()))
                // Through the very point of the other one, so that only the cutting is compared.
                .map(|w| *theirs.iter().min_by(|x, y| off(**x, w).total_cmp(&off(**y, w))).unwrap())
                .map(|p| Mark { s: a.place(a.frame.flat2(p), &[]).unwrap(), free: true }).collect();
            let t = std::time::Instant::now();
            let l = a.split(&model, &marks).unwrap();
            let time = t.elapsed();
            let parts = s.get("parts").list();
            assert_eq!(l.len(), parts.len());
            for (k, (m, p)) in l.iter().zip(parts).enumerate() {
                let v = p.get("volume").num().unwrap();
                worst[3] = worst[3].max((m.volume() - v).abs() / v);
                let other = stl(&format!("{name}_{key}_{}", k + 1));
                let far = |a: &Mesh, b: &Mesh| b.verts.iter().map(|v| (a.nearest(*v).distance, *v)).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap();
                if std::env::args().nth(2).is_some() { println!("   {} : {:.2} / {v:.2} mm³ ; ici {:?}, là {:?}", k + 1, m.volume(), far(&other, m), far(m, &other)); }
                worst[4] = worst[4].max(gap(&other, m).max(gap(m, &other)) as f64);
                open += (!repair::is_closed(&m.tris) || topology::components(m.verts.len(), &m.tris).1 != 1) as usize;
            }
            println!("  {key}: {} segments en {time:?}", l.len());
        }
    }
    println!("direction de l'avant, contre le vrai : {:.4}°\ntrait proposé, contre le vrai contact : {:.4} mm\ntrait libre : {:.4} mm\nvolume d'un segment : {:.5} %\npoint le plus loin d'un point de l'autre : {:.4} mm\nsegments ouverts ou en morceaux : {open}", worst[0], worst[1], worst[2], worst[3] * 100.0, worst[4]);
}
