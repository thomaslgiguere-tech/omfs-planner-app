//! The guide workshop against the add-on's own code (essais/parite_guide):
//!   parite_guide os <folder> [case.omfs]   the bone, the frame, the cut and the painted zone
//!   parite_guide clics <folder>            the clicks, placed on the shell made by Blender
//!   parite_guide coque|compare <folder>    the same shell, the same parts made here, and the differences
//!   parite_guide chiffres <folder>         Blender's figures, for the test of the same name
use kernel::glam::{DAffine3, DVec3, Vec3};
use kernel::{Mesh, Progress, repair, shapes, topology};
use plan::case::{Case, Id, Role, Zones};
use plan::json::{Data, Json};
use plan::{frame, genio, guide, landmarks, pins};
use rayon::prelude::*;
use std::sync::Arc;

fn put(path: String, m: &Mesh) {
    std::fs::write(format!("{path}.v"), m.verts.iter().flat_map(|v| v.to_array()).flat_map(f32::to_le_bytes).collect::<Vec<u8>>()).unwrap();
    std::fs::write(format!("{path}.t"), m.tris.iter().flatten().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
}
fn get(path: String) -> Mesh {
    let read = |e: &str| std::fs::read(format!("{path}.{e}")).unwrap_or_else(|_| panic!("{path}.{e}")).chunks(4).map(|b| <[u8; 4]>::try_from(b).unwrap()).collect::<Vec<_>>();
    Mesh::new(read("v").chunks(3).map(|c| Vec3::new(f32::from_le_bytes(c[0]), f32::from_le_bytes(c[1]), f32::from_le_bytes(c[2]))).collect(), read("t").chunks(3).map(|c| [0, 1, 2].map(|k| u32::from_le_bytes(c[k]))).collect())
}
pub fn json(path: String) -> Json { Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap() }

/// (mean, 95 %, worst) distance from the vertices, edges and faces of `a` to `b`, where `keep` says so.
fn off(a: &Mesh, b: &Mesh, keep: impl Fn(Vec3) -> bool + Sync) -> (f64, f64, f64) {
    b.bvh();
    let mut d: Vec<f64> = a.tris.par_iter().flat_map_iter(|t| { let [p, q, r] = t.map(|i| a.verts[i as usize]); [p, q, r, (p + q) / 2.0, (q + r) / 2.0, (r + p) / 2.0, (p + q + r) / 3.0] }).filter(|p| keep(*p)).map(|p| b.nearest(p).distance as f64).collect();
    if d.is_empty() { return (f64::NAN, f64::NAN, f64::NAN); }
    d.sort_by(f64::total_cmp);
    (d.iter().sum::<f64>() / d.len() as f64, d[d.len() * 95 / 100], d[d.len() - 1])
}
/// The same bone and cut on this side.
pub fn case(dir: &str) -> (Case, Id) {
    let j = json(format!("{dir}/os.json"));
    let mut c = Case::default();
    for k in ["MF_R", "MF_L"] { landmarks::place(&mut c, k, DVec3::load(j.get(k)).unwrap(), None).unwrap(); }
    c.frame = Some(DAffine3::load(j.get("frame")).unwrap());
    let bone = c.add("Mandibule", Role::Bone, if std::path::Path::new(&format!("{dir}/os.v")).exists() { get(format!("{dir}/os")) } else { chin() }).id;
    (c.genio.source, c.genio.planned) = (Some(bone), true);
    let n = |k: &str| j.get(k).num().unwrap();
    (c.genio.below, c.genio.profile, c.genio.frontal) = (n("below"), n("profile"), n("frontal"));
    (c, bone)
}

/// A synthetic chin.
fn chin() -> Mesh { shapes::ball(Vec3::new(0.0, 20.0, -80.0), 70, |d| 28.0 + 0.8 * (d.x * 7.0).sin() * (d.y * 5.0).cos() + 0.6 * (d.z * 9.0 + d.x * 4.0).sin()) }

pub fn bone(dir: &str, from: Option<&String>) {
    let (c, bone, side) = match from {
        Some(p) => { let c = plan::file::open(p.as_ref()).unwrap(); let b = c.at(c.genio.source).map(|o| o.id).or_else(|| c.landmarks["POG"].on).unwrap(); (c, b, 11.0) }
        None => {
            let mut c = Case::default();
            for (k, p) in [("PO_R", [-60.0, 100.0, 0.0]), ("PO_L", [60.0, 100.0, 1.0]), ("OR_R", [-30.0, 0.0, -2.0]), ("OR_L", [30.0, 0.0, 0.0]), ("N", [0.0, 0.0, 30.0]), ("BA", [0.0, 100.0, -5.0]), ("MF_R", [-20.0, 10.0, -80.0]), ("MF_L", [20.0, 10.0, -79.0])] { landmarks::place(&mut c, k, p.into(), None).unwrap(); }
            frame::build(&mut c).unwrap();
            let b = c.add("Mandibule", Role::Bone, chin()).id;
            (c.genio.below, c.genio.profile, c.genio.frontal) = (5.0, 8.0, 2.0);
            (c, b, 13.0)
        }
    };
    let o = c.get(bone).unwrap();
    let m = o.mesh.moved(&o.pose);
    // Painted on the front of the chin, about the cut.
    let at = genio::anchor(&c).unwrap();
    let to = at.inverse();
    let n = genio::normal(&c.genio);
    let front = -at.matrix3.y_axis;
    m.bvh();
    // As a brush does: only what is seen from the front, not the inside of the bone.
    let seen = |p: Vec3| m.hit((p.as_dvec3() + front * 80.0).as_vec3(), -front.as_vec3()).is_some_and(|h| h.0 > 79.95);
    let z: Vec<bool> = m.verts.par_iter().zip(m.normals()).map(|(p, u)| { let q = to.transform_point3(p.as_dvec3()); let h = (q + DVec3::Z * c.genio.below).dot(n); q.y < 8.0 && u.as_dvec3().dot(at.matrix3.y_axis) < -0.35 && (q.x / side).powi(4) + (h / 9.0).powi(4) < 1.0 && seen(*p) }).collect();
    println!("bone {} triangles, zone {} vertices", m.tris.len(), z.iter().filter(|z| **z).count());
    put(format!("{dir}/os"), &m);
    std::fs::write(format!("{dir}/zone"), z.iter().map(|z| *z as u8).collect::<Vec<_>>()).unwrap();
    std::fs::write(format!("{dir}/os.json"), Json::obj([("frame", c.frame.unwrap().save()), ("MF_R", c.mark("MF_R").unwrap().save()), ("MF_L", c.mark("MF_L").unwrap().save()), ("below", Json::Num(c.genio.below)), ("profile", Json::Num(c.genio.profile)), ("frontal", Json::Num(c.genio.frontal))]).pretty()).unwrap();
}

/// Points and normals on the shell, all given to both sides: only what is made from them is compared.
fn clicks(dir: &str) {
    let (c, bone) = case(dir);
    let shell = get(format!("{dir}/coque"));
    let at = genio::anchor(&c).unwrap();
    let (plane, up) = pins::plane(&c).unwrap();
    let (x, back) = (at.matrix3.x_axis, up.cross(at.matrix3.x_axis).normalize());
    let back = if back.dot(at.matrix3.y_axis) < 0.0 { -back } else { back };
    let mid = shell.center().as_dvec3();
    let mid = mid - up * (mid - plane).dot(up);
    // Seen from the front, `a` mm to the left and `h` mm above the cut.
    let on = |m: &Mesh, a: f64, h: f64| { let o = mid - back * 60.0 + x * a + up * h; m.hit(o.as_vec3(), back.as_vec3()).map(|(t, f)| (o + back * t as f64, m.face_normal(f).as_dvec3())).unwrap_or_else(|| panic!("nothing at {a} {h}")) };
    let click = |(p, n): (DVec3, DVec3)| Json::obj([("at", p.save()), ("n", n.save())]);
    let os = &c.get(bone).unwrap().mesh;
    let screws = [(-7.0, 4.5), (6.5, 5.0)].map(|(a, h)| { let p = on(os, a, h).0; Json::obj([("a", p.save()), ("b", (p + (back + x * 0.1 - up * 0.15).normalize() * 12.0).save()), ("t", Json::Num(-3.0 + a * 0.05))]) });
    let (i, j) = (on(&shell, 1.0, 3.0).0, on(os, 3.0, 5.5).0);
    let rest = [(-9.0, 5.5), (0.5, 5.0), (9.0, 5.5)].map(|(a, h)| on(os, a, h).0.save());
    let cap = shapes::slab(mid + back * 4.0 + up * 30.0, [x, back, up], DVec3::new(46.0, 14.0, 8.0));
    let cap = topology::subdivide(&cap, 3.0, |_| true);
    let arms = [-13.0, 1.0, 13.0].map(|a| click(on(&cap, a, 29.0)));
    put(format!("{dir}/chape"), &cap);
    let j = Json::obj([
        ("screws", Json::Arr(screws.into())),
        ("holes", Json::Arr([(-2.0, 6.0), (8.0, -5.0)].map(|(a, h)| click(on(&shell, a, h))).into())),
        ("water", Json::Arr(vec![i.save(), j.save()])),
        ("trim", Json::obj([("a", (mid + x * 7.0 - up * 20.0).save()), ("b", (mid + x * 9.0 + up * 20.0).save()), ("view", back.save())])),
        ("bar", Json::Arr([(-5.5, 0.5), (5.5, -0.5)].map(|(a, h)| click(on(&shell, a, h))).into())),
        // The second one slid away from the guide: a bridge.
        ("pins", Json::Arr([(-7.0, DVec3::ZERO), (0.0, -back * 5.0 + x), (7.0, DVec3::ZERO)].map(|(a, d)| { let (p, n) = on(&shell, a, -4.0); Json::obj([("at", p.save()), ("n", n.save()), ("slid", d.save())]) }).into())),
        ("arms", Json::Arr(arms.into())),
        ("rests", Json::Arr(rest.into())),
    ]);
    std::fs::write(format!("{dir}/clics.json"), j.pretty()).unwrap();
}

pub fn paint(dir: &str, c: &mut Case, bone: Id) { guide::set_zone(c, bone, Zones(Arc::new(std::fs::read(format!("{dir}/zone")).unwrap().into_iter().map(|z| z as f32).collect()))); }

fn shell(dir: &str) {
    println!("A. Coque");
    let (mut c, bone) = case(dir);
    paint(dir, &mut c, bone);
    let painted = |all: bool| -> f64 { let (m, z) = (&c.get(bone).unwrap().mesh, &guide::zone(&c, bone).0); (0..m.tris.len() as u32).filter(|t| { let n = m.tris[*t as usize].iter().filter(|i| z[**i as usize] > 0.5).count(); n == 3 || !all && n > 0 }).map(|t| m.cross(t).length() as f64 / 2.0).sum() };
    println!("  zone peinte : {:.2} mm² de triangles peints en entier, {:.2} avec ceux du bord", painted(true), painted(false));
    println!("  {}", guide::extract(&mut c, &Progress::default()).unwrap());
    let id = guide::target(&c, None).unwrap();
    let os = c.get(bone).unwrap().mesh.clone();
    let sheet = guide::shell(&c, id).unwrap().sheet.clone();
    let theirs = get(format!("{dir}/empreinte"));
    // The rims of the two sheets, as points.
    let rim = |m: &Mesh| -> Vec<Vec3> { repair::open_edges(&m.tris).into_iter().flat_map(|(a, b)| { let (p, q) = (m.verts[a as usize], m.verts[b as usize]); (0..8).map(move |k| p.lerp(q, k as f32 / 8.0)) }).collect() };
    let (ra, rb) = (rim(&sheet), rim(&theirs));
    let far = |l: &[Vec3], p: Vec3| l.par_iter().map(|q| q.distance_squared(p)).reduce(|| f32::MAX, f32::min).sqrt();
    let mut d: Vec<f32> = ra.iter().map(|p| far(&rb, *p)).chain(rb.iter().map(|p| far(&ra, *p))).collect();
    d.sort_by(f32::total_cmp);
    let edge = { let l: Vec<f32> = theirs.tris.iter().map(|t| theirs.verts[t[0] as usize].distance(theirs.verts[t[1] as usize])).collect(); l.iter().sum::<f32>() / l.len() as f32 };
    println!("  bord : {:.3} mm (95 %), {:.3} au pire ; arête moyenne {edge:.3} ; aire {:.2} contre {:.2} mm²", d[d.len() * 95 / 100], d[d.len() - 1], sheet.area(), theirs.area());
    let inner = |p: Vec3| far(&ra, os.nearest(p).point).min(far(&rb, os.nearest(p).point)) > 2.0;
    for (name, smooth) in [("coque_brute", 0), ("coque", plan::params::GUIDE_SMOOTH)] {
        guide::reshape(&mut c, id, |s| s.smooth = smooth).unwrap();
        let (mine, other) = (c.get(id).unwrap().mesh.clone(), get(format!("{dir}/{name}")));
        println!("  {name} (lissage {smooth}) : volume {:.2} contre {:.2} mm³, {} contre {} arêtes ouvertes, {} contre {} triangles qui se croisent", mine.volume(), other.volume(), repair::open_edges(&mine.tris).len(), repair::open_edges(&other.tris).len(), kernel::crossing::count(&mine), kernel::crossing::count(&other));
        // Gap and thickness read along the bone's normals, the same places on both.
        let read = |m: &Mesh| -> (Vec<f64>, Vec<f64>) { let l: Vec<Option<(f64, f64)>> = theirs.verts.par_iter().map(|p| { if !inner(*p) { return None; } let n = os.outward(&os.nearest(*p)).normalize(); let h = m.crossings(*p - n * 0.5, n); (h.len() >= 2).then(|| (h[0].0 as f64 - 0.5, (h[1].0 - h[0].0) as f64)) }).collect(); let mut l: (Vec<f64>, Vec<f64>) = l.into_iter().flatten().unzip(); l.0.sort_by(f64::total_cmp); l.1.sort_by(f64::total_cmp); l };
        let (a, b) = (read(&mine), read(&other));
        let q = |l: &[f64], f: f64| l[((l.len() - 1) as f64 * f) as usize];
        for (what, a, b) in [("jeu", &a.0, &b.0), ("épaisseur", &a.1, &b.1)] { println!("    {what} : médiane {:.4} contre {:.4}, 5 % {:.4} contre {:.4}, 95 % {:.4} contre {:.4}", q(a, 0.5), q(b, 0.5), q(a, 0.05), q(b, 0.05), q(a, 0.95), q(b, 0.95)); }
        let (x, y) = (off(&mine, &other, inner), off(&other, &mine, inner));
        println!("    à plus de 2 mm du bord : {:.4} mm (95 %), {:.4} au pire", x.1.max(y.1), x.2.max(y.2));
        put(format!("{dir}/{name}_app"), &mine);
    }
}

/// What is made in turn, each from the same shell.
pub const NAMES: [&str; 8] = ["trait_dessus", "trait_dessous", "manchons", "trous", "coupe", "renfort", "pins", "complet"];

/// The parts of one of them made here (name, mesh), and what the workshop said.
pub fn parts(dir: &str, name: &str) -> (Vec<(String, Mesh)>, String) {
    let j = json(format!("{dir}/clics.json"));
    let v = |j: &Json| DVec3::load(j).unwrap();
    let (mut c, bone) = case(dir);
    let g = c.add("Guide", Role::Guide, get(format!("{dir}/coque"))).id;
    let cap = c.add("Chape", Role::Splint, get(format!("{dir}/chape"))).id;
    let all = name == "complet";
    if name == "manchons" || all { for s in j.get("screws").list() {
        guide::add_screw(&mut c, v(s.get("a")), v(s.get("b"))).unwrap();
        let k = c.guide.screws.last().unwrap().object;
        guide::add_sleeve(&mut c, g, k, s.get("t").num().unwrap()).unwrap();
    } }
    if name == "trous" || all {
        for h in j.get("holes").list() { guide::add_fixation(&mut c, g, v(h.get("at")), v(h.get("n"))).unwrap(); }
        let w = j.get("water").list();
        guide::add_irrigation(&mut c, g, v(&w[0]), v(&w[1])).unwrap();
    }
    if name == "coupe" { let t = j.get("trim"); guide::add_trim(&mut c, g, v(t.get("a")), v(t.get("b")), v(t.get("view"))).unwrap(); }
    if name == "renfort" { c.guide.bar = 5.0; let b = j.get("bar").list(); guide::add_bar(&mut c, g, (v(b[0].get("at")), v(b[0].get("n"))), (v(b[1].get("at")), v(b[1].get("n")))).unwrap(); }
    if name.starts_with("trait") { guide::set_edge(&mut c, g, Some(name == "trait_dessus")).unwrap(); }
    if name == "pins" || all {
        guide::set_edge(&mut c, g, Some(false)).unwrap();
        for p in j.get("pins").list() { let f = pins::foot_at(&c, g, v(p.get("at")), v(p.get("n"))).unwrap() + v(p.get("slid")); let s = pins::draft(&c, g, f).unwrap(); pins::add(&mut c, s).unwrap(); }
    }
    if all {
        for (k, a) in j.get("arms").list().iter().enumerate() { pins::set_arm(&mut c, k as u32 + 1, false, cap, v(a.get("at")), v(a.get("n"))).unwrap(); }
        for r in j.get("rests").list() { pins::set_rest(&mut c, bone, v(r)).unwrap(); }
        c.guide.pins.braces = true;
        guide::sync(&mut c);
    }
    let mesh = |id: Id| Mesh::joined([&*c.get(id).unwrap().mesh]);
    let mut l = vec![(name.to_string(), mesh(g))];
    if all { l.push(("complet_chape".into(), mesh(cap))); }
    (l, c.guide.problem.clone())
}

/// Volume, area and box: what the test keeps of Blender's parts.
pub fn figures(m: &Mesh) -> Vec<f64> { [m.volume(), m.area()].into_iter().chain(m.min.to_array().into_iter().chain(m.max.to_array()).map(f64::from)).collect() }

/// Blender's part without its loose slivers, and how many there were.
fn theirs(dir: &str, name: &str) -> (Mesh, usize) {
    let l = topology::pieces(&get(format!("{dir}/{name}")));
    let real: Vec<&Mesh> = l.iter().filter(|p| p.volume().abs() > plan::params::PART_DUST_VOLUME).collect();
    (Mesh::joined(real.iter().copied()), l.len() - real.len())
}

fn compare(dir: &str) {
    let l: Vec<String> = NAMES.par_iter().map(|name| {
        let mut out = String::new();
        let (parts, said) = parts(dir, name);
        if !said.is_empty() { out += &format!("  dit : {}\n", said.replace('\n', " ; ")); }
        for (file, mine) in parts {
            put(format!("{dir}/{file}_app"), &mine);
            // Blender's own loose slivers without volume are counted, then left out.
            let (other, dust) = theirs(dir, &file);
            let (x, y) = (off(&mine, &other, |_| true), off(&other, &mine, |_| true));
            let corners = |a: &Mesh, b: &Mesh| { let l: Vec<f32> = a.verts.par_iter().map(|p| b.nearest(*p).distance).collect(); (l.iter().filter(|d| **d > 1e-3).count(), l.iter().fold(0.0f32, |a, b| a.max(*b))) };
            let (p, q) = (corners(&mine, &other), corners(&other, &mine));
            let (va, vb) = (mine.volume(), other.volume());
            let n = |m: &Mesh| (repair::open_edges(&m.tris).len(), topology::components(m.verts.len(), &m.tris).1);
            let ok = x.2.max(y.2) <= 1e-3 && (va / vb - 1.0).abs() < 1e-4 && n(&mine) == n(&other);
            let folds = (kernel::crossing::count(&mine), kernel::crossing::count(&other));
            out += &format!("  {} {file:<14} volume {va:.3} / {vb:.3} mm³ ({:+.5} %) ; surface {:.5} (95 %), {:.4} au pire ; sommets à plus de 0,001 mm : {} sur {}, {:.4} au pire ; ouvertes, morceaux {:?} / {:?}, miettes de Blender {dust}, triangles qui se croisent {folds:?}\n", if ok { "OK " } else { "voir" }, (va / vb - 1.0) * 100.0, x.1.max(y.1), x.2.max(y.2), p.0 + q.0, mine.verts.len() + other.verts.len(), p.1.max(q.1), n(&mine), n(&other));
        }
        out
    }).collect();
    println!("B. À partir de la même coque (ici / Blender)\n{}", l.concat());
}

/// The figures of Blender's parts, kept for the test.
fn keep(dir: &str) {
    let l = NAMES.iter().copied().chain(["complet_chape"]).map(|n| (n.to_string(), Json::Arr(figures(&theirs(dir, n).0).into_iter().map(Json::Num).collect()))).collect();
    std::fs::write(format!("{dir}/blender.json"), Json::Obj(l).pretty()).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() { "os" => bone(&a[1], a.get(2)), "clics" => clicks(&a[1]), "coque" => shell(&a[1]), "chiffres" => keep(&a[1]), _ => compare(&a[1]) }
}
