//! « Remplacer une partie » against the figures the add-on gave in Blender 5.2.2 (essais/parite_swap). Synthetic shapes.
#[allow(dead_code)]
#[path = "../examples/parite_swap.rs"]
mod both;
use kernel::repair::is_closed;
use kernel::swap::{Rules, keep_side, replace};

#[test]
fn the_figures_of_the_add_on() {
    let (host, bust) = both::objects();
    let head = keep_side(&bust, &both::keep().inverse()).unwrap();
    assert!(is_closed(&head.tris) && (head.volume() / 3532.7964 - 1.0).abs() < 1e-4, "{}", head.volume());
    let to = both::plane().inverse();
    for ((name, neck, shape, cell, transition), volume) in both::CASES.into_iter().zip([16535.697, 14804.503, 16565.893]) {
        let r = replace(&host, &to, &head, &(to * both::place()), &Rules { transition, neck, shape, softness: 1.0, cell }, &Default::default()).unwrap();
        assert_eq!((r.kept, r.replaced, r.open), (4312, 1268, 0), "{name}");
        assert!((r.mesh.volume() / volume - 1.0).abs() < 1e-3 && r.notes.is_empty(), "{name} {}", r.mesh.volume());
    }
}
