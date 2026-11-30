//! BBLIT lateinit.c pin_big_cores (big_cores 1, plan item 16): on a CPU whose cores differ in top frequency (e.g. Zen5 +
//! Zen5c), the calling thread is pinned to the CPUs within 97 % of the fastest (Linux cpuinfo_max_freq, CPUs 0..31 as
//! BBLIT reads them). Equal cores or unreadable frequencies: nothing changes. Hand-written (a few lines).

/// pins the calling thread; `who` names it in the log
pub fn pin(who: &str) {
    #[cfg(target_os = "linux")]
    {
        let fq: Vec<u64> = (0..32).map(|i| std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/cpuinfo_max_freq"))
            .ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)).collect();
        let (top, n) = (fq.iter().copied().max().unwrap_or(0), fq.iter().filter(|&&f| f > 0).count());
        let Some(big) = select(&fq) else {
            eprintln!("[big_cores] {who}: cores equal or frequencies unreadable (CPU {n}, max {top} kHz): not pinned");
            return;
        };
        // SAFETY: a zeroed cpu_set_t with the chosen CPUs set, applied to the calling thread (pid 0)
        let ok = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            for &i in &big { libc::CPU_SET(i, &mut set); }
            libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set) == 0
        };
        eprintln!("[big_cores] {who}: on {} of {n} CPUs {big:?} ({} MHz){}", big.len(), top / 1000, if ok { "" } else { ": sched_setaffinity failed" });
    }
    #[cfg(not(target_os = "linux"))]
    { let _ = who; }
}

/// the CPUs within 97 % of the fastest (BBLIT: top / 100 * 97, integer kHz); None when all readable CPUs qualify or none is
/// readable
pub fn select(fq: &[u64]) -> Option<Vec<usize>> {
    let top = fq.iter().copied().max().unwrap_or(0);
    let n = fq.iter().filter(|&&f| f > 0).count();
    let big: Vec<usize> = (0..fq.len()).filter(|&i| fq[i] > 0 && fq[i] >= top / 100 * 97).collect();
    if top == 0 || big.len() == n { None } else { Some(big) }
}

#[cfg(test)]
mod tests {
    use super::select;
    #[test]
    fn big_and_little() {
        // a Z2 Extreme-like layout: 3 cores to 5.1 GHz, 5 to 3.3 GHz (with SMT siblings unread = 0)
        let fq = [5_100_000, 5_100_000, 5_050_000, 3_300_000, 3_300_000, 3_300_000, 3_300_000, 3_300_000, 0, 0];
        assert_eq!(select(&fq), Some(vec![0, 1, 2]));   // 5 050 000 >= 5 100 000 / 100 * 97 = 4 947 000
        assert_eq!(select(&[4_000_000; 8]), None);
        assert_eq!(select(&[0; 4]), None);
    }
}
