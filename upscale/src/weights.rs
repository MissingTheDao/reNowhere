//! ESRGAN (old layout) 4x weights from .safetensors, strict (advisor 2026-11-27). Local-model draft (spec/weights.md):
//! layer table kept; the JSON parser and load rewritten in review (Claude: the draft used serde_json, read offsets from
//! the file start instead of the data area and its overlap check was wrong).
use std::collections::HashMap;

#[derive(Debug)]
pub struct Conv { pub name: String, pub out_ch: usize, pub in_ch: usize, pub w: Vec<f32>, pub b: Vec<f32> }

#[derive(Debug)]
pub struct Model { pub convs: Vec<Conv> }

/// the JSON subset of a safetensors header
#[derive(Debug, Clone, PartialEq)]
enum J { Obj(Vec<(String, J)>), Arr(Vec<J>), Str(String), Num(u64) }

struct P<'a> { b: &'a [u8], i: usize }
impl P<'_> {
    fn ws(&mut self) { while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') { self.i += 1; } }
    fn eat(&mut self, c: u8) -> Result<(), String> { self.ws(); if self.b.get(self.i) == Some(&c) { self.i += 1; Ok(()) } else { Err(format!("header: '{}' expected at byte {}", c as char, self.i)) } }
    fn val(&mut self, depth: u32) -> Result<J, String> {
        if depth > 8 { return Err("header: nested too deep".into()); }
        self.ws();
        match self.b.get(self.i) {
            Some(b'{') => {
                self.i += 1; let mut v = Vec::new(); self.ws();
                if self.b.get(self.i) == Some(&b'}') { self.i += 1; return Ok(J::Obj(v)); }
                loop {
                    self.ws(); let k = match self.val(depth + 1)? { J::Str(k) => k, _ => return Err("header: key must be a string".into()) };
                    self.eat(b':')?; let x = self.val(depth + 1)?; v.push((k, x)); self.ws();
                    match self.b.get(self.i) { Some(b',') => self.i += 1, Some(b'}') => { self.i += 1; return Ok(J::Obj(v)); } _ => return Err(format!("header: ',' or '}}' expected at byte {}", self.i)) }
                }
            }
            Some(b'[') => {
                self.i += 1; let mut v = Vec::new(); self.ws();
                if self.b.get(self.i) == Some(&b']') { self.i += 1; return Ok(J::Arr(v)); }
                loop {
                    v.push(self.val(depth + 1)?); self.ws();
                    match self.b.get(self.i) { Some(b',') => self.i += 1, Some(b']') => { self.i += 1; return Ok(J::Arr(v)); } _ => return Err(format!("header: ',' or ']' expected at byte {}", self.i)) }
                }
            }
            Some(b'"') => {
                self.i += 1; let mut out = Vec::new();
                loop {
                    match self.b.get(self.i) {
                        None => return Err("header: unterminated string".into()),
                        Some(b'"') => { self.i += 1; break; }
                        Some(b'\\') => { match self.b.get(self.i + 1) { Some(&c @ (b'"' | b'\\' | b'/')) => out.push(c), _ => return Err("header: unsupported escape".into()) } self.i += 2; }
                        Some(&c) => { out.push(c); self.i += 1; }
                    }
                }
                String::from_utf8(out).map(J::Str).map_err(|_| "header: string not UTF-8".into())
            }
            Some(c) if c.is_ascii_digit() => {
                let st = self.i; while self.i < self.b.len() && self.b[self.i].is_ascii_digit() { self.i += 1; }
                std::str::from_utf8(&self.b[st..self.i]).ok().and_then(|t| t.parse().ok()).map(J::Num).ok_or_else(|| "header: bad number".into())
            }
            _ => Err(format!("header: unexpected byte at {}", self.i)),
        }
    }
}

struct Info { dtype: String, shape: Vec<usize>, off: (usize, usize) }

/// the layer table: (name, out, in) in network order
pub fn layer_table() -> Vec<(String, usize, usize)> {
    let mut table = Vec::new();
    table.push(("model.0".to_string(), 64, 3));
    for b in 0..23 {
        for r in 1..=3 {
            for c in 1..=5 {
                let name = format!("model.1.sub.{}.RDB{}.conv{}.0", b, r, c);
                let out = if c < 5 { 32 } else { 64 };
                let in_ch = 64 + 32 * (c - 1);
                table.push((name, out, in_ch));
            }
        }
    }
    table.push(("model.1.sub.23".to_string(), 64, 64));
    table.push(("model.3".to_string(), 64, 64));
    table.push(("model.6".to_string(), 64, 64));
    table.push(("model.8".to_string(), 64, 64));
    table.push(("model.10".to_string(), 3, 64));
    table
}

/// strict load (see spec/weights.md)
pub fn load(bytes: &[u8]) -> Result<Model, String> {
    let n = u64::from_le_bytes(bytes.get(0..8).ok_or("file too short")?.try_into().unwrap());
    if n > 1_048_576 { return Err("Header length too large".into()); }
    let n = n as usize;
    if n + 8 > bytes.len() { return Err("header length exceeds the file".into()); }
    let mut p = P { b: &bytes[8..8 + n], i: 0 };
    let J::Obj(top) = p.val(0)? else { return Err("header is not an object".into()) };
    p.ws(); if p.i != n { return Err("header: trailing bytes".into()); }
    let data = &bytes[8 + n..];
    let mut t: HashMap<String, Info> = HashMap::new();
    for (k, v) in top {
        if k == "__metadata__" { continue; }
        let J::Obj(f) = v else { return Err(format!("{k}: not an object")) };
        let get = |name: &str| f.iter().find(|(a, _)| a == name).map(|(_, b)| b.clone());
        let dtype = match get("dtype") { Some(J::Str(s)) => s, _ => return Err(format!("{k}: no dtype")) };
        let shape = match get("shape") { Some(J::Arr(a)) => a.iter().map(|x| if let J::Num(u) = x { Ok(*u as usize) } else { Err(format!("{k}: bad shape")) }).collect::<Result<Vec<_>, _>>()?, _ => return Err(format!("{k}: no shape")) };
        let off = match get("data_offsets") { Some(J::Arr(a)) if a.len() == 2 => match (&a[0], &a[1]) { (J::Num(x), J::Num(y)) => (*x as usize, *y as usize), _ => return Err(format!("{k}: bad data_offsets")) }, _ => return Err(format!("{k}: no data_offsets")) };
        if off.0 > off.1 || off.1 > data.len() { return Err(format!("{k}: data_offsets {:?} outside the data area ({} bytes)", off, data.len())); }
        if t.insert(k.clone(), Info { dtype, shape, off }).is_some() { return Err(format!("{k}: listed twice")); }
    }
    // no two byte ranges overlap
    let mut ranges: Vec<(usize, usize, &String)> = t.iter().map(|(k, i)| (i.off.0, i.off.1, k)).collect();
    ranges.sort();
    for w in ranges.windows(2) { if w[1].0 < w[0].1 { return Err(format!("{} overlaps {}", w[0].2, w[1].2)); } }
    let table = layer_table();
    let mut used = std::collections::HashSet::new();
    let mut take = |name: String, shape: Vec<usize>| -> Result<Vec<f32>, String> {
        let i = t.get(&name).ok_or_else(|| format!("{name}: missing"))?;
        if i.dtype != "F32" { return Err(format!("{name}: dtype F32 expected, found {}", i.dtype)); }
        if i.shape != shape { return Err(format!("{name}: shape {:?} expected, found {:?}", shape, i.shape)); }
        let count: usize = shape.iter().product();
        if i.off.1 - i.off.0 != count * 4 { return Err(format!("{name}: {} bytes expected, found {}", count * 4, i.off.1 - i.off.0)); }
        used.insert(name);
        Ok(data[i.off.0..i.off.1].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    };
    let mut convs = Vec::with_capacity(table.len());
    for (name, out_ch, in_ch) in &table {
        let w = take(format!("{name}.weight"), vec![*out_ch, *in_ch, 3, 3])?;
        let b = take(format!("{name}.bias"), vec![*out_ch])?;
        convs.push(Conv { name: name.clone(), out_ch: *out_ch, in_ch: *in_ch, w, b });
    }
    if let Some(extra) = t.keys().find(|k| !used.contains(*k)) { return Err(format!("{extra}: unexpected tensor")); }
    Ok(Model { convs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_layer_table() {
        let table = layer_table();
        assert_eq!(table.len(), 351);
        assert_eq!(table[0], ("model.0".to_string(), 64, 3));
        assert_eq!(table[350], ("model.10".to_string(), 3, 64));
    }

    #[test]
    fn test_load_wrong_shape() {
        let mut header = String::new();
        header.push('{');
        header.push_str("\"model.0.weight\": {\"dtype\": \"F32\", \"shape\": [64, 3, 3, 3], \"data_offsets\": [0, 108]},");
        header.push_str("\"model.0.bias\": {\"dtype\": \"F32\", \"shape\": [64], \"data_offsets\": [108, 132]}");
        header.push('}');
        let header_len = header.len() as u64;
        let mut data = Vec::new();
        data.extend_from_slice(&header_len.to_le_bytes());
        data.extend_from_slice(header.as_bytes());
        data.extend_from_slice(&[0; 132]); // Dummy data
        let result = load(&data);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("model.0.weight"));
    }

    #[test]
    fn test_header_length_too_large() {
        let header_len = 1_048_577_u64;
        let mut data = Vec::new();
        data.extend_from_slice(&header_len.to_le_bytes());
        let result = load(&data);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Header length too large"));
    }
}
