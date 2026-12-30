//! Seats two arches whose files are already in occlusion, from clicks given beforehand, and says how far the seated
//! arch ends from its true place: `assise <folder>` (haut.stl, bas.stl, scen.json, points.json). Writes the poses to assise.json.
use kernel::Progress;
use kernel::glam::{DAffine3, DMat3, DVec3};
use plan::case::{Case, Role};
use plan::json::{Data, Json};
use plan::occlusion::{self, Pair};
fn main() {
    let d = std::env::args().nth(1).unwrap();
    let stl = |n: &str| kernel::mesh::read_stl(&std::fs::read(format!("{d}/{n}.stl")).unwrap()).unwrap();
    let mut first = Case::default();
    let (u, l) = (first.add("Arcade du haut", Role::Scan, stl("haut")).id, first.add("Arcade du bas", Role::Scan, stl("bas")).id);
    (first.occlusion.upper, first.occlusion.lower) = (Some(u), Some(l));
    let o = occlusion::overlap(&first).unwrap();
    println!("surplomb d'origine {:.1?}", occlusion::rows(&first).map(|r| occlusion::incisors(&r, &first.get(u).unwrap().pose, &first.get(l).unwrap().pose)));
    println!("place d'origine : contact {:.0?} mm², chevauchement {:.2?}", o.areas, o.deepest);
    occlusion::prepare(&mut first).unwrap();
    let p = |j: &Json| DVec3::load(j).unwrap();
    // Midline of the upper incisors, then the first molars, right and left.
    let told: Vec<DVec3> = Json::parse(&std::fs::read_to_string(format!("{d}/points.json")).unwrap()).unwrap().list().iter().map(p).collect();
    let mut out = String::from("[");
    let mut sum = [0.0; 3];
    let only: Option<usize> = std::env::args().nth(2).and_then(|x| x.parse().ok());
    for (k, s) in Json::parse(&std::fs::read_to_string(format!("{d}/scen.json")).unwrap()).unwrap().list().iter().enumerate() {
        if only.is_some_and(|o| k % 3 != o) { continue; }
        let mut c = first.clone();
        c.occlusion.springs = s.get("springs").list().iter().map(|x| { let x = x.list(); Pair { key: x[0].text().unwrap().into(), upper: p(&x[1]), lower: Some(p(&x[2])) } }).collect();
        let r: Vec<DVec3> = s.get("rot").list().iter().map(p).collect();
        c.get_mut(u).unwrap().pose = DAffine3::from_mat3_translation(DMat3::from_cols(r[0], r[1], r[2]), p(s.get("shift")));
        let t = std::time::Instant::now();
        let said = occlusion::seat(&mut c, false, &mut vec![], &Progress::default());
        let t = t.elapsed();
        let pose = c.get(u).unwrap().pose;
        let off = |q: DVec3| pose.transform_point3(q) - q;
        let o = occlusion::overlap(&c).unwrap();
        let e: Vec<DVec3> = told.iter().map(|q| off(*q)).collect();
        let i = occlusion::rows(&c).map(|r| occlusion::incisors(&r, &pose, &c.get(l).unwrap().pose)).unwrap_or_default();
        println!("surplomb {:4.1} {:4.1} | {:36} incisives (g, haut, av) {:5.1} {:5.1} {:5.1} | 16 {:.1} mm, 26 {:.1} mm | contact {:3.0} {:3.0} {:3.0} | chev {:.2} {:.2} | {:.1?} {}", i[0], i[1], s.get("name").text().unwrap(), e[0].x, e[0].y, e[0].z, e[1].length(), e[2].length(), o.areas[0], o.areas[1], o.areas[2], o.deepest[0], o.deepest[1], t, said.unwrap_or_else(|e| e));
        for k in 0..3 { sum[k] += o.areas[k]; }
        out += &format!("{}{:?}", if out.len() > 1 { "," } else { "" }, pose.to_cols_array());
    }
    println!("contact total {:.0?} = {:.0}", sum, sum.iter().sum::<f64>());
    std::fs::write(format!("{d}/assise.json"), out + "]").unwrap();
}
