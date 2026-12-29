//! Readable text form of the plan (JSON), and the two macros that give every plan structure its default values and
//! its text form. A field missing from an older file takes its default value.
use kernel::glam::{DAffine3, DMat3, DVec3, Vec3};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Json { #[default] Null, Bool(bool), Num(f64), Str(String), Arr(Vec<Json>), Obj(Vec<(String, Json)>) }

impl Json {
    pub fn get(&self, key: &str) -> &Json {
        match self { Json::Obj(l) => l.iter().find(|(k, _)| k == key).map_or(&Json::Null, |(_, v)| v), _ => &Json::Null }
    }
    pub fn text(&self) -> Option<&str> { if let Json::Str(s) = self { Some(s) } else { None } }
    pub fn num(&self) -> Option<f64> { if let Json::Num(n) = self { Some(*n) } else { None } }
    pub fn list(&self) -> &[Json] { if let Json::Arr(l) = self { l } else { &[] } }
    pub fn str(s: impl Into<String>) -> Json { Json::Str(s.into()) }
    pub fn obj<const N: usize>(l: [(&str, Json); N]) -> Json { Json::Obj(l.into_iter().map(|(k, v)| (k.into(), v)).collect()) }

    pub fn write(&self) -> String { let mut s = String::new(); self.put(&mut s, None); s }
    /// With line breaks, for people.
    pub fn pretty(&self) -> String { let mut s = String::new(); self.put(&mut s, Some(0)); s }

    fn put(&self, out: &mut String, depth: Option<usize>) {
        let line = |out: &mut String, d: Option<usize>| if let Some(d) = d { out.push('\n'); out.push_str(&" ".repeat(d)); };
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => if n.is_finite() { out.push_str(&format!("{n}")) } else { out.push_str("null") },
            Json::Str(s) => {
                out.push('"');
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"), '\n' => out.push_str("\\n"),
                        c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)), c => out.push(c),
                    }
                }
                out.push('"');
            }
            Json::Arr(l) => {
                let deep = depth.filter(|_| l.iter().any(|x| matches!(x, Json::Obj(_)))).map(|d| d + 1);
                out.push('[');
                for (i, x) in l.iter().enumerate() { if i > 0 { out.push(','); } line(out, deep); x.put(out, deep); }
                out.push(']');
            }
            Json::Obj(l) => {
                let deep = depth.map(|d| d + 1);
                out.push('{');
                for (i, (k, x)) in l.iter().enumerate() { if i > 0 { out.push(','); } line(out, deep); Json::str(k).put(out, None); out.push(':'); x.put(out, deep); }
                out.push('}');
            }
        }
    }

    pub fn parse(s: &str) -> Result<Json, String> {
        let mut p = Reader { b: s.as_bytes(), at: 0 };
        let j = p.value(0)?;
        p.space();
        if p.at == p.b.len() { Ok(j) } else { Err(format!("JSON : texte en trop à la position {}", p.at)) }
    }
}

struct Reader<'a> { b: &'a [u8], at: usize }
impl Reader<'_> {
    fn space(&mut self) { while self.b.get(self.at).is_some_and(|c| c.is_ascii_whitespace()) { self.at += 1; } }
    fn bad<T>(&self) -> Result<T, String> { Err(format!("JSON illisible à la position {}", self.at)) }
    fn eat(&mut self, c: u8) -> bool { self.space(); let ok = self.b.get(self.at) == Some(&c); if ok { self.at += 1; } ok }
    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 100 { return self.bad(); }
        self.space();
        for (w, v) in [("null", Json::Null), ("true", Json::Bool(true)), ("false", Json::Bool(false)), ("NaN", Json::Null)] {
            if self.b[self.at..].starts_with(w.as_bytes()) { self.at += w.len(); return Ok(v); }
        }
        match self.b.get(self.at) {
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'[') => {
                self.at += 1;
                let mut l = vec![];
                if self.eat(b']') { return Ok(Json::Arr(l)); }
                loop { l.push(self.value(depth + 1)?); if self.eat(b']') { return Ok(Json::Arr(l)); } if !self.eat(b',') { return self.bad(); } }
            }
            Some(b'{') => {
                self.at += 1;
                let mut l = vec![];
                if self.eat(b'}') { return Ok(Json::Obj(l)); }
                loop {
                    self.space();
                    let k = self.string()?;
                    if !self.eat(b':') { return self.bad(); }
                    l.push((k, self.value(depth + 1)?));
                    if self.eat(b'}') { return Ok(Json::Obj(l)); }
                    if !self.eat(b',') { return self.bad(); }
                }
            }
            _ => {
                let from = self.at;
                while self.b.get(self.at).is_some_and(|c| matches!(c, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) { self.at += 1; }
                std::str::from_utf8(&self.b[from..self.at]).unwrap().parse().map(Json::Num).or_else(|_| self.bad())
            }
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.at) != Some(&b'"') { return self.bad(); }
        self.at += 1;
        let mut out: Vec<u8> = vec![];
        loop {
            let Some(&c) = self.b.get(self.at) else { return self.bad() };
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(out).or_else(|_| self.bad()),
                b'\\' => {
                    let Some(&e) = self.b.get(self.at) else { return self.bad() };
                    self.at += 1;
                    match e {
                        b'n' => out.push(b'\n'), b't' => out.push(b'\t'), b'r' => out.push(b'\r'), b'b' => out.push(8), b'f' => out.push(12),
                        b'u' => {
                            let mut unit = || { let h = self.b.get(self.at..self.at + 4).and_then(|h| u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()); self.at += 4; h };
                            let Some(mut u) = unit() else { return self.bad() };
                            if (0xD800..0xDC00).contains(&u) && self.b.get(self.at..self.at + 2) == Some(b"\\u") {
                                self.at += 2;
                                let low = self.b.get(self.at..self.at + 4).and_then(|h| u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()).unwrap_or(0);
                                self.at += 4;
                                u = 0x10000 + ((u - 0xD800) << 10) + (low.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            out.extend(char::from_u32(u).unwrap_or('\u{FFFD}').to_string().bytes());
                        }
                        e => out.push(e),
                    }
                }
                c => out.push(c),
            }
        }
    }
}

/// What can be written in the plan and read back.
pub trait Data: Sized { fn save(&self) -> Json; fn load(j: &Json) -> Result<Self, String>; }

macro_rules! number { ($($t:ty),*) => { $(impl Data for $t {
    fn save(&self) -> Json { Json::Num(*self as f64) }
    fn load(j: &Json) -> Result<Self, String> { j.num().map(|n| n as $t).ok_or_else(|| "nombre attendu".into()) }
})* } }
number!(f64, f32, u32, u64, i32, usize);

impl Data for bool { fn save(&self) -> Json { Json::Bool(*self) } fn load(j: &Json) -> Result<Self, String> { if let Json::Bool(b) = j { Ok(*b) } else { Err("vrai ou faux attendu".into()) } } }
impl Data for String { fn save(&self) -> Json { Json::Str(self.clone()) } fn load(j: &Json) -> Result<Self, String> { j.text().map(Into::into).ok_or_else(|| "texte attendu".into()) } }
impl Data for Json { fn save(&self) -> Json { self.clone() } fn load(j: &Json) -> Result<Self, String> { Ok(j.clone()) } }
impl<T: Data> Data for Vec<T> { fn save(&self) -> Json { Json::Arr(self.iter().map(T::save).collect()) } fn load(j: &Json) -> Result<Self, String> { j.list().iter().map(T::load).collect() } }
impl<T: Data> Data for Option<T> { fn save(&self) -> Json { self.as_ref().map_or(Json::Null, T::save) } fn load(j: &Json) -> Result<Self, String> { if *j == Json::Null { Ok(None) } else { T::load(j).map(Some) } } }
impl<T: Data, const N: usize> Data for [T; N] {
    fn save(&self) -> Json { Json::Arr(self.iter().map(T::save).collect()) }
    fn load(j: &Json) -> Result<Self, String> { Vec::<T>::load(j)?.try_into().map_err(|_| format!("{N} valeurs attendues")) }
}
impl<A: Data, B: Data> Data for (A, B) { fn save(&self) -> Json { Json::Arr(vec![self.0.save(), self.1.save()]) } fn load(j: &Json) -> Result<Self, String> { match j.list() { [a, b] => Ok((A::load(a)?, B::load(b)?)), _ => Err("deux valeurs attendues".into()) } } }
impl<T: Data> Data for BTreeMap<String, T> {
    fn save(&self) -> Json { Json::Obj(self.iter().map(|(k, v)| (k.clone(), v.save())).collect()) }
    fn load(j: &Json) -> Result<Self, String> { if let Json::Obj(l) = j { l.iter().map(|(k, v)| Ok((k.clone(), T::load(v)?))).collect() } else { Err("liste nommée attendue".into()) } }
}
impl Data for DVec3 { fn save(&self) -> Json { self.to_array().save() } fn load(j: &Json) -> Result<Self, String> { <[f64; 3]>::load(j).map(Into::into) } }
impl Data for Vec3 { fn save(&self) -> Json { self.to_array().save() } fn load(j: &Json) -> Result<Self, String> { <[f32; 3]>::load(j).map(Into::into) } }
impl Data for DAffine3 {
    fn save(&self) -> Json { self.to_cols_array().save() }
    fn load(j: &Json) -> Result<Self, String> { <[f64; 12]>::load(j).map(|a| DAffine3 { matrix3: DMat3::from_cols_slice(&a[..9]), translation: DVec3::from_slice(&a[9..]) }) }
}

/// A plan structure: `name: type = default`.
#[macro_export]
macro_rules! record {
    ($(#[$m:meta])* pub struct $n:ident { $($(#[$fm:meta])* pub $f:ident: $t:ty = $d:expr),* $(,)? }) => {
        $(#[$m])* #[derive(Clone, Debug, PartialEq)]
        pub struct $n { $($(#[$fm])* pub $f: $t),* }
        impl Default for $n { fn default() -> Self { Self { $($f: $d),* } } }
        impl $crate::json::Data for $n {
            fn save(&self) -> $crate::json::Json { $crate::json::Json::Obj(vec![$((stringify!($f).to_string(), $crate::json::Data::save(&self.$f))),*]) }
            fn load(j: &$crate::json::Json) -> Result<Self, String> {
                #[allow(unused_mut)]
                let mut out = Self::default();
                $(if let $crate::json::Json::Obj(l) = j && let Some((_, v)) = l.iter().find(|(k, _)| k == stringify!($f)) {
                    out.$f = $crate::json::Data::load(v).map_err(|e| format!("{} : {e}", stringify!($f)))?;
                })*
                Ok(out)
            }
        }
    };
}

/// A list of choices: `Name = "label"`; the first is the default.
#[macro_export]
macro_rules! choices {
    ($(#[$m:meta])* pub enum $n:ident { $($v:ident = $l:expr),* $(,)? }) => {
        $(#[$m])* #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $n { $($v),* }
        impl $n {
            pub const ALL: &[$n] = &[$($n::$v),*];
            #[allow(dead_code)]
            pub fn label(self) -> &'static str { match self { $($n::$v => $l),* } }
            pub fn id(self) -> &'static str { match self { $($n::$v => stringify!($v)),* } }
        }
        impl Default for $n { fn default() -> Self { Self::ALL[0] } }
        impl $crate::json::Data for $n {
            fn save(&self) -> $crate::json::Json { $crate::json::Json::str(self.id()) }
            fn load(j: &$crate::json::Json) -> Result<Self, String> {
                Self::ALL.iter().copied().find(|c| j.text() == Some(c.id())).ok_or_else(|| format!("choix inconnu {} ({})", j.write(), Self::ALL.iter().map(|c| c.id()).collect::<Vec<_>>().join(", ")))
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    crate::choices! { pub enum Side { Right = "Droite", Left = "Gauche" } }
    crate::record! { pub struct Thing { pub name: String = "a".into(), pub size: f64 = 2.5, pub side: Side = Side::Left, pub at: Vec<DVec3> = vec![], pub who: Option<u32> = None } }

    #[test]
    fn written_and_read_back() {
        let t = Thing { name: "é \"x\"\n\\".into(), size: 0.1 + 0.2, at: vec![DVec3::new(1.0 / 3.0, -2.0, 1e-9)], who: Some(3), ..Default::default() };
        for s in [t.save().write(), t.save().pretty()] { assert_eq!(Thing::load(&Json::parse(&s).unwrap()).unwrap(), t); }
        assert_eq!(Thing::load(&Json::parse(r#"{"size": 1e1, "other": [1, {"a": null}]}"#).unwrap()).unwrap(), Thing { size: 10.0, ..Default::default() });
        assert!(Thing::load(&Json::parse(r#"{"side": "Up"}"#).unwrap()).unwrap_err().contains("Right, Left"));
        assert_eq!(Json::parse(r#""\u00e9\ud83d\ude00""#).unwrap().text(), Some("é😀"));
        for bad in ["{", "[1,]", "\"a", "1 2", "{\"a\" 1}", ""] { assert!(Json::parse(bad).is_err(), "{bad}"); }
    }
}
