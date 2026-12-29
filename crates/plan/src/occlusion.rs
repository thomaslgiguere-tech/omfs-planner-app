//! Seating of the occlusion.
use crate::case::{Case, Id, Shape};
use crate::record;
use kernel::glam::DAffine3;

record! { pub struct Record { pub lower: DAffine3 = DAffine3::IDENTITY, pub segments: Vec<DAffine3> = vec![] } }
record! {
    pub struct Occlusion {
        pub upper: Option<Id> = None,
        pub lower: Option<Id> = None,
        pub record: Option<Record> = None,
    }
}
impl Occlusion { pub fn shapes(&self) -> Vec<&Shape> { vec![] } }
pub fn place_segments(_case: &mut Case) {}
