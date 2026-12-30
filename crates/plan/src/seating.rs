//! Seats a mobile dental surface on a fixed one: springs between chosen points place it roughly, a magnet closes the
//! gaps, and the teeth stop at the overlap allowed. Each step aims straight at the equilibrium and is shortened only
//! if it does not help. Distances are exact everywhere (the add-on reads a coarse grid away from the contacts).
use crate::params::*;
use kernel::glam::{DAffine3, DMat3, DQuat, DVec3};
use kernel::{Mesh, Progress, fit};
use rayon::prelude::*;
use std::collections::HashSet;

/// A point clearly behind the closest face is inside; beside an edge the face says nothing.
const SIGN_MIN_COS: f64 = 0.3;
const CONVERGED: f64 = 1e-3;

/// A dental surface, open like a scan or closed, with its open border known.
pub struct Arch<'a> { pub mesh: &'a Mesh, border: Vec<bool>, /// Its corners.
    rim: Vec<bool>,
    /// The vertices the magnet pulls on: the crowns, when they are known. Empty: all.
    pub teeth: Vec<u32> }

#[derive(Clone, Copy)]
pub struct Touch { pub d: f64, pub on: DVec3, pub normal: DVec3 }

impl<'a> Arch<'a> {
    pub fn new(mesh: &'a Mesh) -> Self {
        mesh.bvh();
        let mut rim = HashSet::new();
        for e in kernel::repair::open_edges(&mesh.tris) { rim.insert((e.0.min(e.1), e.0.max(e.1))); }
        let border = mesh.tris.par_iter().map(|t| !rim.is_empty() && [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].iter().any(|(a, b)| rim.contains(&(*a.min(b), *a.max(b))))).collect();
        let mut corners = vec![false; mesh.verts.len()];
        for (a, b) in rim { corners[a as usize] = true; corners[b as usize] = true; }
        Self { mesh, border, rim: corners, teeth: vec![] }
    }
    /// The magnet pulls on the crowns only: gum facing gum says nothing about the bite.
    pub fn on_teeth(mut self, crown: &[bool]) -> Self {
        if crown.len() == self.mesh.verts.len() { self.teeth = (0..crown.len() as u32).filter(|i| crown[*i as usize]).collect(); }
        self
    }
    /// Signed distance of a point given in the surface's own coordinates: negative inside. None if nothing is within
    /// reach, or if the nearest place is the open border, where inside means nothing.
    pub fn touch(&self, p: DVec3, reach: f64) -> Option<Touch> {
        let n = self.mesh.nearest_within(p.as_vec3(), reach as f32)?;
        if self.border[n.tri as usize] { return None; }
        // The nearest place can be a corner of the border, reached through a face that only touches it there.
        if self.mesh.tris[n.tri as usize].iter().any(|v| self.rim[*v as usize] && self.mesh.verts[*v as usize].distance_squared(n.point) < 1e-8) { return None; }
        let (on, normal) = (n.point.as_dvec3(), self.mesh.face_normal(n.tri).as_dvec3());
        let d = p.distance(on);
        Some(Touch { d: if d > 1e-9 && (p - on).dot(normal) < -SIGN_MIN_COS * d { -d } else { d }, on, normal })
    }
    /// The same for a point elsewhere, the surface being at `pose`.
    fn touch_at(&self, pose: &DAffine3, inverse: &DAffine3, p: DVec3, reach: f64) -> Option<Touch> {
        self.touch(inverse.transform_point3(p), reach).map(|t| Touch { d: t.d, on: pose.transform_point3(t.on), normal: pose.transform_vector3(t.normal) })
    }
    fn some(&self, n: usize) -> Vec<DVec3> {
        let v = &self.mesh.verts;
        if !self.teeth.is_empty() { let k = self.teeth.len().min(n); return (0..k).map(|i| v[self.teeth[i * self.teeth.len() / k] as usize].as_dvec3()).collect(); }
        let k = v.len().min(n); (0..k).map(|i| v[i * v.len() / k].as_dvec3()).collect()
    }
}

/// Where a plane closes the anterior teeth: beyond it, along the normal, are the incisors.
pub type Zone = Option<(DVec3, DVec3)>;
pub fn in_zone(z: &Zone, p: DVec3) -> bool { z.is_some_and(|(o, n)| (p - o).dot(n) > 0.0) }

#[derive(Clone, Copy)]
pub struct Spring { /// In the mobile surface's coordinates.
    pub mobile: DVec3, /// In the patient's.
    pub fixed: DVec3, pub weight: f64 }

/// Another surface the mobile one may touch, never enter.
pub struct Obstacle<'a> { pub arch: &'a Arch<'a>, pub pose: DAffine3, pub theirs: Vec<DVec3>, pub mine: Vec<DVec3> }

pub struct Job<'a> {
    pub fixed: &'a Arch<'a>, pub fixed_pose: DAffine3, pub mobile: &'a Arch<'a>,
    pub springs: Vec<Spring>,
    /// Anterior zone of each side (the mobile one in its own coordinates).
    pub fixed_zone: Zone, pub mobile_zone: Zone,
    /// Overlap allowed, anterior and posterior.
    pub limits: [f64; 2],
    /// Share of the springs in the guidance (the magnet has the rest), and the length under which they let go.
    pub share: f64, pub release: f64,
    /// Rotational spring back to an orientation: stiffness, orientation.
    pub hold: Option<(f64, DMat3)>,
    /// The motions allowed (rotation, translation); None: all.
    pub free: Option<Vec<[f64; 6]>>,
    pub obstacles: Vec<Obstacle<'a>>,
    /// Which way the mobile surface opens: wedged past what is allowed, it is lifted that way and closed again.
    pub open: Option<DVec3>,
}

struct Contact { t: Touch, limit: f64, magnet: bool, /// Outward direction of the mobile surface's motion that opens the gap, and where it applies.
    row: [f64; 6] }
struct Tests { mobile: Vec<DVec3>, fixed: Vec<DVec3>, magnet: [usize; 2] }
struct Guides { springs: Vec<f64>, magnet: f64, /// Width of the gaps that count, mm: infinite, all alike; small, the places nearly in contact.
    width: f64 }
impl Guides {
    fn share(&self, d: f64) -> f64 { if self.width.is_finite() { (-(d / self.width).powi(2)).exp() } else { 1.0 } }
    fn cost(&self, d: f64) -> f64 { if self.width.is_finite() { self.width.powi(2) * (1.0 - self.share(d)) } else { d * d } }
}

fn row(p: DVec3, n: DVec3, centre: DVec3) -> [f64; 6] { let r = (p - centre).cross(n); [r.x, r.y, r.z, n.x, n.y, n.z] }

impl Job<'_> {
    fn centre(&self, pose: &DAffine3) -> DVec3 { pose.transform_point3(self.mobile.mesh.center().as_dvec3()) }

    /// Every test point near the other surface: the ordinary ones, then the obstacles'.
    fn measure(&self, t: &Tests, pose: &DAffine3) -> [Vec<Contact>; 2] {
        let (inverse, back) = (pose.inverse(), self.fixed_pose.inverse());
        let zone = self.mobile_zone.map(|(o, n)| (pose.transform_point3(o), pose.transform_vector3(n)));
        let c = self.centre(pose);
        let limit = |a: bool| self.limits[!a as usize];
        let reach = OCC_SEARCH_DISTANCE;
        let mut all: Vec<Contact> = t.mobile.par_iter().enumerate().filter_map(|(i, p)| {
            let p = pose.transform_point3(*p);
            let t1 = self.fixed.touch_at(&self.fixed_pose, &back, p, reach)?;
            Some(Contact { t: t1, limit: limit(in_zone(&zone, p) || in_zone(&self.fixed_zone, t1.on)), magnet: i < t.magnet[0], row: row(p, t1.normal, c) })
        }).collect();
        all.par_extend(t.fixed.par_iter().enumerate().filter_map(|(i, p)| {
            let t2 = self.mobile.touch_at(pose, &inverse, *p, reach)?;
            Some(Contact { t: t2, limit: limit(in_zone(&self.fixed_zone, *p) || in_zone(&zone, t2.on)), magnet: i < t.magnet[1], row: row(t2.on, -t2.normal, c) })
        }));
        let mut others = vec![];
        for o in &self.obstacles {
            let to = o.pose.inverse();
            others.par_extend(o.mine.par_iter().filter_map(|p| { let p = pose.transform_point3(*p); let t = o.arch.touch_at(&o.pose, &to, p, reach)?; Some(Contact { t, limit: SEG_NEIGHBOUR_OVERLAP, magnet: false, row: row(p, t.normal, c) }) }));
            others.par_extend(o.theirs.par_iter().filter_map(|p| { let p = o.pose.transform_point3(*p); let t = self.mobile.touch_at(pose, &inverse, p, reach)?; Some(Contact { t, limit: SEG_NEIGHBOUR_OVERLAP, magnet: false, row: row(t.on, -t.normal, c) }) }));
        }
        [all, others]
    }

    fn lengths(&self, pose: &DAffine3) -> Vec<f64> { self.springs.iter().map(|s| pose.transform_point3(s.mobile).distance(s.fixed)).collect() }

    /// How much each spring and the magnet pull from here: each group counts as a whole, so a thousand points of
    /// the magnet do not drown three springs; what a short spring lets go goes to the magnet.
    fn guides(&self, contacts: &[Contact], pose: &DAffine3, width: f64) -> Guides {
        let n = self.springs.len();
        let (mut pull, mut springs) = (0.0, vec![]);
        if n > 0 {
            let fade: Vec<f64> = self.lengths(pose).iter().map(|l| if self.release <= 0.0 || self.share >= 1.0 { 1.0 } else { OCC_SPRING_RESIDUAL + (1.0 - OCC_SPRING_RESIDUAL) * (l / self.release).clamp(0.0, 1.0) }).collect();
            let share = if width < OCC_CONTACT_WIDTHS[0] { self.share * OCC_FINISH_SPRINGS } else { self.share };
            pull = share * fade.iter().sum::<f64>() / n as f64;
            let w: Vec<f64> = self.springs.iter().zip(&fade).map(|(s, f)| s.weight * f).collect();
            let all: f64 = w.iter().sum();
            springs = w.iter().map(|x| x / all * pull).collect();
        }
        let mut g = Guides { springs, magnet: 0.0, width };
        let near: f64 = contacts.iter().filter(|c| c.magnet && c.t.d > 0.0 && c.t.d < OCC_MAGNET_RANGE).map(|c| g.share(c.t.d)).sum();
        if near > 1e-6 { g.magnet = (1.0 - if n > 0 { pull } else { self.share }) / near; }
        g
    }

    /// What the seating makes as small as possible.
    fn energy(&self, g: &Guides, c: &[Vec<Contact>; 2], pose: &DAffine3, tests: &Tests) -> f64 {
        let mut total: f64 = self.lengths(pose).iter().zip(&g.springs).map(|(l, w)| w * l * l).sum();
        if let Some((k, to)) = &self.hold { total += k * turned(&pose.matrix3, to).length_squared(); }
        let r = OCC_MAGNET_RANGE;
        // A point with nothing within reach counts as a gap as wide as the magnet's range.
        let pulled = c[0].iter().filter(|c| c.magnet).map(|c| g.cost(c.t.d.clamp(0.0, r))).sum::<f64>();
        let absent = tests.magnet[0] + tests.magnet[1] - c[0].iter().filter(|c| c.magnet).count();
        let beyond: f64 = c.iter().flatten().map(|c| (-c.limit - c.t.d).max(0.0).powi(2)).sum();
        total + g.magnet * (pulled + absent as f64 * g.cost(r)) + OCC_LIMIT_STIFFNESS * beyond
    }

    /// The motion towards the equilibrium, in one step: springs and gaps closed whole, points near their limit held.
    fn step(&self, g: &Guides, c: &[Vec<Contact>; 2], pose: &DAffine3) -> [f64; 6] {
        let centre = self.centre(pose);
        let all: Vec<[f64; 6]> = (0..6).map(|i| std::array::from_fn(|k| (i == k) as u8 as f64)).collect();
        let free = self.free.as_ref().unwrap_or(&all);
        let k = free.len();
        let cut = |r: &[f64; 6]| -> [f64; 6] { std::array::from_fn(|i| if i < k { (0..6).map(|j| free[i][j] * r[j]).sum() } else { 0.0 }) };
        let mut e = Equations::default();
        for a in &all { e.add(&cut(a), 0.0, 1e-6); }
        for (s, w) in self.springs.iter().zip(&g.springs) {
            let p = pose.transform_point3(s.mobile);
            for n in [DVec3::X, DVec3::Y, DVec3::Z] { e.add(&cut(&row(p, n, centre)), (s.fixed - p).dot(n), *w); }
        }
        for x in c[0].iter().filter(|x| x.magnet && x.t.d > 0.0 && x.t.d < OCC_MAGNET_RANGE) { e.add(&cut(&x.row), -x.t.d, g.magnet * g.share(x.t.d)); }
        if let Some((s, to)) = &self.hold { let o = turned(&pose.matrix3, to).to_array(); for i in 0..3 { e.add(&cut(&all[i]), -o[i], *s); } }
        let held: Vec<([f64; 6], f64)> = c.iter().flatten().filter(|x| x.t.d < -x.limit + OCC_LIMIT_BAND).map(|x| (cut(&x.row), -x.limit - x.t.d)).collect();
        let y = e.solve_held(k, &held);
        let mut x: [f64; 6] = std::array::from_fn(|j| (0..k).map(|i| y[i] * free[i][j]).sum());
        let (turn, shift) = (DVec3::new(x[0], x[1], x[2]).length(), DVec3::new(x[3], x[4], x[5]).length());
        let scale = (OCC_MAX_STEP / shift.max(1e-12)).min(OCC_MAX_STEP.to_radians() / turn.max(1e-12)).min(1.0);
        for v in &mut x { *v *= scale; }
        x
    }

    fn solve(&self, tests: &Tests, width: f64, pose: &mut DAffine3, max: usize, path: &mut Vec<DAffine3>, p: &Progress) -> Result<(usize, bool), String> {
        let mut c = self.measure(tests, pose);
        let mut last = [f64::MAX; 2];
        for i in 1..=max {
            p.check()?;
            let g = self.guides(&c[0], pose, width);
            let now = self.energy(&g, &c, pose, tests);
            let mut x = self.step(&g, &c, pose);
            let mut found = None;
            for _ in 0..=OCC_LINE_SEARCH {
                let to = fit::as_rigid(&(motion(&x, self.centre(pose)) * *pose));
                let trial = self.measure(tests, &to);
                if self.energy(&g, &trial, &to, tests) < now { found = Some((to, trial)); break; }
                for v in &mut x { *v /= 2.0; }
            }
            let Some((to, trial)) = found else { return Ok((i, true)) }; // nothing helps any more: the equilibrium
            (*pose, c) = (to, trial);
            path.push(*pose);
            last = [DVec3::new(x[3], x[4], x[5]).length(), DVec3::new(x[0], x[1], x[2]).length().to_degrees()];
            if last.iter().all(|v| *v < CONVERGED) { return Ok((i, true)); }
        }
        Ok((max, last.iter().all(|v| *v < OCC_SETTLED)))
    }

    /// Every vertex near the other surface, one per small cube: a sample can miss the tip of a cusp, which is what
    /// sets the overlap.
    fn near(&self, pose: &DAffine3) -> [Vec<DVec3>; 2] {
        let one = |a: &Arch, from: &DAffine3, b: &Arch, to: &DAffine3| {
            let m = to.inverse() * *from;
            let l: Vec<DVec3> = a.mesh.verts.par_iter().map(|v| v.as_dvec3()).filter(|v| b.touch(m.transform_point3(*v), OCC_FINISH_BAND).is_some()).collect();
            let mut seen = HashSet::new();
            l.into_iter().filter(|v| seen.insert((*v / OCC_FINISH_SPACING).floor().as_ivec3())).collect::<Vec<_>>()
        };
        [one(self.mobile, pose, self.fixed, &self.fixed_pose), one(self.fixed, &self.fixed_pose, self.mobile, pose).into_iter().map(|p| self.fixed_pose.transform_point3(p)).collect()]
    }

    fn tests(&self, more: Option<[Vec<DVec3>; 2]>) -> Tests {
        let mut mobile = self.mobile.some(OCC_SAMPLES);
        let mut fixed: Vec<DVec3> = self.fixed.some(OCC_SAMPLES).into_iter().map(|p| self.fixed_pose.transform_point3(p)).collect();
        let magnet = [mobile.len(), fixed.len()];
        if let Some([a, b]) = more { mobile.extend(a); fixed.extend(b); }
        Tests { mobile, fixed, magnet }
    }

    /// From this pose to the seated one. The path is kept, to show the movement.
    pub fn seat(&self, pose: &mut DAffine3, path: &mut Vec<DAffine3>, p: &Progress) -> Result<(usize, bool), String> {
        let first = self.solve(&self.tests(None), f64::INFINITY, pose, OCC_MAX_ITERATIONS, path, p)?.0;
        p.set(0.7);
        let (last, ok) = self.finish(0, pose, path, p)?;
        Ok((first + last, ok))
    }
    /// The last tenths, on every point near the contacts. Between two crowns, the places nearly in contact count more
    /// and more: as much contact as the anatomy allows, not the smallest average gap.
    fn finish(&self, from: usize, pose: &mut DAffine3, path: &mut Vec<DAffine3>, p: &Progress) -> Result<(usize, bool), String> {
        let (mut n, mut ok) = (0, true);
        for width in if self.mobile.teeth.is_empty() { &[f64::INFINITY][..] } else { &OCC_CONTACT_WIDTHS[from..] } {
            let (k, o) = self.solve(&self.tests(Some(self.near(pose))), *width, pose, OCC_FINISH_ITERATIONS, path, p)?;
            (n, ok) = (n + k, o);
        }
        let Some(open) = self.open else { return Ok((n, ok)) };
        for _ in 0..OCC_LIFTS {
            let over = self.contact(pose).1;
            if over <= OCC_LIMIT_MARGIN { break; }
            pose.translation += open * (over + OCC_LIFT);
            let (k, o) = self.solve(&self.tests(Some(self.near(pose))), OCC_CONTACT_WIDTHS[1], pose, OCC_FINISH_ITERATIONS, path, p)?;
            (n, ok) = (n + k, o);
        }
        Ok((n, ok))
    }

    /// Several places around this one, each seated roughly; the one `worth` prefers is finished. The path is the
    /// chosen one's. None: none of them is acceptable.
    /// `nudges`: small motions about the arch's centre, tried around the best place as long as they find a better one.
    pub fn best(&self, starts: &[DAffine3], nudges: &[DAffine3], worth: &(dyn Fn(&DAffine3) -> Option<f64> + Sync), pose: &mut DAffine3, path: &mut Vec<DAffine3>, p: &Progress) -> Result<Option<(usize, bool)>, String> {
        let tests = self.tests(None);
        let mut tried: Vec<(f64, DAffine3, Vec<DAffine3>, usize)> = starts.par_iter().map(|from| {
            let (mut at, mut way) = (*from, vec![*from]);
            let (mut n, _) = self.solve(&tests, f64::INFINITY, &mut at, OCC_MAX_ITERATIONS, &mut way, p)?;
            n += self.solve(&tests, OCC_CONTACT_WIDTHS[0], &mut at, OCC_FINISH_ITERATIONS, &mut way, p)?.0;
            Ok(worth(&at).map(|w| (w, at, way, n)))
        }).collect::<Result<Vec<_>, String>>()?.into_iter().flatten().collect();
        p.set(0.7);
        tried.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Several starts end at the same place: only different ones are worth finishing.
        let mut apart: Vec<(DAffine3, Vec<DAffine3>, usize)> = vec![];
        for (_, at, way, n) in tried {
            if apart.len() >= OCC_FINALISTS { break; }
            if apart.iter().all(|x| self.centre(&x.0).distance(self.centre(&at)) > 0.1 || turned(&x.0.matrix3, &at.matrix3).length() > 0.005) { apart.push((at, way, n)); }
        }
        type Done = (f64, DAffine3, Vec<DAffine3>, usize, bool);
        let finished = |from: usize, l: Vec<(DAffine3, Vec<DAffine3>, usize)>| -> Result<Option<Done>, String> {
            let l = l.into_par_iter().map(|(mut at, mut way, n)| { let (k, ok) = self.finish(from, &mut at, &mut way, p)?; Ok(worth(&at).map(|w| (w, at, way, n + k, ok))) }).collect::<Result<Vec<_>, String>>()?;
            Ok(l.into_iter().flatten().max_by(|a, b| a.0.total_cmp(&b.0)))
        };
        let Some(mut best) = finished(1, apart)? else { return Ok(None) };
        for round in 0..OCC_NUDGE_ROUNDS {
            p.set(0.8 + 0.2 * round as f32 / OCC_NUDGE_ROUNDS as f32);
            let c = self.centre(&best.1);
            let l = nudges.iter().map(|m| (DAffine3::from_translation(c) * *m * DAffine3::from_translation(-c) * best.1, vec![], 0)).collect();
            match finished(2, l)? {
                // The way shown stays the first one; only its end is adjusted.
                Some(x) if x.0 > best.0 * 1.01 => { let mut way = std::mem::take(&mut best.2); way.push(x.1); best = (x.0, x.1, way, best.3 + x.3, x.4); }
                _ => break,
            }
        }
        // Once more from there, every point near the contacts read again: nothing past what is allowed.
        let (_, mut at, mut way, n, _) = best;
        let (k, ok) = self.finish(2, &mut at, &mut way, p)?;
        *pose = at;
        path.extend(way);
        Ok(Some((n + k, ok)))
    }

    /// Where the springs alone would bring it.
    pub fn points_only(&self, pose: &DAffine3) -> DAffine3 {
        let from: Vec<DVec3> = self.springs.iter().map(|s| pose.transform_point3(s.mobile)).collect();
        let to: Vec<DVec3> = self.springs.iter().map(|s| s.fixed).collect();
        let w: Vec<f64> = self.springs.iter().map(|s| s.weight).collect();
        fit::as_rigid(&(fit::rigid(&from, &to, Some(&w)) * *pose))
    }

    /// How much of the surfaces is in contact (in points, for comparing two places), and how far past what is allowed.
    pub fn contact(&self, pose: &DAffine3) -> (f64, f64) {
        let c = self.measure(&self.tests(Some(self.near(pose))), pose);
        let near = c[0].iter().filter(|c| c.magnet).map(|c| ((OCC_GAP_FAR - c.t.d) / (OCC_GAP_FAR - OCC_CONTACT)).clamp(0.0, 1.0)).sum();
        (near, c.iter().flatten().map(|c| -c.t.d - c.limit).fold(0.0, f64::max))
    }

    /// Deepest overlap with the fixed surface.
    pub fn deepest(&self, pose: &DAffine3) -> f64 { self.measure(&self.tests(Some(self.near(pose))), pose)[0].iter().map(|c| -c.t.d).fold(0.0, f64::max) }

    /// Already inside a neighbour: straight out first, along its surface. From inside, the solver would rather climb
    /// over its crown.
    pub fn clear(&self, pose: &mut DAffine3) {
        for _ in 0..SEG_CLEAR_STEPS {
            let (mut push, mut depth) = (DVec3::ZERO, 0.0f64);
            for o in &self.obstacles {
                let to = o.pose.inverse();
                for p in &o.mine { if let Some(t) = o.arch.touch_at(&o.pose, &to, pose.transform_point3(*p), OCC_SEARCH_DISTANCE) && t.d < -SEG_NEIGHBOUR_OVERLAP { push -= t.normal * t.d; depth = depth.max(-t.d); } }
            }
            if depth <= 0.0 || push.length() < 1e-9 { break; }
            pose.translation += push.normalize() * depth.min(OCC_MAX_STEP);
        }
    }
}

/// Rotation (axis times angle) from an orientation to another.
pub fn turned(now: &DMat3, from: &DMat3) -> DVec3 { let q = DQuat::from_mat3(&(*now * from.transpose())); (if q.w < 0.0 { -q } else { q }).to_scaled_axis() }

fn motion(x: &[f64; 6], centre: DVec3) -> DAffine3 {
    DAffine3::from_translation(centre + DVec3::new(x[3], x[4], x[5])) * DAffine3::from_quat(DQuat::from_scaled_axis(DVec3::new(x[0], x[1], x[2]))) * DAffine3::from_translation(-centre)
}

#[derive(Default, Clone)]
struct Equations { a: [[f64; 6]; 6], b: [f64; 6] }
impl Equations {
    fn add(&mut self, r: &[f64; 6], value: f64, w: f64) { for i in 0..6 { self.b[i] += w * r[i] * value; for j in 0..6 { self.a[i][j] += w * r[i] * r[j]; } } }
    fn solve(&self, n: usize) -> [f64; 6] {
        let (mut a, mut b) = (self.a, self.b);
        for i in 0..n {
            let p = (i..n).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap();
            a.swap(i, p); b.swap(i, p);
            if a[i][i].abs() < 1e-300 { continue; }
            for r in i + 1..n { let f = a[r][i] / a[i][i]; for c in i..n { a[r][c] -= f * a[i][c]; } b[r] -= f * b[i]; }
        }
        let mut x = [0.0; 6];
        for i in (0..n).rev() { x[i] = if a[i][i].abs() < 1e-300 { 0.0 } else { (b[i] - (i + 1..n).map(|c| a[i][c] * x[c]).sum::<f64>()) / a[i][i] }; }
        x
    }
    /// The same, some points held: row·x at least the value. Those that would pass are held in turn, the worst first;
    /// one the motion leaves behind is let go, or it would glue the arches together.
    fn solve_held(&self, n: usize, rows: &[([f64; 6], f64)]) -> [f64; 6] {
        let mut held = vec![false; rows.len()];
        let mut x = self.solve(n);
        for _ in 0..OCC_LIMIT_ROUNDS {
            let excess: Vec<f64> = rows.iter().map(|(r, v)| v - (0..n).map(|i| r[i] * x[i]).sum::<f64>()).collect();
            let mut worst: Vec<usize> = (0..rows.len()).filter(|i| !held[*i] && excess[*i] > 1e-3).collect();
            worst.sort_by(|a, b| excess[*b].total_cmp(&excess[*a]));
            worst.truncate(6);
            let mut changed = !worst.is_empty();
            for i in 0..rows.len() { if held[i] && excess[i] < 0.0 { held[i] = false; changed = true; } }
            if !changed { break; }
            for i in worst { held[i] = true; }
            let mut e = self.clone();
            for (i, (r, v)) in rows.iter().enumerate() { if held[i] { e.add(r, *v, OCC_LIMIT_STIFFNESS); } }
            x = e.solve(n);
        }
        x
    }
}

/// Evenly paced poses between the recorded ones, to play a seating back.
pub fn frames(path: &[DAffine3], ease_first: bool) -> Vec<DAffine3> {
    let mut out: Vec<DAffine3> = path.first().copied().into_iter().collect();
    for (k, w) in path.windows(2).enumerate() {
        let (qa, qb) = (DQuat::from_mat3(&w[0].matrix3), DQuat::from_mat3(&w[1].matrix3));
        let n = (w[0].translation.distance(w[1].translation) / OCC_PLAYBACK_MM).max(qa.angle_between(qb).to_degrees() / OCC_PLAYBACK_DEG).ceil().clamp(1.0, 40.0) as usize;
        for f in 1..=n {
            let t = f as f64 / n as f64;
            let t = if ease_first && k == 0 { t * t * (3.0 - 2.0 * t) } else { t };
            out.push(DAffine3::from_rotation_translation(qa.slerp(qb, t), w[0].translation.lerp(w[1].translation, t)));
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kernel::glam::Vec3;

    /// A bumpy sheet, open like a scan, its outside up or down.
    pub fn sheet(up: bool, n: usize, step: f32, z: impl Fn(f32, f32) -> f32) -> Mesh {
        let at = |i: usize, j: usize| { let (x, y) = ((i as f32 - n as f32 / 2.0) * step, (j as f32 - n as f32 / 2.0) * step); Vec3::new(x, y, z(x, y)) };
        let verts = (0..=n).flat_map(|i| (0..=n).map(move |j| (i, j))).map(|(i, j)| at(i, j)).collect();
        let k = |i: usize, j: usize| (i * (n + 1) + j) as u32;
        let tris = (0..n).flat_map(|i| (0..n).flat_map(move |j| [[k(i, j), k(i + 1, j), k(i + 1, j + 1)], [k(i, j), k(i + 1, j + 1), k(i, j + 1)]])).map(|t| if up { t } else { [t[0], t[2], t[1]] }).collect();
        Mesh::new(verts, tris)
    }

    fn teeth(x: f32, y: f32) -> f32 { 1.5 * (x * 0.8).sin() * (y * 0.8).cos() }

    #[test]
    fn an_arch_finds_its_place_and_stops_at_the_overlap_allowed() {
        let (low, up) = (sheet(true, 80, 0.5, teeth), sheet(false, 60, 0.5, teeth));
        let (low, up) = (Arch::new(&low), Arch::new(&up));
        let marks = [DVec3::new(-10.0, -8.0, 0.0), DVec3::new(10.0, -8.0, 0.0), DVec3::new(0.0, 10.0, 0.0)].map(|p| p + DVec3::Z * teeth(p.x as f32, p.y as f32) as f64);
        for allowed in [0.0, 0.2] {
            let job = Job { fixed: &low, fixed_pose: DAffine3::IDENTITY, mobile: &up, springs: marks.iter().map(|p| Spring { mobile: *p, fixed: *p + DVec3::new(0.2, -0.1, 0.0), weight: 1.0 }).collect(), fixed_zone: None, mobile_zone: None, limits: [allowed; 2], share: 0.7, release: 3.0, hold: None, free: None, obstacles: vec![], open: None };
            let mut pose = DAffine3::from_rotation_translation(DQuat::from_rotation_y(0.7), DVec3::new(30.0, 5.0, 25.0));
            pose = job.points_only(&pose);
            let (n, ok) = job.seat(&mut pose, &mut vec![], &Progress::default()).unwrap();
            assert!(ok, "{n}");
            assert!(job.deepest(&pose) <= allowed + 0.05, "{} {}", allowed, job.deepest(&pose));
            assert!(pose.translation.truncate().length() < 0.25 && pose.translation.z.abs() < 0.3, "{:?}", pose.translation);
        }
    }

    #[test]
    fn a_neighbour_is_never_entered_and_an_angle_is_kept() {
        let low = sheet(true, 80, 0.5, |_, _| 0.0);
        let up = kernel::shapes::slab(DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z], DVec3::new(6.0, 6.0, 4.0));
        let up = kernel::topology::subdivide(&up, 0.5, |_| true);
        let (low, a) = (Arch::new(&low), Arch::new(&up));
        let points: Vec<DVec3> = up.verts.iter().map(|v| v.as_dvec3()).collect();
        let tilt = DMat3::from_rotation_y(0.05);
        // Pulled sideways into its neighbour by a spring.
        let mut job = Job { fixed: &low, fixed_pose: DAffine3::IDENTITY, mobile: &a, springs: vec![Spring { mobile: DVec3::ZERO, fixed: DVec3::new(4.0, 0.0, 2.0), weight: 1.0 }], fixed_zone: None, mobile_zone: None, limits: [0.0; 2], share: 0.5, release: 0.0, hold: Some((5000.0, tilt)), free: None, obstacles: vec![Obstacle { arch: &a, pose: DAffine3::from_translation(DVec3::new(8.0, 0.0, 2.0)), theirs: points.clone(), mine: points }], open: None };
        let mut pose = DAffine3::from_mat3_translation(tilt, DVec3::new(0.0, 0.0, 3.0));
        for _ in 0..3 { job.seat(&mut pose, &mut vec![], &Progress::default()).unwrap(); }
        assert!(pose.translation.x > 1.0 && pose.translation.x < 2.0 + SEG_NEIGHBOUR_OVERLAP + 0.15, "{:?}", pose.translation);
        assert!(turned(&pose.matrix3, &tilt).length().to_degrees() < 0.6);
        // Put inside it, it is first taken out.
        job.springs.clear();
        let mut inside = DAffine3::from_translation(DVec3::new(3.0, 0.0, 2.0));
        job.clear(&mut inside);
        assert!(inside.translation.x < 2.2, "{:?}", inside.translation);
        assert!(frames(&[DAffine3::IDENTITY, inside], true).len() > 5);
    }
}
