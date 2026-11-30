//! The machine profile the boot writes into game memory: what the original's Win32 probes produced (advisor 2026-11-27,
//! release question A). Gates and replays take it from their recording (`from_rec`, byte-identical to before); a release
//! builds it from this machine (`from_host`), each field as the original's probe would (decompile: machine probe
//! 0x42a0d0 / log 0x42a620, display enumeration 0x409860, QueryPerformanceFrequency in 0x406190, GetSystemMetrics in
//! 0x405950, the CD search -> HOST_CD_PATH). Consumers beyond the probe's own log: CPU speed only as "> 299" on window
//! fallback paths (0x405950, 0x40dd40) and after a failed GL probe (0x409a90); the screen width in the Video menu's
//! resolution list (0x42dd50); the CD path's drive letter is dropped by LoadIo. Local-model draft, reviewed and fixed.

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// (name, address, bytes) per probe region: input 0x4b18c8 (4), cd 0x4b1928 (12), machine 0x4b1db0 (0x3c),
    /// machine 0x4b3fc8 (0x30), video 0x4b1a50 (4)
    pub regions: Vec<(String, u32, Vec<u8>)>,
    /// QueryPerformanceFrequency
    pub qpf: u64,
    /// GetSystemMetrics(SM_CXSCREEN), (SM_CYSCREEN)
    pub screen: (u32, u32),
    /// the first main-loop step number (HostStep::step)
    pub step: u32,
}

const REGIONS: [(&str, u32, u32); 5] = [("input", 0x4b18c8, 4), ("cd", 0x4b1928, 12), ("machine", 0x4b1db0, 0x3c), ("machine", 0x4b3fc8, 0x30), ("video", 0x4b1a50, 4)];

fn le32(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }

/// cpuid leaf 0 (vendor in ebx, edx, ecx) and leaf 1 (eax, ebx, ecx, edx); None without cpuid
pub struct Cpuid { pub vendor: [u8; 12], pub eax: u32, pub ebx: u32, pub ecx: u32, pub edx: u32 }

fn host_cpuid() -> Option<Cpuid> {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        #[cfg(target_arch = "x86_64")]
        use core::arch::x86_64::__cpuid;
        #[cfg(target_arch = "x86")]
        use core::arch::x86::__cpuid;
        // SAFETY: cpuid exists on every x86_64 CPU and on every x86 CPU Rust targets
        let (l0, l1) = unsafe { (__cpuid(0), __cpuid(1)) };
        let mut vendor = [0u8; 12];
        vendor[0..4].copy_from_slice(&l0.ebx.to_le_bytes());
        vendor[4..8].copy_from_slice(&l0.edx.to_le_bytes());
        vendor[8..12].copy_from_slice(&l0.ecx.to_le_bytes());
        return Some(Cpuid { vendor, eax: l1.eax, ebx: l1.ebx, ecx: l1.ecx, edx: l1.edx });
    }
    #[allow(unreachable_code)]
    None
}

/// the two machine regions as 0x42a0d0 fills them on NT (GetVersionEx without a manifest: 6.2 build 9200;
/// GlobalMemoryStatus capped at 2 GB; AvailVirtual depends on the running process and only reaches the log: total
/// minus the exe image 0x5da000)
pub fn machine_regions(cpu: Option<&Cpuid>, cpu_mhz: u32) -> (Vec<u8>, Vec<u8>) {
    let mut a = vec![0u8; 0x3c];
    let mut b = vec![0u8; 0x30];
    let mut put = |v: &mut Vec<u8>, off: usize, x: u32| v[off..off + 4].copy_from_slice(&x.to_le_bytes());
    put(&mut a, 0x00, 2);            // minor version
    put(&mut a, 0x04, 6);            // major version
    put(&mut a, 0x08, 9200);         // build
    put(&mut a, 0x0c, 0x7fff_ffff);  // TotalPhys
    put(&mut a, 0x10, 0x7fff_ffff);  // AvailPhys
    put(&mut a, 0x14, 0x7ffe_0000);  // TotalVirtual
    put(&mut a, 0x18, 0x7ffe_0000 - 0x5d_a000);   // AvailVirtual
    put(&mut a, 0x1c, 1);            // probed
    put(&mut a, 0x34, cpu_mhz);      // CPU speed (registry ~MHz)
    if let Some(c) = cpu {
        let family = (c.eax >> 8) & 0xf;
        let model = (c.eax >> 4) & 0xf;
        put(&mut a, 0x20, (family > 4) as u32);
        put(&mut a, 0x24, c.edx & 1);              // fpu
        put(&mut a, 0x28, (c.edx >> 23) & 1);      // mmx
        put(&mut a, 0x2c, 1);                      // cpuid present
        put(&mut b, 0x00, c.eax);
        put(&mut b, 0x04, c.ebx);
        put(&mut b, 0x08, c.ecx);   // 0x4b3fd0 (the probe's fpu / mmx flags read 0x4b3fd4 = edx)
        put(&mut b, 0x0c, c.edx);
        b[0x18..0x24].copy_from_slice(&c.vendor);
        put(&mut b, 0x28, family);
        put(&mut b, 0x2c, model);
    }
    (a, b)
}

impl Profile {
    /// from a recording's step-0 record: `rb(addr, len)` returns the recorded bytes (missing regions are left out)
    pub fn from_rec(rb: &dyn Fn(u32, u32) -> Option<Vec<u8>>, step: u32) -> Profile {
        let regions = REGIONS.iter().filter_map(|&(n, a, len)| rb(a, len).map(|v| (n.to_string(), a, v))).collect();
        let qpf = rb(0x4b1918, 8).map(|v| u64::from_le_bytes(v[..8].try_into().unwrap())).unwrap_or(0);
        let screen = match (rb(0x7c95e4, 4), rb(0x7c95e0, 4)) { (Some(w), Some(h)) => (le32(&w), le32(&h)), _ => (0, 0) };
        Profile { regions, qpf, screen, step }
    }

    /// from a gate / replay recording's step-0 record
    pub fn of_rec(rec: &sim::gatehost::Rec) -> Profile {
        Profile::from_rec(&|a, n| rec.regs.iter().find(|(b, v)| *b <= a && a + n <= *b + v.len() as u32).map(|(b, v)| v[(a - b) as usize..(a - b + n) as usize].to_vec()), rec.step)
    }

    /// from this machine: `screen` = the display size, `cpu_mhz` = the CPU's nominal MHz (0 if unknown)
    pub fn from_host(screen: (u32, u32), cpu_mhz: u32) -> Profile {
        let mut cd = vec![0u8; 12];
        cd[..9].copy_from_slice(b"d:\\Datas\\");   // the CD search's result; LoadIo drops the drive letter
        let cpu = host_cpuid();
        let (m1, m2) = machine_regions(cpu.as_ref(), cpu_mhz);
        let regions = vec![
            ("input".to_string(), 0x4b18c8, vec![0; 4]),
            ("cd".to_string(), 0x4b1928, cd),
            ("machine".to_string(), 0x4b1db0, m1),
            ("machine".to_string(), 0x4b3fc8, m2),
            ("video".to_string(), 0x4b1a50, 1u32.to_le_bytes().to_vec()),   // DirectDrawEnumerate: the primary display
        ];
        Profile { regions, qpf: 10_000_000, screen, step: 0 }
    }
}

/// the CPU's nominal MHz (what Windows keeps as the registry's ~MHz): Linux cpufreq base_frequency, else
/// cpuinfo_max_freq (kHz), else /proc/cpuinfo's first "cpu MHz"; 0 elsewhere or when unknown
pub fn host_cpu_mhz() -> u32 {
    #[cfg(target_os = "linux")]
    {
        for f in ["/sys/devices/system/cpu/cpu0/cpufreq/base_frequency", "/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq"] {
            if let Some(khz) = std::fs::read_to_string(f).ok().and_then(|s| s.trim().parse::<u64>().ok()) { return (khz / 1000) as u32; }
        }
        if let Ok(s) = std::fs::read_to_string("/proc/cpuinfo") {
            if let Some(mhz) = s.lines().find(|l| l.starts_with("cpu MHz")).and_then(|l| l.split(':').nth(1)).and_then(|v| v.trim().parse::<f64>().ok()) {
                return mhz.round() as u32;
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn from_host_layout() {
        let p = Profile::from_host((1920, 1080), 4000);
        let names: Vec<(&str, u32, usize)> = p.regions.iter().map(|(n, a, v)| (n.as_str(), *a, v.len())).collect();
        assert_eq!(names, vec![("input", 0x4b18c8, 4), ("cd", 0x4b1928, 12), ("machine", 0x4b1db0, 0x3c), ("machine", 0x4b3fc8, 0x30), ("video", 0x4b1a50, 4)]);
        assert_eq!(&p.regions[1].2, b"d:\\Datas\\\0\0\0");
        assert_eq!(p.regions[4].2, vec![1, 0, 0, 0]);
        assert_eq!(le32(&p.regions[2].2[0x34..]), 4000);
        assert_eq!((p.qpf, p.screen, p.step), (10_000_000, (1920, 1080), 0));
    }

    #[test]
    fn from_rec_reads_full_regions() {
        let mut m: HashMap<u32, Vec<u8>> = HashMap::new();
        m.insert(0x4b1918, 10_000_000u64.to_le_bytes().to_vec());
        m.insert(0x7c95e4, 640u32.to_le_bytes().to_vec());
        m.insert(0x7c95e0, 480u32.to_le_bytes().to_vec());
        for &(_, a, len) in REGIONS.iter() { m.insert(a, (0..len).map(|k| k as u8).collect()); }
        let p = Profile::from_rec(&|a, len| m.get(&a).filter(|v| v.len() >= len as usize).map(|v| v[..len as usize].to_vec()), 7);
        assert_eq!(p.regions.len(), 5);
        for (r, &(n, a, len)) in p.regions.iter().zip(REGIONS.iter()) { assert_eq!((r.0.as_str(), r.1, r.2.len()), (n, a, len as usize)); }
        assert_eq!(p.regions[2].2[0x3b], 0x3b);
        assert_eq!((p.qpf, p.screen, p.step), (10_000_000, (640, 480), 7));
    }

    #[test]
    fn machine_regions_from_cpuid() {
        // the capture machine's leaf-1 eax (family 0xf, model 4), AMD vendor
        let c = Cpuid { vendor: *b"AuthenticAMD", eax: 0x00b4_0f40, ebx: 0x0010_0800, ecx: 0x178b_fbff, edx: 0x7ed8_320b };
        let (a, b) = machine_regions(Some(&c), 439);
        assert_eq!((le32(&b[0x28..]), le32(&b[0x2c..])), (0xf, 4));
        assert_eq!(&b[0x18..0x24], b"AuthenticAMD");
        assert_eq!((le32(&a[0x20..]), le32(&a[0x24..]), le32(&a[0x28..]), le32(&a[0x2c..])), (1, 1, 1, 1));
        let (a0, b0) = machine_regions(None, 0);
        assert_eq!((le32(&a0[0x2c..]), b0.iter().all(|&x| x == 0)), (0, true));
    }
}
