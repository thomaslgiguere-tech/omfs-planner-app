//! View camera, with Blender's conventions (viewport lens 50 mm, sensor 36 mm, trackball orbit).
use kernel::glam::{Mat4, Quat, Vec2, Vec3, Vec4};

/// Extent of the longer side of the view, per unit of distance (Blender: 36 * 2 / 50).
const VIEW_EXTENT: f32 = 1.44;
const TRACKBALL_SIZE: f32 = 1.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub rot: Quat, // camera -> world; the camera looks along its -Z, +Y up
    pub center: Vec3,
    pub dist: f32,
    pub ortho: bool,
    /// Orthographic only because of an axis view (1, 3, 7): orbiting goes back to perspective.
    pub auto_ortho: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis { Front, Back, Right, Left, Top, Bottom }

impl Axis {
    /// Blender's view rotations. LPS: front = the patient's face, right view = from the patient's left.
    pub fn rotation(self) -> Quat {
        const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let q = |w, x, y, z| Quat::from_xyzw(x, y, z, w);
        match self {
            Axis::Front => q(H, H, 0.0, 0.0),
            Axis::Back => q(0.0, 0.0, H, H),
            Axis::Right => q(0.5, 0.5, 0.5, 0.5),
            Axis::Left => q(0.5, 0.5, -0.5, -0.5),
            Axis::Top => Quat::IDENTITY,
            Axis::Bottom => q(0.0, 1.0, 0.0, 0.0),
        }
    }
}

/// Point on Blender's virtual trackball under the mouse (pixels, y down).
fn trackball(p: Vec2, size: Vec2) -> Vec3 {
    let half = size.min_element() / 2.0;
    let d = Vec2::new(p.x - size.x / 2.0, size.y / 2.0 - p.y) / half;
    let (len, t) = (d.length(), TRACKBALL_SIZE * std::f32::consts::FRAC_1_SQRT_2);
    let z = if len < t { (TRACKBALL_SIZE * TRACKBALL_SIZE - len * len).sqrt() } else { t * t / len };
    d.extend(z)
}

impl Camera {
    pub fn new() -> Self {
        Self { rot: Axis::Front.rotation(), center: Vec3::ZERO, dist: 300.0, ortho: true, auto_ortho: false }
    }

    pub fn back(&self) -> Vec3 { self.rot * Vec3::Z }
    pub fn eye(&self) -> Vec3 { self.center + self.back() * self.dist }

    pub fn mm_per_pixel(&self, size: Vec2) -> f32 { VIEW_EXTENT * self.dist / size.max_element() }

    pub fn view(&self) -> Mat4 { Mat4::from_rotation_translation(self.rot, self.eye()).inverse() }

    /// `scene`: centre and radius of everything drawn, to fit the depth range.
    pub fn view_proj(&self, size: Vec2, scene: (Vec3, f32)) -> Mat4 {
        let depth = (self.eye() - scene.0).dot(self.back());
        let half = size * self.mm_per_pixel(size) / 2.0;
        let (near, far) = (depth - scene.1, depth + scene.1);
        let proj = if self.ortho {
            kernel::glam::camera::rh::proj::directx::orthographic(-half.x, half.x, -half.y, half.y, near, far.max(near + 1.0))
        } else {
            let near = near.max(self.dist * 0.01);
            let k = near / self.dist;
            kernel::glam::camera::rh::proj::directx::frustum(-half.x * k, half.x * k, -half.y * k, half.y * k, near, far.max(near * 2.0))
        };
        proj * self.view()
    }

    /// World ray under a pixel (origin, unit direction).
    pub fn ray(&self, p: Vec2, size: Vec2) -> (Vec3, Vec3) {
        let on_plane = self.at_center_depth(p, size);
        if self.ortho {
            (on_plane + self.back() * 2000.0, -self.back())
        } else {
            (self.eye(), (on_plane - self.eye()).normalize())
        }
    }

    /// The point under a pixel, on the plane facing the view through its centre.
    pub fn at_center_depth(&self, p: Vec2, size: Vec2) -> Vec3 {
        let d = Vec2::new(p.x - size.x / 2.0, size.y / 2.0 - p.y) * self.mm_per_pixel(size);
        self.center + self.rot * d.extend(0.0)
    }

    pub fn project(&self, w: Vec3, size: Vec2) -> Option<Vec2> {
        let v: Vec4 = self.view() * w.extend(1.0);
        if !self.ortho && v.z > -1e-3 { return None; }
        let k = if self.ortho { 1.0 } else { self.dist / -v.z } / self.mm_per_pixel(size);
        Some(Vec2::new(size.x / 2.0 + v.x * k, size.y / 2.0 - v.y * k))
    }

    /// Trackball orbit about the view centre, from a mouse position to another; `self` is the view at `from`.
    pub fn orbit(&self, from: Vec2, to: Vec2, size: Vec2) -> Self {
        let (a, b) = (trackball(from, size), trackball(to, size));
        let axis = a.cross(b);
        if axis.length_squared() < 1e-12 { return *self; }
        let angle = (b - a).length() / (2.0 * TRACKBALL_SIZE) * std::f32::consts::PI;
        self.turned(Quat::from_axis_angle(axis.normalize(), angle).inverse())
    }

    /// Rotation given in view axes, about the view centre.
    pub fn turned(&self, q: Quat) -> Self {
        let mut c = *self;
        c.rot = (self.rot * q).normalize();
        if c.auto_ortho { (c.ortho, c.auto_ortho) = (false, false); }
        c
    }

    pub fn panned(&self, delta: Vec2, size: Vec2) -> Self {
        let d = Vec2::new(-delta.x, delta.y) * self.mm_per_pixel(size);
        Self { center: self.center + self.rot * d.extend(0.0), ..*self }
    }

    pub fn zoomed(&self, factor: f32) -> Self {
        Self { dist: (self.dist / factor).clamp(1.0, 5000.0), ..*self }
    }

    pub fn axis(&self, axis: Axis) -> Self {
        let auto = self.auto_ortho || !self.ortho;
        Self { rot: axis.rotation(), ortho: true, auto_ortho: auto, ..*self }
    }

    pub fn framed(&self, scene: (Vec3, f32), size: Vec2) -> Self {
        let fit = size.max_element() / size.min_element();
        Self { center: scene.0, dist: scene.1 * 2.0 * fit / VIEW_EXTENT * 1.05, ..*self }
    }

    pub fn mix(a: &Self, b: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        if t >= 1.0 { return *b; }
        Self { rot: a.rot.slerp(b.rot, s), center: a.center.lerp(b.center, s), dist: a.dist + (b.dist - a.dist) * s, ..*b }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SIZE: Vec2 = Vec2::new(1400.0, 900.0);

    #[test]
    fn clinical_directions() {
        // From the front, the patient's left is on the right of the screen and up is up.
        let c = Camera::new();
        let o = c.project(Vec3::ZERO, SIZE).unwrap();
        assert!(c.project(Vec3::X * 10.0, SIZE).unwrap().x > o.x + 1.0);
        assert!(c.project(Vec3::Z * 10.0, SIZE).unwrap().y < o.y - 1.0);
        assert!((c.back() - Vec3::NEG_Y).length() < 1e-5); // the eye is anterior
        for (axis, eye) in [(Axis::Right, Vec3::X), (Axis::Left, Vec3::NEG_X), (Axis::Top, Vec3::Z), (Axis::Bottom, Vec3::NEG_Z), (Axis::Back, Vec3::Y)] {
            assert!((c.axis(axis).back() - eye).length() < 1e-5, "{axis:?}");
        }
    }

    #[test]
    fn ray_goes_through_the_projected_point() {
        for ortho in [true, false] {
            let c = Camera { ortho, center: Vec3::new(90.0, 80.0, 70.0), ..Camera::new() }
                .orbit(Vec2::new(700.0, 450.0), Vec2::new(910.0, 300.0), SIZE);
            let w = Vec3::new(100.0, 60.0, 95.0);
            let (o, d) = c.ray(c.project(w, SIZE).unwrap(), SIZE);
            assert!((w - o).cross(d).length() < 2e-3, "ortho {ortho}: {}", (w - o).cross(d).length());
        }
    }

    #[test]
    fn the_object_follows_the_hand() {
        let c = Camera { ortho: false, ..Camera::new() };
        let near = c.center + c.back() * 50.0; // a point facing the viewer
        let p = c.project(near, SIZE).unwrap();
        let q = c.orbit(Vec2::new(700.0, 450.0), Vec2::new(760.0, 420.0), SIZE).project(near, SIZE).unwrap();
        assert!(q.x > p.x && q.y < p.y);
        let q = c.panned(Vec2::new(30.0, 12.0), SIZE).project(c.center, SIZE).unwrap();
        assert!((q - (SIZE / 2.0 + Vec2::new(30.0, 12.0))).length() < 1e-2);
    }

    #[test]
    fn auto_perspective_like_blender() {
        let persp = Camera { ortho: false, ..Camera::new() };
        let turn = |c: Camera| c.orbit(Vec2::new(700.0, 450.0), Vec2::new(760.0, 420.0), SIZE);
        assert!(persp.axis(Axis::Right).ortho && !turn(persp.axis(Axis::Right)).ortho);
        assert!(turn(Camera::new().axis(Axis::Right)).ortho); // chosen orthographic stays so
    }
}
