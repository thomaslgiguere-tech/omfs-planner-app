//! Moving an object: handles, or G / R with X Y Z, typed numbers, Shift (precise), Ctrl (steps).
use crate::camera::Camera;
use kernel::glam::{DAffine3, Quat, Vec2, Vec3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grabbed { Object(u32), /** A line drawn across an object. */ Limit(bool) }

#[derive(Clone, Copy, PartialEq, Debug)]
/// `Swing`: the bone is held at this point and follows the hand by turning about the pivot, in every direction, never sliding.
pub enum Kind { Move(Option<Vec3>), Turn(Option<Vec3>), Swing(Vec3), Size(Option<Vec3>) }

pub struct Grab {
    /// Who follows the hand.
    pub what: Grabbed,
    pub start: DAffine3,
    pub pivot: Vec3,
    pub kind: Kind,
    pub typed: String,
    /// Started from the keyboard: a click ends it (a handle ends when the button is released).
    pub modal: bool,
    from: Vec2,
    at: Vec2, // where the mouse would be without the Shift slowdown
    last: Vec2,
    angle: f32,
}

fn on_axis(cam: &Camera, size: Vec2, p: Vec2, pivot: Vec3, axis: Vec3) -> f32 {
    let (o, d) = cam.ray(p, size);
    let (b, w) = (axis.dot(d), o - pivot);
    let k = 1.0 - b * b;
    if k < 4e-3 { return 0.0; } // axis seen end-on: no reading possible
    (axis.dot(w) - b * d.dot(w)) / k
}

fn on_facing_plane(cam: &Camera, size: Vec2, p: Vec2, pivot: Vec3) -> Vec3 {
    let (o, d) = cam.ray(p, size);
    o + d * ((pivot - o).dot(cam.back()) / d.dot(cam.back()))
}

impl Grab {
    pub fn object(&self) -> Option<u32> { match self.what { Grabbed::Object(id) => Some(id), Grabbed::Limit(_) => None } }
    pub fn new(what: Grabbed, start: DAffine3, pivot: Vec3, kind: Kind, modal: bool, p: Vec2) -> Self {
        Self { what, start, pivot, kind, typed: String::new(), modal, from: p, at: p, last: p, angle: 0.0 }
    }

    /// Another axis or gesture: start again from the original pose, at the present mouse position.
    pub fn restart(&mut self, kind: Kind) {
        let kind = if self.kind == kind { match kind { Kind::Move(_) => Kind::Move(None), Kind::Turn(_) => Kind::Turn(None), Kind::Size(_) => Kind::Size(None), k => k } } else { kind };
        (self.kind, self.from, self.at, self.angle) = (kind, self.last, self.last, 0.0);
        self.typed.clear();
    }

    pub fn drag(&mut self, cam: &Camera, size: Vec2, p: Vec2, precise: bool) {
        let k = if precise { 0.1 } else { 1.0 };
        self.at += (p - self.last) * k;
        if let (Kind::Turn(axis), Some(c)) = (self.kind, cam.project(self.pivot, size)) {
            let axis = axis.unwrap_or(cam.back());
            let facing = axis.dot(cam.back());
            if facing.abs() > 0.2 {
                let (a, b) = (self.last - c, p - c);
                if a.length() > 2.0 && b.length() > 2.0 { self.angle += a.perp_dot(b).atan2(a.dot(b)) * -facing.signum() * k; }
            } else {
                // Ring seen edge-on: follow the mouse along the visible edge.
                let v = cam.view().transform_vector3(axis);
                let along = Vec2::new(-v.y, -v.x).normalize_or_zero();
                self.angle += (p - self.last).dot(along) / 90.0 * k;
            }
        }
        self.last = p;
    }

    pub fn number(&self) -> Option<f32> { self.typed.replace(',', ".").parse().ok() }

    /// How many times bigger: the distance of the mouse to the middle of the object, now and at the start.
    pub fn factor(&self, cam: &Camera, size: Vec2, steps: bool) -> f32 {
        if let Some(n) = self.number() { return if n.abs() < 0.01 { 1.0 } else { n.abs() }; }
        let Some(c) = cam.project(self.pivot, size) else { return 1.0 };
        let f = self.at.distance(c) / self.from.distance(c).max(8.0);
        (if steps { (f * 10.0).round() / 10.0 } else { f }).clamp(0.05, 20.0)
    }

    /// (rotation, translation) from the starting pose.
    pub fn movement(&self, cam: &Camera, size: Vec2, steps: bool) -> (Quat, Vec3) {
        let snap = |v: f32, s: f32| if steps { (v / s).round() * s } else { v };
        match self.kind {
            Kind::Size(_) => (Quat::IDENTITY, Vec3::ZERO),
            Kind::Move(Some(a)) => {
                let d = self.number().unwrap_or_else(|| snap(on_axis(cam, size, self.at, self.pivot, a) - on_axis(cam, size, self.from, self.pivot, a), 1.0));
                (Quat::IDENTITY, a * d)
            }
            Kind::Move(None) => {
                let d = on_facing_plane(cam, size, self.at, self.pivot) - on_facing_plane(cam, size, self.from, self.pivot);
                let d = match self.number() { Some(n) => Vec3::X * n, None => Vec3::new(snap(d.x, 1.0), snap(d.y, 1.0), snap(d.z, 1.0)) };
                (Quat::IDENTITY, d)
            }
            Kind::Swing(hold) => {
                let to = hold + on_facing_plane(cam, size, self.at, hold) - on_facing_plane(cam, size, self.from, hold) - self.pivot;
                let from = hold - self.pivot;
                if from.length() < 1.0 || to.length() < 1.0 { return (Quat::IDENTITY, Vec3::ZERO); }
                let (axis, angle) = Quat::from_rotation_arc(from.normalize(), to.normalize()).to_axis_angle();
                (Quat::from_axis_angle(axis, snap(angle.to_degrees(), 5.0).to_radians()), Vec3::ZERO)
            }
            Kind::Turn(a) => {
                let degrees = self.number().unwrap_or_else(|| snap(self.angle.to_degrees(), 5.0));
                (Quat::from_axis_angle(a.unwrap_or(cam.back()), degrees.to_radians()), Vec3::ZERO)
            }
        }
    }
}

/// Clinical words for a displacement (LPS mm).
pub fn words(d: Vec3) -> String {
    let w = |v: f32, plus, minus| if v.abs() < 0.05 { None } else { Some(format!("{:.1} mm {}", v.abs(), if v > 0.0 { plus } else { minus })) };
    let all: Vec<_> = [w(-d.y, "avant", "arrière"), w(d.z, "haut", "bas"), w(d.x, "gauche", "droite")].into_iter().flatten().collect();
    if all.is_empty() { "0 mm".into() } else { all.join(", ").replace('.', ",") }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SIZE: Vec2 = Vec2::new(1400.0, 900.0);

    fn setup(ortho: bool) -> (Camera, Vec3) {
        let pivot = Vec3::new(95.0, 70.0, 60.0);
        let cam = Camera { ortho, center: Vec3::new(90.0, 80.0, 75.0), ..Camera::new() }.orbit(SIZE / 2.0, Vec2::new(820.0, 380.0), SIZE);
        (cam, pivot)
    }

    #[test]
    fn the_object_stays_under_the_mouse() {
        for ortho in [true, false] {
            let (cam, pivot) = setup(ortho);
            let from = cam.project(pivot, SIZE).unwrap();
            for (kind, goal) in [(Kind::Move(None), None), (Kind::Move(Some(Vec3::Z)), Some(pivot + Vec3::Z * 12.0)), (Kind::Move(Some(Vec3::X)), Some(pivot - Vec3::X * 7.0))] {
                let to = goal.map_or(from + Vec2::new(60.0, -35.0), |g| cam.project(g, SIZE).unwrap());
                let mut g = Grab::new(Grabbed::Object(0), DAffine3::IDENTITY, pivot, kind, true, from);
                g.drag(&cam, SIZE, (from + to) / 2.0, false);
                g.drag(&cam, SIZE, to, false);
                let t = g.movement(&cam, SIZE, false).1;
                assert!((cam.project(pivot + t, SIZE).unwrap() - to).length() < 0.1, "{kind:?} {ortho}");
                if let Some(goal) = goal { assert!((pivot + t - goal).length() < 0.02); }
            }
        }
    }

    #[test]
    fn turning_follows_the_mouse() {
        let (cam, pivot) = setup(false);
        let c = cam.project(pivot, SIZE).unwrap();
        for axis in [None, Some(cam.back()), Some(-cam.back())] {
            let mut g = Grab::new(Grabbed::Object(0), DAffine3::IDENTITY, pivot, Kind::Turn(axis), true, c + Vec2::X * 100.0);
            for k in 1..=90 { let a = (k as f32).to_radians(); g.drag(&cam, SIZE, c + Vec2::new(a.cos(), -a.sin()) * 100.0, false); }
            let right = cam.rot * Vec3::X;
            let up = cam.rot * Vec3::Y;
            assert!((g.movement(&cam, SIZE, false).0 * right - up).length() < 1e-3, "{axis:?}");
        }
    }

    #[test]
    fn a_held_bone_turns_about_its_condyle_only() {
        for ortho in [true, false] {
            let (cam, pivot) = setup(ortho);
            let (right, up) = (cam.rot * Vec3::X, cam.rot * Vec3::Y);
            let hold = pivot + right * 60.0;
            let from = cam.project(hold, SIZE).unwrap();
            // Along its own circle the held point stays under the mouse; both directions of the screen turn it.
            for goal in [pivot + (right * 0.9 + up * 0.19f32.sqrt()) * 60.0, pivot + (right * 0.98 - up * (1.0 - 0.98f32 * 0.98).sqrt()) * 60.0] {
                let to = cam.project(goal, SIZE).unwrap();
                let mut g = Grab::new(Grabbed::Object(0), DAffine3::IDENTITY, pivot, Kind::Swing(hold), false, from);
                g.drag(&cam, SIZE, to, false);
                let (q, t) = g.movement(&cam, SIZE, false);
                assert_eq!(t, Vec3::ZERO);
                assert!((cam.project(pivot + q * (hold - pivot), SIZE).unwrap() - to).length() < 0.2, "{ortho}");
            }
            // Held in front of its condyle, it goes up and sideways at once.
            let hold = pivot + cam.back() * 60.0;
            let from = cam.project(hold, SIZE).unwrap();
            let mut g = Grab::new(Grabbed::Object(0), DAffine3::IDENTITY, pivot, Kind::Swing(hold), false, from);
            g.drag(&cam, SIZE, from + Vec2::new(40.0, -30.0), false);
            let (q, t) = g.movement(&cam, SIZE, false);
            let p = q * (hold - pivot);
            assert!(t == Vec3::ZERO && p.dot(right) > 1.0 && p.dot(up) > 1.0 && (p.length() - 60.0).abs() < 1e-3);
        }
    }

    #[test]
    fn typed_steps_and_precise() {
        let (cam, pivot) = setup(true);
        let from = cam.project(pivot, SIZE).unwrap();
        let mut g = Grab::new(Grabbed::Object(0), DAffine3::IDENTITY, pivot, Kind::Move(Some(Vec3::Z)), true, from);
        g.drag(&cam, SIZE, cam.project(pivot + Vec3::Z * 7.3, SIZE).unwrap(), false);
        assert_eq!(g.movement(&cam, SIZE, true).1, Vec3::Z * 7.0);
        g.typed = "-2,5".into();
        assert_eq!(g.movement(&cam, SIZE, false).1, Vec3::Z * -2.5);
        g.restart(Kind::Move(Some(Vec3::X)));
        g.drag(&cam, SIZE, g.last + (cam.project(pivot + Vec3::X * 10.0, SIZE).unwrap() - from), true);
        assert!((g.movement(&cam, SIZE, false).1 - Vec3::X).length() < 0.02);
    }

    #[test]
    fn clinical_words() {
        assert_eq!(words(Vec3::new(3.0, -6.0, -2.0)), "6,0 mm avant, 2,0 mm bas, 3,0 mm gauche");
    }
}
