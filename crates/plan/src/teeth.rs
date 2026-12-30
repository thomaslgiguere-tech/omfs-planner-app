//! An arch of the segmentation shared tooth by tooth, while its voxels are in memory. The arch itself does not change: it
//! is hidden, and still serves everything else (registration, cuts, margins).
use crate::case::{Case, Id, Role};
use crate::params::*;
use crate::seg::{Piece, Seg, UPPER_TEETH};
use kernel::{Progress, basins};
use kernel::glam::DVec3;
use rayon::prelude::*;

fn maker(arch: Id) -> String { format!("Une dent à la fois : {arch}") }
/// The teeth made from an arch.
pub fn of(case: &Case, arch: Id) -> impl Iterator<Item = &crate::case::Object> { let by = maker(arch); case.objects.iter().filter(move |o| o.made_by == by) }
/// An arch is seen when it, or one of its teeth, is.
pub fn seen(case: &Case, arch: Id) -> bool { case.get(arch).is_some_and(|o| o.visible) || of(case, arch).any(|o| o.visible) }
/// Show or hide an arch, or its teeth when it is shared.
pub fn show(case: &mut Case, arch: Id, on: bool) {
    let by = maker(arch);
    let shared = of(case, arch).next().is_some();
    for o in &mut case.objects { if o.id == arch { o.visible = on && !shared; } else if o.made_by == by { o.visible = on; } }
}
/// The arch a tooth was made from, else the object itself.
pub fn arch(case: &Case, tooth: Id) -> Id { case.get(tooth).filter(|o| o.of.is_some_and(|a| o.made_by == maker(a))).and_then(|o| o.of).unwrap_or(tooth) }

/// From the patient's right to the left: order of points around the inside of the arch.
fn along(at: &[DVec3]) -> Vec<usize> {
    let (low, high) = at.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let angle = |p: &DVec3| (p.x - (low.x + high.x) / 2.0).atan2(high.y + 1.0 - p.y);
    let mut order: Vec<usize> = (0..at.len()).collect();
    order.sort_by(|a, b| angle(&at[*a]).total_cmp(&angle(&at[*b])));
    order
}

/// FDI numbers, right to left, when they are not in doubt: from one first molar to the other there must be ten teeth
/// between, without a gap. `volumes` and `gaps` (mm, from each tooth to the next) in the same order.
fn numbers(volumes: &[f64], gaps: &[f64], upper: bool) -> Option<Vec<usize>> {
    let mut sorted = volumes.to_vec();
    sorted.sort_by(f64::total_cmp);
    let big = sorted.get(sorted.len() / 2)? * TOOTH_MOLAR;
    let middle = volumes.len() as f64 / 2.0;
    let right = (0..volumes.len()).rfind(|k| (*k as f64) < middle && volumes[*k] > big)?;
    let left = (0..volumes.len()).find(|k| (*k as f64) >= middle && volumes[*k] > big)?;
    if left - right != 11 || right > 2 || volumes.len() - left > 3 || gaps.iter().any(|g| *g > TOOTH_GAP) { return None; }
    let first = right + 6; // the left central incisor
    Some((0..volumes.len()).map(|k| match (k < first, upper) {
        (true, true) => 10 + first - k, (false, true) => 21 + k - first, (true, false) => 40 + first - k, (false, false) => 31 + k - first,
    }).collect())
}

/// Each tooth of an arch becomes an object. Made again when the arch's settings change.
pub fn split(case: &mut Case, arch: Id, p: &Progress) -> Result<String, String> {
    p.say("Une dent à la fois");
    let seg = case.seg.take().ok_or("Ouvrez d'abord une segmentation")?;
    let done = split_in(case, &seg, arch, p);
    case.seg = Some(seg);
    done
}
pub(crate) fn split_in(case: &mut Case, seg: &Seg, arch: Id, p: &Progress) -> Result<String, String> {
    let k = seg.index(arch).filter(|k| crate::seg::STRUCTURES[*k].1 == Role::Teeth && !seg.gray()).ok_or("Choisissez les dents du haut ou du bas")?;
    let (map, _, dirs, origin) = seg.map(k).ok_or("Ouvrez d'abord une segmentation")?;
    let s: Piece = seg.pieces[k].clone();
    let step = DVec3::new(dirs.x_axis.length(), dirs.y_axis.length(), dirs.z_axis.length());
    let maps = basins::split(map, (s.level * 2.55) as f32, step, TOOTH_RISE as f32, TOOTH_BLUR, TOOTH_LEAST);
    p.check()?;
    let l: Vec<(kernel::Mesh, f64)> = maps.par_iter().map(|m| { let (m, v) = Seg::skin(m, dirs, origin, &s); (m, v.iter().sum()) }).filter(|x: &(kernel::Mesh, f64)| !x.0.is_empty()).collect();
    p.check()?;
    if l.len() < 2 { return Err(format!("« {} » : une seule dent trouvée, rien à séparer", seg.name(k))); }
    let centers: Vec<DVec3> = l.iter().map(|m| m.0.center().as_dvec3()).collect();
    let order = along(&centers);
    let gaps: Vec<f64> = order.par_windows(2).map(|w| {
        let (a, b) = (&l[w[0]].0, &l[w[1]].0);
        a.verts.iter().step_by(3).map(|v| b.nearest_within(*v, 2.0 * TOOTH_GAP as f32).map_or(f64::MAX, |n| n.distance as f64)).fold(f64::MAX, f64::min)
    }).collect();
    let upper = k == UPPER_TEETH;
    let given = numbers(&order.iter().map(|i| l[*i].1).collect::<Vec<_>>(), &gaps, upper);
    clear(case, arch);
    let (n, by) = (l.len(), maker(arch));
    let mut l: Vec<Option<kernel::Mesh>> = l.into_iter().map(|x| Some(x.0)).collect();
    for (q, i) in order.into_iter().enumerate() {
        let name = match &given { Some(g) => format!("Dent {}", g[q]), None => format!("Dent du {} · {}", if upper { "haut" } else { "bas" }, q + 1) };
        // « Autre » on purpose: the arch keeps the role of the teeth, alone.
        let o = case.add(&name, Role::Other, l[i].take().unwrap());
        (o.made_by, o.of, o.color, o.locked) = (by.clone(), Some(arch), SPLIT_COLORS[q % SPLIT_COLORS.len()], true);
    }
    if let Some(o) = case.get_mut(arch) { o.visible = false; }
    Ok(match given {
        Some(g) => format!("{n} dents, de {} à {} : numéros proposés, à vérifier", g[0], g[n - 1]),
        None => format!("{n} dents, comptées de la droite vers la gauche du patient. Pas de numéro proposé : il manque une dent, ou un espace est fermé"),
    })
}

pub(crate) fn clear(case: &mut Case, arch: Id) { case.remove_made(&maker(arch)); }
/// Back to the arch in one piece.
pub fn join(case: &mut Case, arch: Id) -> Result<String, String> {
    clear(case, arch);
    case.get_mut(arch).ok_or("Objet introuvable")?.visible = true;
    Ok("Arcade en une pièce".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::glam::DMat3;
    use kernel::iso::Map;

    /// Teeth touching each other along an arch; `out`: left out, its place closed or not.
    fn arch_of(sizes: &[f64], gap_after: Option<usize>) -> Seg {
        let (n, step) = ([150usize, 120, 60], 0.5);
        // Along a half ellipse, each next to the last.
        let place = |t: f64| DVec3::new(37.0 - 26.0 * t.cos(), 52.0 - 38.0 * t.sin(), 15.0);
        let total: f64 = sizes.iter().map(|r| 1.9 * r).sum::<f64>() + if gap_after.is_some() { 7.0 } else { 0.0 };
        let path: Vec<DVec3> = (0..=2000).map(|i| place(std::f64::consts::PI * i as f64 / 2000.0)).collect();
        let length: f64 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
        assert!(total < length, "{total} {length}");
        let at = |want: f64| { let mut s = 0.0; for w in path.windows(2) { s += w[0].distance(w[1]); if s >= want { return w[1]; } } path[2000] };
        let mut s = (length - total) / 2.0;
        let balls: Vec<(DVec3, f64)> = sizes.iter().enumerate().map(|(i, r)| { let c = at(s + 0.95 * r); s += 1.9 * r + if gap_after == Some(i) { 7.0 } else { 0.0 }; (c, *r) }).collect();
        let m = Map::of(n, |c| {
            let p = DVec3::new((c % n[0]) as f64, (c / n[0] % n[1]) as f64, (c / n[0] / n[1]) as f64) * step;
            // Twice as high as wide.
            balls.iter().map(|(b, r)| { let d = p - *b; ((r - DVec3::new(d.x, d.y, d.z / 2.0).length()) * 150.0 + 127.5).clamp(0.0, 255.0) as u8 }).max().unwrap()
        });
        let e = Map::empty;
        let mut s = Seg::of_maps(vec![e(), e(), m.clone(), m, e()], n, DMat3::from_diagonal(DVec3::splat(step)), DVec3::new(-37.0, -50.0, 0.0));
        s.pieces = (0..5).map(|_| Piece { level: 50.0, ..Default::default() }).collect();
        s
    }
    const HALF: [f64; 7] = [4.6, 4.7, 3.2, 3.2, 3.3, 2.7, 3.0];
    fn whole() -> Vec<f64> { HALF.iter().chain(HALF.iter().rev()).copied().collect() }

    #[test]
    fn each_tooth_is_an_object_with_its_number() {
        let mut c = Case::default();
        crate::seg::open(&mut c, arch_of(&whole(), None), &Progress::default()).unwrap();
        let ids: Vec<Id> = c.seg.as_ref().unwrap().pieces.iter().map(|p| p.object).collect();
        let p = Progress::default();
        assert!(split(&mut c, ids[0], &p).is_err() && c.seg.is_some());
        let said = split(&mut c, ids[2], &p).unwrap();
        assert!(said.starts_with("14 dents, de 17 à 27"), "{said}");
        let names: Vec<String> = of(&c, ids[2]).map(|o| o.name.clone()).collect();
        assert_eq!((names[0].as_str(), names[6].as_str(), names[7].as_str(), names[13].as_str()), ("Dent 17", "Dent 11", "Dent 21", "Dent 27"));
        // The patient's right is on the -X side.
        assert!(c.named("Dent 16").unwrap().center().x < -10.0 && c.named("Dent 26").unwrap().center().x > 10.0);
        assert!(split(&mut c, ids[3], &p).unwrap().contains("de 47 à 37"));
        // Shared, not cut away: together they have the arch's volume; each is closed.
        let sum: f64 = of(&c, ids[2]).map(|o| o.mesh.volume()).sum();
        assert!((sum / c.get(ids[2]).unwrap().mesh.volume() - 1.0).abs() < 0.01, "{sum}");
        assert!(of(&c, ids[2]).all(|o| kernel::repair::is_closed(&o.mesh.tris)));
        assert!(!c.get(ids[2]).unwrap().visible && arch(&c, c.named("Dent 16").unwrap().id) == ids[2] && arch(&c, ids[0]) == ids[0]);

        // Another threshold: made again, not twice.
        c.seg.as_mut().unwrap().pieces[2].level = 30.0;
        crate::seg::rebuild(&mut c, &[2]).unwrap();
        assert!(of(&c, ids[2]).count() == 14 && of(&c, ids[2]).map(|o| o.mesh.volume()).sum::<f64>() > sum * 1.01);
        // Back in one piece, and back again; then checked: the hidden arch stays.
        join(&mut c, ids[3]).unwrap();
        assert!(of(&c, ids[3]).count() == 0 && c.get(ids[3]).unwrap().visible);
        split(&mut c, ids[3], &p).unwrap();
        show(&mut c, ids[3], false);
        assert!(!seen(&c, ids[3]) && seen(&c, ids[2]));
        crate::seg::finish(&mut c).unwrap();
        // Hidden while checking: not kept, nor its teeth.
        assert!(c.get(ids[3]).is_none() && c.named("Dent 36").is_none());
        assert!(c.get(ids[2]).is_some_and(|o| !o.visible && o.role == Role::Teeth) && of(&c, ids[2]).count() == 14);
    }

    #[test]
    fn a_doubtful_number_is_not_given() {
        let p = Progress::default();
        let said = |sizes: Vec<f64>, gap| { let mut c = Case::default(); crate::seg::open(&mut c, arch_of(&sizes, gap), &p).unwrap(); let id = c.seg.as_ref().unwrap().pieces[2].object; split(&mut c, id, &p).unwrap() };
        // A premolar taken out and its space closed; an incisor missing, its space open.
        let mut l = whole(); l.remove(3);
        assert!(said(l, None).starts_with("13 dents, comptées"));
        assert!(said(whole(), Some(5)).starts_with("14 dents, comptées"));
    }
}
