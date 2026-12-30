//! The same swap here and in the add-on (essais/parite_swap). `write <folder>`, then the Blender script, then
//! `compare <folder>`. Synthetic shapes only.
use kernel::glam::{DAffine3, DQuat, DVec3, Vec3};
use kernel::mesh::{read_stl, write_stl};
use kernel::solid::{Op, boolean};
use kernel::swap::{Rules, keep_side, replace, same};
use kernel::{Mesh, fit, repair, shapes};

pub const CASES: [(&str, f64, f64, f64, f64); 3] = [("simple", 1.0, 0.0, 0.1, 3.0), ("shaped", 1.0, 0.7, 0.1, 3.0), ("wide", 0.0, 0.0, 0.15, 5.0)];
pub fn plane() -> DAffine3 { DAffine3::from_rotation_translation(DQuat::from_rotation_x(0.12), DVec3::new(0.0, -5.0, 14.0)) }
/// The line on the bust, and where the part kept goes on the pillar.
pub fn keep() -> DAffine3 { DAffine3::from_translation(DVec3::new(0.0, 3.0, 8.0)) }
pub fn place() -> DAffine3 { DAffine3::from_rotation_translation(DQuat::from_rotation_z(0.4), DVec3::new(0.4, 0.3, 5.0)) }
pub fn points() -> (Vec<DVec3>, Vec<DVec3>) {
    let a = vec![DVec3::new(1.0, 2.0, 3.0), DVec3::new(-8.0, 1.0, 20.0), DVec3::new(6.0, -7.0, 12.0), DVec3::new(3.0, 9.0, 28.0)];
    let m = DAffine3::from_scale_rotation_translation(DVec3::splat(0.62), DQuat::from_rotation_x(2.2) * DQuat::from_rotation_z(1.1), DVec3::new(40.0, -12.0, 7.0));
    // Clicks are never exact.
    let b = a.iter().enumerate().map(|(i, p)| m.transform_point3(*p) + DVec3::new(0.3, -0.2, 0.1) * (i as f64 - 1.5)).collect();
    (a, b)
}
fn rows(m: &DAffine3) -> String { let c = m.matrix3; let t = m.translation; format!("[{}]", (0..3).map(|i| format!("[{},{},{},{}]", c.col(0)[i], c.col(1)[i], c.col(2)[i], t[i])).chain(["[0,0,0,1]".into()]).collect::<Vec<_>>().join(",")) }
fn list(l: &[DVec3]) -> String { format!("[{}]", l.iter().map(|p| format!("[{},{},{}]", p.x, p.y, p.z)).collect::<Vec<_>>().join(",")) }

pub fn objects() -> (Mesh, Mesh) {
    let u = |a: &Mesh, b: &Mesh| boolean(a, b, &DAffine3::IDENTITY, Op::Union).unwrap().mesh;
    let axes = [DVec3::X, DVec3::Y, DVec3::Z];
    let post = |x: f64| shapes::tube(&(0..=30).map(|i| DVec3::new(x, 0.0, -2.0 + i as f64)).collect::<Vec<_>>(), |i| 5.0 + 0.3 * (i as f64 * 0.4).sin(), 48);
    let host = u(&u(&shapes::slab(DVec3::new(15.0, 0.0, -5.0), axes, DVec3::new(50.0, 20.0, 10.0)), &post(0.0)), &post(30.0));
    let head = shapes::ball(Vec3::Z * 20.0, 60, |d| 9.0 + 0.8 * (d.x * 6.0).sin() * (d.y * 5.0).cos());
    let bust = u(&u(&head, &shapes::tube(&(0..=20).map(|i| DVec3::Z * i as f64).collect::<Vec<_>>(), |_| 6.0, 48)), &shapes::slab(DVec3::ZERO, axes, DVec3::new(30.0, 20.0, 4.0)));
    (host, bust)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = &a[2];
    let get = |n: &str| read_stl(&std::fs::read(format!("{dir}/{n}.stl")).unwrap()).unwrap();
    if a[1] == "write" {
        let (host, bust) = objects();
        for (n, m) in [("host", &host), ("bust", &bust)] { std::fs::write(format!("{dir}/{n}.stl"), write_stl(m)).unwrap(); }
        let (from, to) = points();
        let cases = CASES.map(|c| format!("{{\"name\":\"{}\",\"neck\":{},\"shape\":{},\"cell\":{},\"transition\":{}}}", c.0, c.1, c.2, c.3, c.4)).join(",");
        std::fs::write(format!("{dir}/given.json"), format!("{{\"from\":{},\"to\":{},\"keep\":{},\"place\":{},\"plane\":{},\"cases\":[{cases}]}}", list(&from), list(&to), rows(&keep().inverse()), rows(&place()), rows(&plane()))).unwrap();
        return;
    }
    let text = std::fs::read_to_string(format!("{dir}/blender.json")).unwrap();
    let number = |from: &str| -> Vec<f64> { let at = text.find(from).unwrap() + from.len(); text[at..].split(|c: char| !(c.is_ascii_digit() || ".-e+".contains(c))).filter_map(|s| s.parse().ok()).take(32).collect() };
    let (from, to) = points();
    let theirs = number("\"fit\":");
    for (k, m) in [fit::similar(&from, &to), fit::rigid(&from, &to, None)].iter().enumerate() {
        let worst = from.iter().map(|p| { let t = &theirs[16 * k..]; (0..3).map(|i| t[4 * i] * p.x + t[4 * i + 1] * p.y + t[4 * i + 2] * p.z + t[4 * i + 3] - m.transform_point3(*p)[i]).map(f64::abs).fold(0.0, f64::max) }).fold(0.0, f64::max);
        println!("alignement {} : {worst:.2e} mm", ["avec taille", "sans taille"][k]);
    }
    let (host, bust) = (get("host"), get("bust"));
    let (mine, head) = (keep_side(&bust, &keep().inverse()).unwrap(), get("b_head"));
    println!("partie gardée : volume {:.4} / {:.4}, bas {:.4} / {:.4}, fermée {} / {}", mine.volume(), head.volume(), mine.min.z, head.min.z, repair::is_closed(&mine.tris), repair::is_closed(&head.tris));
    for (name, neck, shape, cell, transition) in CASES {
        let to = plane().inverse();
        let r = replace(&host, &to, &head, &(to * place()), &Rules { transition, neck, shape, softness: 1.0, cell }, &Default::default()).unwrap();
        let b = get(&format!("b_{name}"));
        let far = |m: &Mesh, o: &Mesh| { let mut l: Vec<f32> = m.verts.iter().map(|v| o.nearest(*v).distance).collect(); l.sort_by(f32::total_cmp); (l[l.len() * 95 / 100], *l.last().unwrap()) };
        let (kept, theirs) = (r.kept, same(&b, &host).iter().filter(|s| **s).count());
        let report = &text[text.find(&format!("\"{name}\"")).unwrap()..];
        let n = |k: &str| report[report.find(k).unwrap()..].split(':').nth(1).unwrap().split(',').next().unwrap().trim().trim_end_matches('}').parse::<f64>().unwrap();
        let (x, y) = (far(&r.mesh, &b), far(&b, &r.mesh));
        println!("{name} : gardés {kept} / {theirs} ({}), remplacés {} / {}, ouverts {} / {}, volume {:.3} / {:.3}, écart 95 % {:.3} et {:.3} mm, pire {:.3} et {:.3} (finesse {cell}) ; {:?}", n("\"kept\""), r.replaced, n("\"replaced\""), r.open, n("\"open_new\""), r.mesh.volume(), b.volume(), x.0, y.0, x.1, y.1, r.notes);
    }
}
