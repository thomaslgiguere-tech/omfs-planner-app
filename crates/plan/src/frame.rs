//! The clinical reference frame: Frankfort horizontal, midsagittal and coronal planes. The anatomy never turns:
//! the frame is laid on it.
use crate::case::Case;
use crate::landmarks;
use kernel::glam::{DAffine3, DMat3, DVec3};

pub const NEEDED: [&str; 6] = ["PO_R", "PO_L", "OR_R", "OR_L", "N", "BA"];
pub const PLANE_SIZE: f64 = 140.0;

pub fn compute([po_r, po_l, or_r, or_l, n, ba]: [DVec3; 6]) -> DAffine3 {
    let left = (po_l - po_r).normalize();
    let anterior = (or_r + or_l) / 2.0 - (po_r + po_l) / 2.0;
    let up = left.cross(-anterior).normalize();
    let mut x = up.cross(n - ba).normalize();
    if x.dot(left) < 0.0 { x = -x; }
    DAffine3::from_mat3_translation(DMat3::from_cols(x, up.cross(x), up), n - up * (n - po_r).dot(up))
}

pub fn missing(case: &Case) -> Vec<&'static str> { NEEDED.iter().filter(|k| !case.landmarks.contains_key(**k)).map(|k| landmarks::kind(k).unwrap().name).collect() }

pub fn build(case: &mut Case) -> Result<String, String> {
    let m = missing(case);
    if !m.is_empty() { return Err(format!("Placez d'abord : {}", m.join(", "))); }
    let f = compute(NEEDED.map(|k| case.mark(k).unwrap()));
    if !f.is_finite() { return Err("Ces repères ne définissent pas un référentiel (points alignés ou confondus)".into()); }
    case.frame = Some(f);
    crate::movement::apply_all(case);
    Ok("Référentiel à jour".into())
}

/// A displacement as (left, anterior, up), in mm on the frame's axes.
pub fn clinical(axes: &DMat3, v: DVec3) -> [f64; 3] { let l = axes.transpose() * v; [l.x, -l.y, l.z] }

#[cfg(test)]
pub fn sample() -> [(&'static str, DVec3); 6] {
    [("PO_R", DVec3::new(-60.0, 90.0, 0.0)), ("PO_L", DVec3::new(60.0, 91.0, 1.0)), ("OR_R", DVec3::new(-30.0, 10.0, 2.0)), ("OR_L", DVec3::new(31.0, 10.0, 1.0)), ("N", DVec3::new(0.5, 0.0, 28.0)), ("BA", DVec3::new(0.0, 95.0, -8.0))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_its_own_landmarks() {
        let mut c = Case::default();
        assert!(build(&mut c).unwrap_err().contains("Nasion"));
        for (k, p) in sample() { landmarks::place(&mut c, k, p, None).unwrap(); }
        build(&mut c).unwrap();
        let f = c.frame.unwrap();
        let m = f.matrix3;
        assert!((m.determinant() - 1.0).abs() < 1e-12 && m.x_axis.x > 0.99 && m.z_axis.z > 0.99);
        let i = f.inverse();
        // Nasion and basion on the midsagittal plane, mid-orbitale as high as mid-porion.
        let [pr, pl, or, ol, n, ba] = NEEDED.map(|k| i.transform_point3(c.mark(k).unwrap()));
        assert!(n.x.abs() < 1e-9 && n.y.abs() < 1e-9 && ba.x.abs() < 1e-9);
        assert!((pr.z + pl.z - or.z - ol.z).abs() < 1e-9);
    }
}
