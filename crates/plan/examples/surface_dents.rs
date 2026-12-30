//! The teeth of a probability file as the application draws them: `surface_dents <file.nrrd> <out folder> <level %> <smoothing>`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut s = plan::seg::read(&std::fs::read(&a[1]).unwrap()).unwrap();
    for (k, name) in [(2, "upper"), (3, "lower")] {
        (s.pieces[k].level, s.pieces[k].smooth) = (a[3].parse().unwrap(), a[4].parse().unwrap());
        let (m, _) = s.drawn(k);
        std::fs::write(format!("{}/{name}_{}_{}.stl", a[2], a[3], a[4]), kernel::mesh::write_stl(&m)).unwrap();
    }
}
