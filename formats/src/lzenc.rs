//! Encoder for the level-pack LZ format (the inverse of crate::bze::lz_decode) with the parameters every PC pack uses
//! (byte 11: 12-bit distance, lengths 3..10 then 12, 14, .. 26). Greedy, hash chains over 3-byte prefixes.
//! Model-drafted from tools/ai_specs/lzenc_rs.md (local model); review fixes by Claude: advance by the encoded length
//! (not the match length), one token type, dead helpers removed.
use std::collections::HashMap;

const P: u8 = 11;
const MAXD: usize = 4095;
const MAXLEN: usize = 26;
const CHAIN: usize = 64;
/// representable lengths, index = the 4-bit length code
const LENS: [usize; 16] = [3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20, 22, 24, 26];
const NONE: usize = usize::MAX;

enum Tok { Lit(u8), Ref { dist: usize, code: u16 } }

struct Chains { head: HashMap<[u8; 3], usize>, prev: Vec<usize> }

impl Chains {
    fn insert(&mut self, d: &[u8], p: usize) {
        if p + 3 <= d.len() { self.prev[p] = self.head.insert([d[p], d[p + 1], d[p + 2]], p).unwrap_or(NONE); }
    }
}

pub fn lz_encode(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let mut ch = Chains { head: HashMap::new(), prev: vec![NONE; n] };
    let mut toks = Vec::new();
    let mut i = 0;
    while i < n {
        let (mut bl, mut bd) = (0, 0);
        if i + 3 <= n {
            let mut p = ch.head.get(&[data[i], data[i + 1], data[i + 2]]).copied().unwrap_or(NONE);
            let mut c = 0;
            while p != NONE && i - p <= MAXD && c < CHAIN {
                let m = MAXLEN.min(n - i);
                let l = (0..m).take_while(|&j| data[p + j] == data[i + j]).count();
                if l > bl { bl = l; bd = i - p; }
                if bl == MAXLEN { break; }
                p = ch.prev[p];
                c += 1;
            }
        }
        if bl >= 3 {
            let code = LENS.iter().rposition(|&l| l <= bl).unwrap();
            for q in i..i + LENS[code] { ch.insert(data, q); }
            toks.push(Tok::Ref { dist: bd, code: code as u16 });
            i += LENS[code];
        } else {
            toks.push(Tok::Lit(data[i]));
            ch.insert(data, i);
            i += 1;
        }
    }
    let cnt = toks.len().saturating_sub(1);
    let mut out = vec![P, (cnt >> 16) as u8, (cnt >> 8) as u8, cnt as u8];
    for grp in toks.chunks(8) {
        out.push(grp.iter().enumerate().fold(0u8, |f, (b, t)| if matches!(t, Tok::Lit(_)) { f | 1 << b } else { f }));
        for t in grp {
            match t {
                Tok::Lit(x) => out.push(*x),
                Tok::Ref { dist, code } => out.extend_from_slice(&(((*dist as u16) << 4) | code).to_be_bytes()),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bze::lz_decode;

    fn rt(d: &[u8]) -> Vec<u8> { let e = lz_encode(d); assert_eq!(lz_decode(&e).unwrap().0, d); e }

    #[test]
    fn round_trips() {
        rt(&[42]);
        assert!(rt(&[0u8; 1000]).len() < 100);
        rt(&(0..5000).map(|i| b"abcdefg"[i % 7]).collect::<Vec<u8>>());
        let mut x = 1u32;
        rt(&(0..10000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect::<Vec<u8>>());
    }
}
