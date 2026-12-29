// Boolean parity: the Manifold crate called from Rust, on the meshes written by preparer.py.
use manifold3d::Manifold;
use std::{fs, time::Instant};

fn vertices(path: String) -> Vec<f64> {
    fs::read(path).unwrap().chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64).collect()
}

fn triangles(path: String) -> Vec<u64> {
    fs::read(path).unwrap().chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as u64).collect()
}

fn main() {
    for (case, union) in [("vis", false), ("coupe", false), ("union", true), ("coplanaire", true), ("ouvert", false), ("gros", false)] {
        let load = |k: &str| Manifold::from_mesh_f64(&vertices(format!("{case}_{k}v.bin")), 3, &triangles(format!("{case}_{k}t.bin")));
        let start = Instant::now();
        let (a, b) = match (load("A"), load("B")) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => { println!("{case}: refused, {e:?}"); continue; }
        };
        let r = if union { &a + &b } else { &a - &b };
        let (v, n, t) = r.to_mesh_f64();
        println!("{case}: {} triangles, volume {:.4}, {:.3} s", r.num_tri(), r.volume(), start.elapsed().as_secs_f64());
        let out: Vec<u8> = v.chunks_exact(n).flat_map(|p| p[..3].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>()).collect();
        fs::write(format!("{case}_Rv.bin"), out).unwrap();
        fs::write(format!("{case}_Rt.bin"), t.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    }
}
