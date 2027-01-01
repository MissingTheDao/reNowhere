//! Copy-on-write paged byte buffer for Mem's regions (HFR speed, Advisor 2026-11-24): cloning a Mem copies page
//! pointers, a write copies only the page it touches. Drafted by the local model from a spec, reviewed by Claude
//! (write_to length, boundary test). Same contents and indexing as the Vec<u8> it replaces.
use std::sync::Arc;

pub const PAGE: usize = 4096;
/// diagnostics: copy-on-write page copies so far (shared page written)
pub static COW_COPIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// test aid: the same count for this thread only (COW_COPIES is shared by every test running in parallel)
#[cfg(test)]
thread_local! { pub(crate) static COW_THREAD: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }

#[derive(Default)]
pub struct Pages {
    len: usize,
    pages: Vec<Arc<[u8; PAGE]>>,
    /// per page: this Pages holds the only reference (set after the copy-on-write copy, cleared on every clone), so a
    /// write needs no Arc::make_mut uniqueness check (2026-11-27: those atomics were 74 % of a level load, item 9)
    owned: Vec<std::cell::Cell<bool>>,
}

impl Clone for Pages {
    fn clone(&self) -> Pages {
        for f in &self.owned { f.set(false); }   // both now share every page
        Pages { len: self.len, pages: self.pages.clone(), owned: (0..self.pages.len()).map(|_| std::cell::Cell::new(false)).collect() }
    }
}

impl Pages {
    pub fn zeroed(len: usize) -> Pages {
        let zero_page = Arc::new([0u8; PAGE]);
        let page_count = if len == 0 { 0 } else { (len + PAGE - 1) / PAGE };
        let pages = vec![zero_page; page_count];
        Pages { len, pages, owned: Vec::new() }
    }

    pub fn from_vec(v: Vec<u8>) -> Pages {
        let len = v.len();
        if len == 0 {
            return Pages::default();
        }
        let mut pages = Vec::new();
        let page_count = (len + PAGE - 1) / PAGE;
        
        for i in 0..page_count {
            let start = i * PAGE;
            let end = (i + 1) * PAGE;
            let mut page = [0u8; PAGE];
            let slice = &v[start..end.min(len)];
            page[..slice.len()].copy_from_slice(slice);
            pages.push(Arc::new(page));
        }
        
        Pages { len, pages, owned: Vec::new() }
    }

    /// the page for writing: copied first while shared (copy-on-write), then written in place
    #[inline]
    fn page_mut(&mut self, i: usize) -> &mut [u8; PAGE] {
        if self.owned.len() != self.pages.len() { self.owned.resize_with(self.pages.len(), || std::cell::Cell::new(false)); }
        if self.owned[i].get() {
            // SAFETY: owned[i] is set only after Arc::make_mut made this Arc unique, and every clone clears it on both sides;
            // no Weak references are ever made; &mut self excludes other borrows of this Pages
            unsafe { &mut *(Arc::as_ptr(&self.pages[i]) as *mut [u8; PAGE]) }
        } else {
            self.owned[i].set(true);
            if Arc::strong_count(&self.pages[i]) > 1 { COW_COPIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed); #[cfg(test)] COW_THREAD.with(|c| c.set(c.get() + 1)); }
            Arc::make_mut(&mut self.pages[i])
        }
    }

    /// the bytes from..to are 0 again, and the whole pages among them give their memory back (they share one page of zeros)
    pub fn forget(&mut self, from: usize, to: usize) {
        let to = to.min(self.len);
        if from >= to { return; }
        let (a, b) = (from.div_ceil(PAGE), to / PAGE);
        let zero = |s: &mut Self, x: usize, y: usize| if x < y { s.write(x, &vec![0; y - x]) };
        if a >= b { return zero(self, from, to); }
        zero(self, from, a * PAGE);
        zero(self, b * PAGE, to);
        let none = Arc::new([0u8; PAGE]);
        for i in a..b {
            self.pages[i] = none.clone();
            if let Some(o) = self.owned.get(i) { o.set(false); }
        }
    }

    /// page `i`'s bytes (the Mem fast path, MEMFAST; perf04 2026-12-18): the caller found `i` through Mem's page table
    #[inline(always)]
    pub(crate) fn page_bytes(&self, i: usize) -> &[u8; PAGE] { &self.pages[i] }
    /// page `i`'s bytes for writing, through the copy-on-write rule of page_mut (the Mem fast path)
    #[inline(always)]
    pub(crate) fn page_bytes_mut(&mut self, i: usize) -> &mut [u8; PAGE] { self.page_mut(i) }
    /// parity diagnostic (FINDINGS.md P1): (len, page count, page vector address)
    pub fn header(&self) -> (usize, usize, usize) { (self.len, self.pages.len(), self.pages.as_ptr() as usize) }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn get(&self, i: usize) -> u8 {
        if i >= self.len {
            // FINDINGS.md P1: the length read again, and the header, for a transient change (panic path only)
            let l2 = unsafe { std::ptr::read_volatile(&self.len) };
            panic!("index out of bounds: {} >= {} (P1: len reread {:#x}, pages {} at {:p}, thread {:?})", i, self.len, l2, self.pages.len(), self.pages.as_ptr(), std::thread::current().name());
        }
        let page_index = i / PAGE;
        let offset = i % PAGE;
        self.pages[page_index][offset]
    }

    #[inline]
    pub fn set(&mut self, i: usize, v: u8) {
        if i >= self.len {
            panic!("index out of bounds: {} >= {}", i, self.len);
        }
        let page_index = i / PAGE;
        let offset = i % PAGE;
        self.page_mut(page_index)[offset] = v;
    }

    #[inline]
    pub fn read<const N: usize>(&self, off: usize) -> [u8; N] {
        if off + N > self.len {
            panic!("read out of bounds: {} + {} > {}", off, N, self.len);
        }
        if N <= PAGE && off % PAGE + N <= PAGE {
            // Fast path: all bytes are in one page
            let page_index = off / PAGE;
            let offset = off % PAGE;
            let mut result = [0u8; N];
            result.copy_from_slice(&self.pages[page_index][offset..offset + N]);
            result
        } else {
            // Slow path: read byte by byte
            let mut result = [0u8; N];
            for i in 0..N {
                result[i] = self.get(off + i);
            }
            result
        }
    }

    #[inline]
    pub fn write(&mut self, off: usize, bytes: &[u8]) {
        if off + bytes.len() > self.len {
            panic!("write out of bounds: {} + {} > {}", off, bytes.len(), self.len);
        }
        if bytes.len() <= PAGE && off % PAGE + bytes.len() <= PAGE {
            // Fast path: all bytes fit in one page
            let page_index = off / PAGE;
            let offset = off % PAGE;
            self.page_mut(page_index)[offset..offset + bytes.len()].copy_from_slice(bytes);
        } else {
            // Slow path: write byte by byte
            for (i, &byte) in bytes.iter().enumerate() {
                self.set(off + i, byte);
            }
        }
    }

    /// the bytes in order (as a slice's iter)
    pub fn iter(&self) -> impl Iterator<Item = &u8> + '_ { self.pages.iter().flat_map(|p| p.iter()).take(self.len) }

    pub fn to_vec(&self) -> Vec<u8> {
        let mut result = Vec::with_capacity(self.len);
        for page in &self.pages {
            if result.len() + PAGE <= self.len {
                result.extend_from_slice(&page[..]);
            } else {
                let remaining = self.len - result.len();
                result.extend_from_slice(&page[..remaining]);
            }
        }
        result
    }

    pub fn write_to(&self, out: &mut Vec<u8>) {
        // review fix (Claude): the draft measured the remaining length from the output buffer's offset
        let mut left = self.len;
        for page in &self.pages {
            let n = PAGE.min(left);
            out.extend_from_slice(&page[..n]);
            left -= n;
        }
    }
}

impl From<Vec<u8>> for Pages {
    fn from(v: Vec<u8>) -> Self {
        Pages::from_vec(v)
    }
}

impl std::ops::Index<usize> for Pages {
    type Output = u8;

    fn index(&self, i: usize) -> &Self::Output {
        if i >= self.len {
            panic!("index out of bounds: {} >= {}", i, self.len);
        }
        let page_index = i / PAGE;
        let offset = i % PAGE;
        &self.pages[page_index][offset]
    }
}

impl PartialEq for Pages {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        if self.pages.is_empty() {
            return true;
        }
        let mut self_iter = self.pages.iter();
        let mut other_iter = other.pages.iter();
        
        while let (Some(self_page), Some(other_page)) = (self_iter.next(), other_iter.next()) {
            if Arc::ptr_eq(self_page, other_page) {
                continue; // Same page, skip comparison
            }
            if self_page.as_ref() != other_page.as_ref() {
                return false;
            }
        }
        true
    }
}

impl std::fmt::Debug for Pages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pages").field("len", &self.len).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forget_gives_whole_pages_back() {
        for (from, to) in [(100, 200), (0, 5 * PAGE), (100, 3 * PAGE + 7), (PAGE, 2 * PAGE), (PAGE - 1, PAGE + 1), (4 * PAGE + 5, 9 * PAGE), (7, 7)] {
            let mut p = Pages::from_vec((0..5 * PAGE + 50).map(|i| (i % 251 + 1) as u8).collect());
            p.set(2 * PAGE, 9);
            let (before, seen) = (p.to_vec(), p.clone());
            p.forget(from, to);
            let want: Vec<u8> = before.iter().enumerate().map(|(i, &b)| if (from..to).contains(&i) { 0 } else { b }).collect();
            assert_eq!(p.to_vec(), want, "{from}..{to}");
            assert_eq!(seen.to_vec(), before, "an earlier copy keeps its bytes");
            // written again: only that page is its own
            p.set(PAGE + 3, 77);
            assert_eq!((p.get(PAGE + 3), p.get(2 * PAGE + 3)), (77, want[2 * PAGE + 3]));
        }
        let mut p = Pages::from_vec(vec![1; 8 * PAGE]);
        p.forget(0, 8 * PAGE);
        assert!(Arc::ptr_eq(&p.pages[0], &p.pages[7]), "one page of zeros for all");
    }

    #[test]
    fn test_zeroed() {
        let pages = Pages::zeroed(4096);
        assert_eq!(pages.len(), 4096);
        assert_eq!(pages.get(0), 0);
        assert_eq!(pages.get(4095), 0);
    }

    #[test]
    fn test_set_get() {
        let mut pages = Pages::zeroed(4096);
        pages.set(0, 42);
        assert_eq!(pages.get(0), 42);
        pages.set(4095, 255);
        assert_eq!(pages.get(4095), 255);
    }

    #[test]
    fn test_read_write_across_boundary() {
        let mut pages = Pages::zeroed(2 * PAGE);   // review fix (Claude): two pages, so PAGE - 2 + 4 is in bounds
        let result = pages.read::<4>(4094);
        assert_eq!(result, [0, 0, 0, 0]);
        pages.write(4094, &[1, 2, 3, 4]);
        let result = pages.read::<4>(4094);
        assert_eq!(result, [1, 2, 3, 4]);
    }

    #[test]
    fn test_owned_flags_survive_clones() {
        // written (owned), cloned, both written again: each keeps its own bytes; a clone of a clone too
        let mut a = Pages::zeroed(3 * PAGE);
        a.set(5, 1); a.set(5, 2);
        let mut b = a.clone();
        a.set(5, 3); b.set(5, 4);
        let c = b.clone();
        b.set(5, 5);
        assert_eq!((a.get(5), b.get(5), c.get(5)), (3, 5, 4));
        a.write(PAGE - 2, &[7, 8, 9, 10]);
        assert_eq!((a.get(PAGE - 1), a.get(PAGE), b.get(PAGE - 1)), (8, 9, 0));
    }

    #[test]
    fn test_clone_cow() {
        let mut pages = Pages::zeroed(4096);
        pages.set(0, 42);
        let pages2 = pages.clone();
        pages.set(0, 255);
        assert_eq!(pages.get(0), 255);
        assert_eq!(pages2.get(0), 42);
    }

    #[test]
    fn test_to_vec_from_vec_roundtrip() {
        let original = vec![1, 2, 3, 4, 5];
        let pages = Pages::from_vec(original.clone());
        let result = pages.to_vec();
        assert_eq!(original, result);
    }

    #[test]
    fn test_partial_eq() {
        let pages1 = Pages::zeroed(4096);
        let pages2 = Pages::zeroed(4096);
        assert_eq!(pages1, pages2);
        
        let mut pages3 = Pages::zeroed(4096);
        pages3.set(0, 1);
        assert_ne!(pages1, pages3);
    }

    #[test]
    fn cow_model_fuzz() {
        // random clone / write / drop / replace sequences over several Pages against plain Vec<u8> models; the fast path's
        // copy-on-write must keep every copy's bytes (a write reaching a shared page would change another copy)
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
        let len = 5 * PAGE + 123;
        let mut ps: Vec<Pages> = vec![Pages::zeroed(len)];
        let mut ms: Vec<Vec<u8>> = vec![vec![0u8; len]];
        for step in 0..200_000 {
            let k = rnd(ps.len());
            match rnd(10) {
                0 if ps.len() < 8 => { let c = ps[k].clone(); ps.push(c); ms.push(ms[k].clone()); }
                1 if ps.len() > 1 => { ps.swap_remove(k); ms.swap_remove(k); }
                2 => { let mut c = ps[k].clone(); let off = rnd(len); c.set(off, 7); ps[k] = c; ms[k][off] = 7; }
                3 => { let off = rnd(len - 8); let b = [rnd(256) as u8; 8]; ps[k].write(off, &b); ms[k][off..off + 8].copy_from_slice(&b); }
                _ => { let off = rnd(len); let v = rnd(256) as u8; ps[k].set(off, v); ms[k][off] = v; }
            }
            if step % 997 == 0 { for (p, m) in ps.iter().zip(&ms) { assert_eq!(&p.to_vec(), m, "step {step}"); } }
        }
        for (p, m) in ps.iter().zip(&ms) { assert_eq!(&p.to_vec(), m); }
    }
}
