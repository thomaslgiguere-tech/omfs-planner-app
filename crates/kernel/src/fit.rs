//! Best rigid motions, and small systems of equations.
use glam::{DAffine3, DMat3, DQuat, DVec3};

/// Eigenvectors of a symmetric matrix (Jacobi rotations): (value, vector), largest first.
pub fn eigen<const N: usize>(mut a: [[f64; N]; N]) -> Vec<(f64, [f64; N])> {
    let mut v = [[0.0; N]; N];
    for (i, r) in v.iter_mut().enumerate() { r[i] = 1.0; }
    for _ in 0..60 {
        let off: f64 = (0..N).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        let all: f64 = a.iter().flatten().map(|x| x * x).sum();
        if off <= 1e-28 * all { break; }
        for p in 0..N { for q in p + 1..N {
            if a[p][q] == 0.0 { continue; }
            let t = { let h = (a[q][q] - a[p][p]) / (2.0 * a[p][q]); h.signum() / (h.abs() + (h * h + 1.0).sqrt()) };
            let t = if t == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..N { let (x, y) = (a[k][p], a[k][q]); a[k][p] = c * x - s * y; a[k][q] = s * x + c * y; }
            for k in 0..N { let (x, y) = (a[p][k], a[q][k]); a[p][k] = c * x - s * y; a[q][k] = s * x + c * y; }
            for r in v.iter_mut() { let (x, y) = (r[p], r[q]); r[p] = c * x - s * y; r[q] = s * x + c * y; }
        } }
    }
    let mut out: Vec<_> = (0..N).map(|k| (a[k][k], std::array::from_fn(|i| v[i][k]))).collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out
}

/// Rotation and translation bringing the first points on the second ones (weighted least squares, never a mirror).
pub fn rigid(from: &[DVec3], to: &[DVec3], weights: Option<&[f64]>) -> DAffine3 {
    let w = |i: usize| weights.map_or(1.0, |w| w[i]);
    let total: f64 = (0..from.len()).map(w).sum();
    if from.is_empty() || total <= 0.0 { return DAffine3::IDENTITY; }
    let mean = |l: &[DVec3]| l.iter().enumerate().map(|(i, p)| *p * w(i)).sum::<DVec3>() / total;
    let (a, b) = (mean(from), mean(to));
    let mut s = [[0.0; 3]; 3];
    for i in 0..from.len() { let (p, q) = ((from[i] - a).to_array(), (to[i] - b).to_array()); for r in 0..3 { for c in 0..3 { s[r][c] += w(i) * p[r] * q[c]; } } }
    // Horn: the best rotation is the largest eigenvector of this matrix.
    let n = [
        [s[0][0] + s[1][1] + s[2][2], s[1][2] - s[2][1], s[2][0] - s[0][2], s[0][1] - s[1][0]],
        [s[1][2] - s[2][1], s[0][0] - s[1][1] - s[2][2], s[0][1] + s[1][0], s[2][0] + s[0][2]],
        [s[2][0] - s[0][2], s[0][1] + s[1][0], s[1][1] - s[0][0] - s[2][2], s[1][2] + s[2][1]],
        [s[0][1] - s[1][0], s[2][0] + s[0][2], s[1][2] + s[2][1], s[2][2] - s[0][0] - s[1][1]],
    ];
    let q = eigen(n)[0].1;
    let r = DMat3::from_quat(DQuat::from_xyzw(q[1], q[2], q[3], q[0]).normalize());
    DAffine3::from_mat3_translation(r, b - r * a)
}

/// The same with one size for all directions: rotation, translation and scale (never a mirror).
pub fn similar(from: &[DVec3], to: &[DVec3]) -> DAffine3 {
    let r = rigid(from, to, None).matrix3;
    let mean = |l: &[DVec3]| l.iter().sum::<DVec3>() / l.len().max(1) as f64;
    let (a, b) = (mean(from), mean(to));
    let all: f64 = from.iter().map(|p| (*p - a).length_squared()).sum();
    let s = if all > 0.0 { from.iter().zip(to).map(|(p, q)| (r * (*p - a)).dot(*q - b)).sum::<f64>() / all } else { 1.0 };
    DAffine3::from_mat3_translation(r * s, b - r * a * s)
}
/// Second extent of points over the first: near 0 when they are on one line.
pub fn spread(p: &[DVec3]) -> f64 {
    let c = p.iter().sum::<DVec3>() / p.len().max(1) as f64;
    let mut m = [[0.0; 3]; 3];
    for q in p { let d = (*q - c).to_array(); for i in 0..3 { for j in 0..3 { m[i][j] += d[i] * d[j]; } } }
    let e = eigen(m);
    (e[1].0.max(0.0) / e[0].0.max(1e-18)).sqrt()
}

/// Least squares: the x minimising the sum of w (row·x - value)². Directions the rows say nothing about stay at zero.
pub fn least_squares<const N: usize>(rows: impl IntoIterator<Item = ([f64; N], f64, f64)>) -> [f64; N] {
    let (mut a, mut b) = ([[0.0; N]; N], [0.0; N]);
    for (r, v, w) in rows { for i in 0..N { b[i] += w * r[i] * v; for j in 0..N { a[i][j] += w * r[i] * r[j]; } } }
    let e = eigen(a);
    let top = e[0].0.max(1e-300);
    let mut x = [0.0; N];
    for (l, v) in e { if l > 1e-12 * top { let k = (0..N).map(|i| v[i] * b[i]).sum::<f64>() / l; for i in 0..N { x[i] += k * v[i]; } } }
    x
}

/// The small motion that reduces most the distances of points to the planes they face (point, on the surface, normal, weight).
pub fn to_planes(p: &[(DVec3, DVec3, DVec3, f64)]) -> DAffine3 {
    if p.is_empty() { return DAffine3::IDENTITY; }
    let c = p.iter().map(|x| x.0).sum::<DVec3>() / p.len() as f64;
    let x = least_squares(p.iter().map(|(q, on, n, w)| { let r = (*q - c).cross(*n); ([r.x, r.y, r.z, n.x, n.y, n.z], -(*q - *on).dot(*n), *w) }));
    let (o, t) = (DVec3::new(x[0], x[1], x[2]), DVec3::new(x[3], x[4], x[5]));
    let r = DQuat::from_scaled_axis(o);
    DAffine3::from_translation(c + t) * DAffine3::from_quat(r) * DAffine3::from_translation(-c)
}

/// Remove any drift: rotation and translation only.
pub fn as_rigid(m: &DAffine3) -> DAffine3 { DAffine3::from_rotation_translation(DQuat::from_mat3(&m.matrix3).normalize(), m.translation) }

/// Best plane through points: (centre, unit normal).
pub fn plane(p: &[DVec3]) -> (DVec3, DVec3) {
    let c = p.iter().sum::<DVec3>() / p.len().max(1) as f64;
    let mut a = [[0.0; 3]; 3];
    for q in p { let d = (*q - c).to_array(); for i in 0..3 { for j in 0..3 { a[i][j] += d[i] * d[j]; } } }
    (c, eigen(a)[2].1.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_motion_is_found() {
        let p: Vec<DVec3> = (0..20).map(|i| { let t = i as f64; DVec3::new((t * 1.7).sin() * 20.0, (t * 0.9).cos() * 12.0, (t * 2.3).sin() * 5.0 + 60.0) }).collect();
        for turn in [0.0, 0.4, 3.1] {
            let m = DAffine3::from_rotation_translation(DQuat::from_axis_angle(DVec3::new(1.0, 2.0, -0.5).normalize(), turn), DVec3::new(30.0, -4.0, 9.0));
            let q: Vec<DVec3> = p.iter().map(|p| m.transform_point3(*p)).collect();
            let f = rigid(&p, &q, None);
            assert!(p.iter().zip(&q).all(|(a, b)| f.transform_point3(*a).distance(*b) < 1e-9), "{turn}");
        }
        // Weights: a wrong point of no weight changes nothing.
        let mut q = p.clone();
        q[3] += DVec3::X * 50.0;
        let w: Vec<f64> = (0..20).map(|i| if i == 3 { 0.0 } else { 1.0 }).collect();
        assert!(rigid(&p, &q, Some(&w)).transform_point3(p[0]).distance(p[0]) < 1e-9);
    }

    #[test]
    fn planes_and_equations() {
        let x = least_squares((0..10).map(|i| { let t = i as f64; ([t, 1.0, 0.0], 2.0 * t - 3.0, 1.0) }));
        assert!((x[0] - 2.0).abs() < 1e-9 && (x[1] + 3.0).abs() < 1e-9 && x[2] == 0.0);
        let p: Vec<DVec3> = (0..30).map(|i| DVec3::new((i % 6) as f64, (i / 6) as f64, 0.0) + DVec3::splat(4.0)).collect();
        assert!((plane(&p).1.z.abs() - 1.0).abs() < 1e-12);
        // Points on three walls, moved a little: one step nearly brings them back.
        let off = DAffine3::from_rotation_translation(DQuat::from_rotation_z(0.002), DVec3::new(0.05, -0.02, 0.03));
        let mut l = vec![];
        for n in [DVec3::X, DVec3::Y, DVec3::Z] { for i in 0..9 { let (u, v) = n.any_orthonormal_pair(); let on = n * 5.0 + u * (i % 3) as f64 + v * (i / 3) as f64; let q = off.transform_point3(on); l.push((q, q - n * (q - n * 5.0).dot(n), n, 1.0)); } }
        let back = to_planes(&l) * off;
        assert!(back.translation.length() < 1e-3 && (back.matrix3.x_axis - DVec3::X).length() < 1e-4, "{back:?}");
    }
}
