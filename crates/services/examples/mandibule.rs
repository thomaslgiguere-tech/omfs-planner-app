//! The mandible of a case adjusted to its CBCT, without a window:
//!   mandibule <folder with the CBCT and the surfaces> <mandible out.stl> [HU]
use kernel::Progress;
use plan::case::{Case, Role};
use plan::{fit, seg};
use services::ai::{self, End, Work};
use std::time::Instant;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    let (mut c, p, t) = (Case::default(), Progress::default(), Instant::now());
    println!("{}", services::import::everything(vec![a[1].clone().into()])(&mut c, &p)?);
    let sent = fit::start(&c).ok_or("no mandible")?;
    let copy = c.clone();
    println!("read {:.1} s", t.elapsed().as_secs_f64());
    let voxels: ai::Voxels = Box::new(move || { let t = Instant::now(); let g = fit::given(&copy)?; println!("drawn {:.1} s, {} + {} MB", t.elapsed().as_secs_f64(), g.maps.len() >> 20, g.gray.len() >> 20); Ok((g.maps, Some(g.gray))) });
    let mut run = ai::start(Work::Mandible(a.get(3).and_then(|x| x.parse().ok())), None, true, Some(voxels))?;
    let (file, said) = loop { match run.poll() { Some(End::Ready(f, s)) => break (f, s), Some(End::Failed(e)) => return Err(e), None => std::thread::sleep(std::time::Duration::from_millis(100)) } };
    println!("{said}\ncomputed {:.1} s", t.elapsed().as_secs_f64());
    let new = seg::read(&std::fs::read(file).map_err(|e| e.to_string())?)?;
    let hu = plan::json::Json::parse(said.trim())?.get("seuil").num().unwrap_or(0.0);
    let t = Instant::now();
    println!("{}\nplaced {:.1} s", fit::take(&mut c, sent.clone(), &new, hu, &p)?, t.elapsed().as_secs_f64());
    let bone = fit::bone(&c).unwrap();
    println!("closed {}  triangles {} (before {})", kernel::repair::is_closed(&bone.mesh.tris), bone.mesh.tris.len(), sent.1.tris.len());
    std::fs::write(&a[2], kernel::mesh::write_stl(&bone.mesh)).map_err(|e| e.to_string())?;
    if c.of_role(Role::Bone).any(|o| o.name.contains("segment")) { println!("cut again"); }
    fit::back(&mut c, &p)?;
    println!("back: {}", fit::bone(&c).unwrap().mesh == sent.1);
    Ok(())
}
