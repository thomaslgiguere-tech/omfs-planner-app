//! Nearest point among many.
use glam::Vec3;
use parry3d::bounding_volume::Aabb;
use parry3d::partitioning::{Bvh, BvhBuildStrategy, BvhLeafCost};

pub struct Cloud { points: Vec<Vec3>, bvh: Bvh }
struct Far(f32);
impl BvhLeafCost for Far { fn cost(&self) -> f32 { self.0 } }

impl Cloud {
    pub fn new(points: Vec<Vec3>) -> Self {
        let boxes: Vec<Aabb> = points.iter().map(|p| Aabb::new(*p, *p)).collect();
        Self { bvh: Bvh::from_leaves(BvhBuildStrategy::Binned, &boxes), points }
    }
    pub fn len(&self) -> usize { self.points.len() }
    pub fn is_empty(&self) -> bool { self.points.is_empty() }
    pub fn point(&self, i: u32) -> Vec3 { self.points[i as usize] }

    /// (number of the point, distance)
    pub fn nearest(&self, p: Vec3, max: f32) -> Option<(u32, f32)> {
        if self.points.is_empty() { return None; }
        self.bvh.find_best(max, |n, _| { let b = n.aabb(); (b.mins - p).max(p - b.maxs).max(Vec3::ZERO).length() }, |i, best| { let d = self.points[i as usize].distance(p); (d < best).then_some(Far(d)) }).map(|(i, d)| (i, d.0))
    }
    /// Infinite when there is no point at all.
    pub fn distance(&self, p: Vec3) -> f32 { self.nearest(p, f32::MAX).map_or(f32::INFINITY, |x| x.1) }

    pub fn within(&self, p: Vec3, r: f32) -> Vec<u32> {
        if self.points.is_empty() { return vec![]; }
        self.bvh.intersect_aabb(&Aabb::new(p - r, p + r)).filter(|i| self.points[*i as usize].distance(p) <= r).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_as_looking_at_each() {
        let p: Vec<Vec3> = (0..500).map(|i| { let t = i as f32; Vec3::new((t * 1.3).sin(), (t * 0.7).cos(), (t * 2.9).sin()) * 20.0 }).collect();
        let c = Cloud::new(p.clone());
        for k in 0..50 {
            let q = Vec3::new(k as f32 - 25.0, 3.0, -4.0);
            let best = p.iter().map(|x| x.distance(q)).fold(f32::MAX, f32::min);
            assert_eq!(c.distance(q), best);
            assert_eq!(c.within(q, 8.0).len(), p.iter().filter(|x| x.distance(q) <= 8.0).count());
        }
        assert!(c.nearest(Vec3::splat(500.0), 1.0).is_none() && Cloud::new(vec![]).distance(Vec3::ZERO) == f32::INFINITY);
    }
}
