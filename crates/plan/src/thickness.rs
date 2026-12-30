//! Will it break, and where? The piece in colours, by how thick it will print. Only shown: nothing here changes the case.
use crate::case::{Case, Id};
use crate::params::*;
use kernel::glam::Vec3;
use kernel::thickness::{self, Map, Zone};
use kernel::{Mesh, Progress};

/// What the surgeon asks: mm once printed, and the size it is printed at (1 = as it is).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule { pub min: f64, pub scale: f64 }
impl Default for Rule { fn default() -> Self { Self { min: THICK_MIN, scale: 1.0 } } }
impl Rule {
    /// mm on the piece as it is.
    fn here(&self) -> f32 { (self.min / self.scale) as f32 }
    pub fn printed(&self, through: f32) -> f64 { through as f64 * self.scale }
}

pub fn measure(m: &Mesh, p: &Progress) -> Result<Map, String> { thickness::map(m, THICK_STEP as f32, THICK_MOST as f32, p) }

/// Red, then fading over this many shades up to twice the least thickness.
const SHADES: usize = 6;
/// Colour of a place, from 0 (just thick enough) to 1 (twice that).
fn shade(k: f32, plain: [f32; 4]) -> [f32; 4] {
    let (from, mid) = ([0.98, 0.50, 0.10], [0.95, 0.85, 0.25]);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let c = if k < 0.5 { mix(from, mid, k * 2.0) } else { mix(mid, [plain[0], plain[1], plain[2]], k * 2.0 - 1.0) };
    [c[0], c[1], c[2], plain[3]]
}

pub struct Painted {
    /// The whole surface, by colour.
    pub parts: Vec<(Mesh, [f32; 4])>,
    /// Thinnest first, mm of the piece as it is.
    pub zones: Vec<Zone>,
    pub said: String,
}

pub fn paint(map: &Map, r: Rule, plain: [f32; 4]) -> Painted {
    let red = r.here();
    let band = |w: f32| if w < red { 0 } else { (((w / red - 1.0) * SHADES as f32) as usize).min(SHADES) + 1 };
    let color = |b: usize| match b { 0 => THICK_RED, b if b > SHADES => plain, b => shade((b as f32 - 0.5) / SHADES as f32, plain) };
    // Seen as before: the shading does not change where a colour ends.
    let look = map.mesh.shaded(30.0);
    let parts = (0..SHADES + 2).map(|b| (look.part_shaded(|t| band(map.through[t as usize]) == b), color(b))).filter(|p| !p.0.is_empty()).collect();
    let (zones, crumbs) = map.zones(red);
    Painted { parts, said: say(map, &zones, crumbs, r), zones }
}

fn fr(v: f64) -> String { format!("{v:.1}").replace('.', ",") }
fn say(map: &Map, z: &[Zone], crumbs: usize, r: Rule) -> String {
    let mut s = match z {
        [] => format!("Aucun endroit sous {} mm", fr(r.min)),
        [a] => format!("1 endroit sous {} mm : {} mm", fr(r.min), fr(r.printed(a.least))),
        l => format!("{} endroits sous {} mm, le plus mince {} mm", l.len(), fr(r.min), fr(r.printed(l[0].least))),
    };
    if crumbs > 0 { s += &format!(". En plus, {crumbs} point{} de moins de 1 mm²", if crumbs > 1 { "s" } else { "" }); }
    if map.step as f64 > THICK_STEP * 1.01 { s += &format!(". Grande pièce : regardée tous les {} mm", fr(map.step as f64)); }
    s
}

/// In words, for a command: the thinnest places, where they are on the patient.
pub fn report(case: &Case, id: Id, r: Rule, p: &Progress) -> Result<String, String> {
    if !(r.min > 0.0 && r.scale > 0.0) { return Err("Épaisseur et échelle doivent être plus grandes que zéro".into()); }
    let o = case.get(id).ok_or("Pièce introuvable")?;
    let m = measure(&o.mesh, p)?;
    let (z, crumbs) = m.zones(r.here());
    let l: Vec<String> = z.iter().take(12).map(|z| { let w = o.world(z.at); format!("{} mm en [{:.1}, {:.1}, {:.1}]", fr(r.printed(z.least)), w.x, w.y, w.z) }).collect();
    Ok([vec![say(&m, &z, crumbs, r)], l].concat().join("\n"))
}

/// The value under a place of the surface; none where it is thick.
pub fn at(map: &Map, p: Vec3) -> Option<f32> { let w = map.through[map.mesh.nearest_within(p, map.step)?.tri as usize]; (w < map.most).then_some(w) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::case::Role;
    use kernel::glam::DVec3;
    use kernel::shapes::slab;

    #[test]
    fn printed_smaller_it_is_thinner() {
        let mut c = Case::default();
        let id = c.add("Plaque", Role::Part, slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(30.0, 20.0, 2.0))).id;
        let before = c.clone();
        let p = Progress::default();
        let run = |min, scale| report(&c, id, Rule { min, scale }, &p).unwrap();
        assert_eq!(run(1.0, 1.0), "Aucun endroit sous 1,0 mm");
        assert!(run(1.1, 0.5).starts_with("1 endroit sous 1,1 mm : 1,0 mm\n1,0 mm en ["), "{}", run(1.1, 0.5));
        assert!(c == before);
        // Every triangle has one colour; two faces between 1.5 and 3 mm are neither red nor plain.
        let m = measure(&c.get(id).unwrap().mesh, &p).unwrap();
        let plain = [0.5, 0.5, 0.5, 1.0];
        let a = paint(&m, Rule { min: 1.5, scale: 1.0 }, plain);
        assert!(a.zones.is_empty() && a.parts.iter().map(|p| p.0.tris.len()).sum::<usize>() == m.mesh.tris.len());
        assert!(a.parts.len() == 2 && a.parts.iter().all(|p| p.1 != THICK_RED));
        assert!(paint(&m, Rule { min: 2.5, scale: 1.0 }, plain).parts[0].1 == THICK_RED);
        assert!((at(&m, Vec3::new(1.0, 2.0, 1.0)).unwrap() - 2.0).abs() < 0.01 && at(&m, Vec3::new(15.0, 2.0, 0.0)).is_none());
    }
}
