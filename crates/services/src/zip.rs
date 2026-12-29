//! Zip files, as much as the printing programs need: writing without compression, reading plain or deflated.
use std::io::Read;

pub fn write(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut list) = (vec![], vec![]);
    for (name, data) in files {
        let (at, n, crc) = (out.len() as u32, data.len() as u32, crc32fast::hash(data));
        // Version, flags, method, time, date (1 January 1980).
        let head: Vec<u8> = [20u16, 0, 0, 0, 33].iter().flat_map(|v| v.to_le_bytes()).chain([crc, n, n].iter().flat_map(|v| v.to_le_bytes())).chain((name.len() as u16).to_le_bytes()).chain([0, 0]).collect();
        out.extend(b"PK\x03\x04"); out.extend(&head); out.extend(name.as_bytes()); out.extend(data);
        list.extend(b"PK\x01\x02\x14\x00"); list.extend(&head); list.extend([0; 10]); list.extend(at.to_le_bytes()); list.extend(name.as_bytes());
    }
    let (at, size, n) = (out.len() as u32, list.len() as u32, files.len() as u16);
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0"); out.extend(n.to_le_bytes()); out.extend(n.to_le_bytes()); out.extend(size.to_le_bytes()); out.extend(at.to_le_bytes()); out.extend([0, 0]);
    out
}

pub struct Zip { data: Vec<u8>, pub files: Vec<(String, usize, usize, bool)> }
impl Zip {
    pub fn open(data: Vec<u8>) -> Result<Zip, String> { let files = list(&data).ok_or("archive illisible")?; Ok(Zip { data, files }) }
    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let f = self.files.iter().find(|f| f.0 == name).ok_or_else(|| format!("{name} absent de l'archive"))?;
        let raw = self.data.get(f.1..f.1 + f.2).ok_or("archive incomplète")?;
        if !f.3 { return Ok(raw.to_vec()); }
        let mut out = vec![];
        flate2::read::DeflateDecoder::new(raw).read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
}
/// (name, start, length, deflated)
fn list(b: &[u8]) -> Option<Vec<(String, usize, usize, bool)>> {
    let u16 = |p: usize| Some(u16::from_le_bytes(b.get(p..p + 2)?.try_into().ok()?) as usize);
    let u32 = |p: usize| Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?) as usize);
    let end = (b.len().saturating_sub(66000)..b.len().saturating_sub(21)).rev().find(|p| b[*p..].starts_with(b"PK\x05\x06"))?;
    let (n, mut p) = (u16(end + 10)?, u32(end + 16)?);
    let mut out = vec![];
    for _ in 0..n {
        if !b.get(p..)?.starts_with(b"PK\x01\x02") { return None; }
        let (method, size, name, extra, note, at) = (u16(p + 10)?, u32(p + 20)?, u16(p + 28)?, u16(p + 30)?, u16(p + 32)?, u32(p + 42)?);
        if method != 0 && method != 8 { return None; }
        out.push((String::from_utf8_lossy(b.get(p + 46..p + 46 + name)?).into_owned(), at + 30 + u16(at + 26)? + u16(at + 28)?, size, method == 8));
        p += 46 + name + extra + note;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn there_and_back() {
        let z = super::Zip::open(super::write(&[("a/b.txt", b"bonjour".to_vec()), ("c", vec![7; 1000])])).unwrap();
        assert_eq!(z.read("a/b.txt").unwrap(), b"bonjour");
        assert_eq!(z.read("c").unwrap(), vec![7; 1000]);
        assert!(z.read("d").is_err() && super::Zip::open(vec![1; 100]).is_err());
    }
}
