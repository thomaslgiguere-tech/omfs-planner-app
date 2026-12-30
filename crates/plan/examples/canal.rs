//! Where the canal of a segmentation is seen in the image, for a trial outside the window:
//! `canal <probabilities.nrrd> <scan.nrrd> [eye.txt case]`. Writes nothing else.
use kernel::canal::read;
use plan::seg;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut s = seg::read(&std::fs::read(&a[1]).unwrap()).unwrap();
    let scan = kernel::volume::read_nrrd(&std::fs::read(&a[2]).unwrap()).unwrap();
    let eye: Vec<String> = a.get(3).map(|f| std::fs::read_to_string(f).unwrap().lines().filter(|l| l.starts_with(&a[4])).map(|l| l.split(' ').nth(2).unwrap().to_string()).collect()).unwrap_or_default();
    let rule = plan::canal::rule();
    {
        for level in [50.0, 30.0, 70.0] {
            s.pieces[4].level = level;
            let (m, _) = s.drawn(4);
            let t = std::time::Instant::now();
            let r = read(&scan, &m, &rule, 0.5).unwrap();
            println!("{level} % : paroi demandée {:.3}, {:?} mm, {:.0} ms, autres faux canaux : {:.1} %", r.asked, r.length(), t.elapsed().as_secs_f64() * 1000.0, 100.0 * r.fooled(&scan, &rule, 0.5, [4.5, 5.5, 6.5]));
            let mut l: Vec<_> = r.lines.iter().zip(&r.seen).filter(|l| l.0.len() > 40).collect();
            l.sort_by(|a, b| a.0[a.0.len() / 2].at.x.total_cmp(&b.0[b.0.len() / 2].at.x));
            for (k, (l, s)) in l.iter().enumerate() {
                let t: String = s.iter().map(|x| if *x { '#' } else { '.' }).collect();
                let t2: String = if l[0].at.y < l[l.len() - 1].at.y { t } else { t.chars().rev().collect() };
                println!("     {t2}");
                // The eye's zones were along the surface: stretched to the same length.
                if level == 50.0 && let Some(e) = eye.get(k) { let z = e.len(); let yes: Vec<bool> = (0..z).map(|q| { let c = (0..l.len()).filter(|i| i * z / l.len() == q).map(|i| t2.as_bytes()[i] == b'#').collect::<Vec<_>>(); c.iter().filter(|x| **x).count() * 2 > c.len() }).collect();
                    let (ok, no) = e.bytes().zip(&yes).fold((0, 0), |a, (c, y)| match (c, y) { (b'V', true) | (b'I', false) => (a.0 + 1, a.1), (b'?', _) => a, _ => (a.0, a.1 + 1) });
                    println!("     zones nettes : {ok} d'accord, {no} non"); println!("oeil {}", (0..l.len()).map(|i| e.as_bytes()[i * e.len() / l.len()] as char).collect::<String>()); }
            }
        }
    }
}
