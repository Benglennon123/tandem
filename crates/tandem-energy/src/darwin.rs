//! Energy counters on macOS, through `proc_pid_rusage`.
//!
//! The `libc` crate stops at `rusage_info_v4`, which has no energy in nanojoules,
//! so the v6 layout is declared here, from `<sys/resource.h>`.

use std::sync::OnceLock;

use crate::Counters;

/// `RUSAGE_INFO_V6` in `<sys/resource.h>`.
const RUSAGE_INFO_V6: libc::c_int = 6;

/// `struct rusage_info_v6` up to `ri_penergy_nj`, then room for the rest. The
/// kernel writes its own size of the struct, which is never more than this.
#[repr(C)]
struct RusageInfoV6 {
    uuid: [u8; 16],
    /// User CPU time, in mach time units.
    user_time: u64,
    /// System CPU time, in mach time units.
    system_time: u64,
    /// Wakeups that took the whole package out of idle.
    pkg_idle_wkups: u64,
    /// Interrupt wakeups.
    interrupt_wkups: u64,
    /// `ri_pageins` through `ri_cycles`.
    _skip_a: [u64; 27],
    /// Energy billed to this process for work others did for it, in nanojoules.
    billed_energy: u64,
    /// `ri_serviced_energy` through `ri_pcycles`.
    _skip_b: [u64; 8],
    /// Energy this process's threads spent on the CPU, in nanojoules.
    energy_nj: u64,
    /// The part of it spent on performance cores.
    _penergy_nj: u64,
    _rest: [u64; 32],
}

/// The counters of `pid`. None once it has exited, or if this user cannot read it.
pub(crate) fn counters(pid: i32) -> Option<Counters> {
    // SAFETY: the struct is plain integers, so all zeroes is a valid value.
    let mut info: RusageInfoV6 = unsafe { std::mem::zeroed() };
    // SAFETY: RUSAGE_INFO_V6 tells the kernel the buffer is a rusage_info_v6, and
    // the buffer is at least that large.
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid,
            RUSAGE_INFO_V6,
            (&raw mut info).cast::<libc::rusage_info_t>(),
        )
    };
    (rc == 0).then(|| Counters {
        energy_nj: info.energy_nj,
        billed_nj: info.billed_energy,
        cpu_ns: to_nanos(info.user_time.saturating_add(info.system_time)),
        interrupt_wakeups: info.interrupt_wkups,
        idle_wakeups: info.pkg_idle_wkups,
    })
}

/// `mach_timebase_info_data_t`. Declared here, since `libc` deprecates its copy
/// in favour of a crate this needs nothing else from.
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
}

/// Mach time units to nanoseconds. On Apple silicon a unit is 125/3 ns.
fn to_nanos(ticks: u64) -> u64 {
    static TIMEBASE: OnceLock<(u32, u32)> = OnceLock::new();
    let (numer, denom) = *TIMEBASE.get_or_init(|| {
        let mut info = Timebase { numer: 0, denom: 0 };
        // SAFETY: the kernel fills the struct it is given, which has its layout.
        let rc = unsafe { mach_timebase_info(&raw mut info) };
        if rc == 0 && info.denom != 0 {
            (info.numer, info.denom)
        } else {
            (1, 1)
        }
    });
    let nanos = u128::from(ticks) * u128::from(numer) / u128::from(denom);
    u64::try_from(nanos).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_matches_the_header() {
        // 16 bytes of UUID, then 40 counters before ri_energy_nj.
        assert_eq!(
            std::mem::offset_of!(RusageInfoV6, billed_energy),
            16 + 31 * 8
        );
        assert_eq!(std::mem::offset_of!(RusageInfoV6, energy_nj), 16 + 40 * 8);
    }

    #[test]
    fn this_process_can_be_read() {
        let pid = i32::try_from(std::process::id()).unwrap_or(0);
        let c = counters(pid);
        assert!(c.is_some_and(|c| c.cpu_ns > 0));
    }

    #[test]
    fn ticks_become_nanoseconds() {
        assert!(to_nanos(24_000_000) >= 24_000_000);
        assert_eq!(to_nanos(0), 0);
    }
}
