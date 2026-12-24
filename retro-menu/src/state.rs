pub trait Snapshot {
    fn read(&self, addr: u32, len: u32) -> Option<&[u8]>;
}

pub struct StateSpec {
    pub ranges: Vec<(u32, u32, &'static str)>,
    pub private: Vec<(u32, u32, &'static str)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diff {
    Byte {
        range: &'static str,
        addr: u32,
        a: u8,
        b: u8,
    },
    Missing {
        range: &'static str,
        in_a: bool,
        in_b: bool,
    },
    NothingCompared,
}

/// compare two snapshots over the spec; an empty result means equal outside the private ranges. A harness must treat
/// `NothingCompared` (and any `Missing`) as a failure.
pub fn compare(a: &dyn Snapshot, b: &dyn Snapshot, spec: &StateSpec) -> Vec<Diff> {
    let private = |x: u64| spec.private.iter().any(|&(p, l, _)| p as u64 <= x && x < p as u64 + l as u64);
    let mut diffs = Vec::new();
    let mut compared = 0u64;
    for &(addr, len, name) in &spec.ranges {
        if len == 0 { continue; }
        let (ra, rb) = (a.read(addr, len), b.read(addr, len));
        let (da, db) = match (ra, rb) {
            (Some(x), Some(y)) if x.len() == len as usize && y.len() == len as usize => (x, y),
            _ => {
                diffs.push(Diff::Missing { range: name, in_a: ra.map_or(false, |x| x.len() == len as usize),
                                           in_b: rb.map_or(false, |y| y.len() == len as usize) });
                continue;
            }
        };
        for i in 0..len as usize {
            let at = addr as u64 + i as u64;
            if private(at) { continue; }
            compared += 1;
            if da[i] != db[i] { diffs.push(Diff::Byte { range: name, addr: at as u32, a: da[i], b: db[i] }); }
        }
    }
    if compared == 0 { diffs.push(Diff::NothingCompared); }
    diffs
}

/// a snapshot made of memory regions (base, bytes); usable by games and tests
pub struct MapSnapshot(pub Vec<(u32, Vec<u8>)>);

impl Snapshot for MapSnapshot {
    fn read(&self, addr: u32, len: u32) -> Option<&[u8]> {
        let (lo, hi) = (addr as u64, addr as u64 + len as u64);
        self.0.iter().find_map(|(base, bytes)| {
            let (rb, re) = (*base as u64, *base as u64 + bytes.len() as u64);
            (rb <= lo && hi <= re).then(|| &bytes[(lo - rb) as usize..(hi - rb) as usize])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_equal_snapshots() {
        let snapshot1 = MapSnapshot(vec![(0, vec![1, 2, 3, 4])]);
        let snapshot2 = MapSnapshot(vec![(0, vec![1, 2, 3, 4])]);
        let spec = StateSpec {
            ranges: vec![(0, 4, "test")],
            private: vec![],
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![]);
    }

    #[test]
    fn test_one_differing_byte() {
        let snapshot1 = MapSnapshot(vec![(0, vec![1, 2, 3, 4])]);
        let snapshot2 = MapSnapshot(vec![(0, vec![1, 5, 3, 4])]);
        let spec = StateSpec {
            ranges: vec![(0, 4, "test")],
            private: vec![],
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![Diff::Byte {
            range: "test",
            addr: 1,
            a: 2,
            b: 5,
        }]);
    }

    #[test]
    fn test_private_range_ignored() {
        let snapshot1 = MapSnapshot(vec![(0, vec![1, 2, 3, 4])]);
        let snapshot2 = MapSnapshot(vec![(0, vec![1, 5, 3, 4])]);
        let spec = StateSpec {
            ranges: vec![(0, 4, "test")],
            private: vec![(1, 1, "private")], // private range at address 1
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![]);
    }

    #[test]
    fn test_range_missing_in_b() {
        let snapshot1 = MapSnapshot(vec![(0, vec![1, 2, 3, 4])]);
        let snapshot2 = MapSnapshot(vec![]);
        let spec = StateSpec {
            ranges: vec![(0, 4, "test")],
            private: vec![],
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![Diff::Missing {
            range: "test",
            in_a: true,
            in_b: false,
        }, Diff::NothingCompared]);
    }

    #[test]
    fn test_empty_spec() {
        let snapshot1 = MapSnapshot(vec![]);
        let snapshot2 = MapSnapshot(vec![]);
        let spec = StateSpec {
            ranges: vec![],
            private: vec![],
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![Diff::NothingCompared]);
    }

    #[test]
    fn test_all_private_spec() {
        let snapshot1 = MapSnapshot(vec![(0, vec![1, 2, 3, 4])]);
        let snapshot2 = MapSnapshot(vec![(0, vec![1, 5, 3, 4])]);
        let spec = StateSpec {
            ranges: vec![(0, 4, "test")],
            private: vec![(0, 4, "private")],
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![Diff::NothingCompared]);
    }

    #[test]
    fn test_range_read_across_regions() {
        let snapshot1 = MapSnapshot(vec![(0, vec![1, 2]), (4, vec![3, 4])]);
        let snapshot2 = MapSnapshot(vec![(0, vec![1, 2]), (4, vec![3, 4])]);
        let spec = StateSpec {
            ranges: vec![(0, 4, "test")],
            private: vec![],
        };

        let result = compare(&snapshot1, &snapshot2, &spec);
        assert_eq!(result, vec![Diff::Missing {
            range: "test",
            in_a: false,
            in_b: false,
        }, Diff::NothingCompared]);
    }
}
