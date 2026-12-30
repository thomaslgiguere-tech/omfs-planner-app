//! The nerve canal: read in the image, or guessed by the AI. Only shown: the canal itself never changes.
use crate::case::{Case, Id, Object, Role};
use crate::params::*;
use crate::movement;
use kernel::Mesh;
use kernel::canal::{self, Reading, Rule};
use kernel::glam::DAffine3;
use kernel::volume::Volume;
use std::sync::{Arc, Mutex, Weak};

pub fn rule() -> Rule {
    Rule { inside: CANAL_INSIDE as f32, wall: CANAL_WALL.map(|v| v as f32), share: CANAL_SHARE as f32, least: CANAL_LEAST as f32, lucky: CANAL_LUCKY as f32, over: CANAL_OVER as f32, run: CANAL_RUN as f32, gap: CANAL_GAP as f32 }
}

pub struct Canal { pub reading: Reading,
    /// Its surface where the image shows it, and where it does not.
    pub read: Arc<Mesh>, pub guessed: Arc<Mesh> }
impl Canal {
    /// Nothing in it is guessed.
    pub fn sure(&self) -> bool { self.guessed.is_empty() }
}

struct Known { mesh: u64, scan: Weak<Volume>, place: DAffine3, answer: Option<Arc<Canal>> }
/// The last canals looked at: asked for at every picture, worked out once.
static KNOWN: Mutex<Vec<Known>> = Mutex::new(vec![]);
const KEPT: usize = 8;

/// None: no image, not a canal, or the canal is not in the image.
pub fn of(case: &Case, o: &Object) -> Option<Arc<Canal>> {
    let scan = &case.scan.as_ref()?.0;
    if o.role != Role::Nerve || o.mesh.is_empty() { return None; }
    // The image shows it where it was before any movement.
    let place = movement::preop(case, o);
    let mut l = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = l.iter().find(|k| k.mesh == o.mesh.uid && k.place == place && std::ptr::eq(k.scan.as_ptr(), Arc::as_ptr(scan))) { return k.answer.clone(); }
    let moved = (place != DAffine3::IDENTITY).then(|| o.mesh.moved(&place));
    let answer = canal::read(scan, moved.as_ref().unwrap_or(&o.mesh), &rule(), CANAL_STEP as f32).map(|reading| {
        let seen = |t: u32| o.mesh.tris[t as usize].iter().filter(|v| reading.sees(**v as usize)).count() >= 2;
        let (read, guessed) = (o.mesh.part_shaded(seen), o.mesh.part_shaded(|t| !seen(t)));
        Arc::new(Canal { read: read.into(), guessed: guessed.into(), reading })
    });
    l.push(Known { mesh: o.mesh.uid, scan: Arc::downgrade(scan), place, answer: answer.clone() });
    if l.len() > KEPT { l.remove(0); }
    answer
}

/// (side, mm of canal, mm read) for each piece worth a line, the patient's right first. The side comes from the two canals
/// themselves: the origin of an image is not always in the middle of the head. Alone, a canal has none.
pub fn lengths(c: &Canal) -> Vec<(&'static str, f64, f64)> {
    let r = &c.reading;
    let mut l: Vec<_> = r.lines.iter().zip(&r.seen).map(|(l, s)| {
        let x = l.iter().map(|s| s.at.x).sum::<f32>() / l.len().max(1) as f32;
        let long = l.len().saturating_sub(1) as f64 * r.step as f64;
        (x, long, (s.iter().filter(|s| **s).count() as f64 * r.step as f64).min(long))
    }).filter(|l| l.1 >= CANAL_RUN).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (lo, hi) = (l.first().map_or(0.0, |x| x.0), l.last().map_or(0.0, |x| x.0));
    l.into_iter().map(|(x, a, b)| (if hi - lo < 20.0 { "" } else if x < (lo + hi) / 2.0 { " D" } else { " G" }, a, b)).collect()
}
pub fn said(c: &Canal) -> Vec<String> { lengths(c).iter().map(|(side, long, read)| format!("Canal{side} : visible sur {read:.0} mm, deviné sur {:.0} mm", long - read)).collect() }

pub fn report(case: &Case, id: Id) -> Result<String, String> {
    if case.scan.is_none() { return Err("Il faut le CBCT dans le cas".into()); }
    let o = case.need(Some(id), "un canal")?;
    if o.role != Role::Nerve { return Err("Cet objet n'est pas un canal".into()); }
    Ok(said(&*of(case, o).ok_or("Ce canal n'est pas dans l'image")?).join(" ; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::case::Scan;
    use kernel::glam::{DVec3, Mat3, Vec3};

    /// Marrow between two plates; the canal's wall is only drawn behind y = 24.
    pub fn case() -> (Case, Id) {
        let n = [60usize, 150, 80];
        let data = (0..n.iter().product::<usize>()).map(|c| {
            let p = Vec3::new((c % n[0]) as f32, (c / n[0] % n[1]) as f32, (c / n[0] / n[1]) as f32) * 0.4;
            let d = Vec3::new(p.x - 10.0, 0.0, p.z - 14.0).length();
            if p.x < 5.0 || p.x > 18.0 || p.z < 5.0 || p.z > 26.0 { 1600 } else if p.y > 24.0 && (1.2..2.0).contains(&d) { 600 } else { 100 }
        }).collect();
        let mut c = Case::default();
        c.scan = Some(Scan(Volume::new(data, n, Mat3::from_diagonal(Vec3::splat(0.4)), Vec3::ZERO).into()));
        let m = kernel::topology::subdivide(&kernel::shapes::tube(&(0..=50).map(|k| DVec3::new(10.0, 4.0 + k as f64, 14.0)).collect::<Vec<_>>(), |_| 1.2, 16), 0.6, |_| true);
        let id = c.add("Canal", Role::Nerve, m).id;
        (c, id)
    }

    #[test]
    fn coloured_where_it_is_read() {
        let (mut c, id) = case();
        let k = of(&c, c.get(id).unwrap()).unwrap();
        assert!((k.guessed.max.y - 24.0).abs() < 3.0 && (k.read.min.y - 24.0).abs() < 3.0, "{} {}", k.guessed.max.y, k.read.min.y);
        assert_eq!(k.read.tris.len() + k.guessed.tris.len(), c.get(id).unwrap().mesh.tris.len());
        assert!(!k.sure() && report(&c, id).unwrap().starts_with("Canal : visible sur"));
        // Asked again: the same answer, not worked out again.
        assert!(Arc::ptr_eq(&k, &of(&c, c.get(id).unwrap()).unwrap()));
        // Moved with the jaw, it is still read where it was.
        let o = c.get_mut(id).unwrap();
        o.movement = Some(crate::movement::Movement { preop: DAffine3::IDENTITY, ..Default::default() });
        o.pose = DAffine3::from_translation(DVec3::X * 30.0);
        assert_eq!(lengths(&k), lengths(&of(&c, c.get(id).unwrap()).unwrap()));
        // Its twin on the other side: the smaller x is the patient's right, wherever the origin is.
        let m = c.get(id).unwrap().mesh.clone();
        let two = Mesh::joined([&*m, &m.moved(&DAffine3::from_translation(DVec3::new(-60.0, 0.0, 0.0)))]);
        let far = c.add("Deux canaux", Role::Nerve, two).id;
        assert!(said(&of(&c, c.get(far).unwrap()).unwrap())[0].starts_with("Canal D"), "{:?}", report(&c, far));
        c.scan = None;
        assert!(of(&c, c.get(id).unwrap()).is_none() && report(&c, id).is_err());
    }
}
