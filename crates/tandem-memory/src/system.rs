//! How the whole Mac is doing for memory, read alongside tandem's own samples.
//!
//! tandem's footprint matters only when the Mac runs short. Then macOS compresses
//! memory, and once that is not enough, it swaps to disk, and that is when the Mac
//! slows down and the fans spin. Each history sample keeps the kernel's pressure
//! level, the share of memory it counts as free, swap in use, compressed memory and
//! the pages swapped in and out so far, so `just mem-history` can say whether
//! tandem ever ran while the Mac was short.

use serde::{Deserialize, Serialize};

use crate::Pressure;

/// The whole Mac's memory at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct System {
    /// The kernel's pressure level, never the `TANDEM_MEMORY_PRESSURE` pretend one.
    pub pressure: Pressure,
    /// The share of memory the kernel counts as available, 0 to 100. Activity
    /// Monitor's memory pressure graph is the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_percent: Option<u8>,
    /// Physical memory, in megabytes.
    pub ram_mb: u64,
    /// Swap in use, in megabytes.
    pub swap_mb: u64,
    /// Memory the compressor holds, in megabytes.
    pub compressed_mb: u64,
    /// Pages swapped in since the Mac started. Grows only.
    pub swapins: u64,
    /// Pages swapped out since the Mac started. Grows only.
    pub swapouts: u64,
    /// The size of a page, in bytes.
    pub page_bytes: u64,
}

impl System {
    /// Megabytes swapped out between `earlier` and this reading. Zero if the
    /// counters went back, as after a restart.
    #[must_use]
    pub fn swapped_out_mb_since(&self, earlier: &System) -> u64 {
        pages_mb(
            self.swapouts.saturating_sub(earlier.swapouts),
            self.page_bytes,
        )
    }
}

fn pages_mb(pages: u64, page_bytes: u64) -> u64 {
    pages.saturating_mul(page_bytes) >> 20
}

/// Reads the Mac's memory now. None where it cannot be read.
#[must_use]
pub fn system() -> Option<System> {
    imp::read()
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::CStr;
    use std::sync::OnceLock;

    use super::System;
    use crate::Pressure;

    /// Reads one sysctl value of type `T`.
    fn sysctl<T: Copy + Default>(name: &CStr) -> Option<T> {
        let mut value = T::default();
        let mut size = std::mem::size_of::<T>();
        // SAFETY: `value` is a `T` of `size` bytes, and the name is NUL terminated.
        let rc = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                (&raw mut value).cast(),
                &raw mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        (rc == 0 && size == std::mem::size_of::<T>()).then_some(value)
    }

    /// The host port, asked for once. Each ask adds a reference to it.
    fn host() -> libc::mach_port_t {
        static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
        // SAFETY: no preconditions. libc marks it deprecated in favour of the
        // mach2 crate, which this one call does not justify.
        #[allow(deprecated)]
        *HOST.get_or_init(|| unsafe { libc::mach_host_self() })
    }

    fn vm() -> Option<libc::vm_statistics64> {
        // SAFETY: vm_statistics64 is plain integers, so all zeroes is valid.
        let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut count = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: HOST_VM_INFO64 with HOST_VM_INFO64_COUNT tells the kernel the
        // buffer is a vm_statistics64.
        let rc = unsafe {
            libc::host_statistics64(
                host(),
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast(),
                &raw mut count,
            )
        };
        (rc == libc::KERN_SUCCESS).then_some(stats)
    }

    pub(super) fn read() -> Option<System> {
        let vm = vm()?;
        // SAFETY: sysconf has no preconditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let page_bytes = u64::try_from(page).ok().filter(|&p| p > 0)?;
        let swap: libc::xsw_usage = {
            // SAFETY: xsw_usage is plain integers, so all zeroes is valid.
            let mut swap: libc::xsw_usage = unsafe { std::mem::zeroed() };
            let mut size = std::mem::size_of::<libc::xsw_usage>();
            // SAFETY: `swap` is an xsw_usage of `size` bytes.
            let rc = unsafe {
                libc::sysctlbyname(
                    c"vm.swapusage".as_ptr(),
                    (&raw mut swap).cast(),
                    &raw mut size,
                    std::ptr::null_mut(),
                    0,
                )
            };
            if rc != 0 {
                return None;
            }
            swap
        };
        let pressure = sysctl::<libc::c_int>(c"kern.memorystatus_vm_pressure_level")
            .map_or(Pressure::Normal, Pressure::from_kernel);
        let free_percent = sysctl::<libc::c_int>(c"kern.memorystatus_level")
            .and_then(|level| u8::try_from(level).ok())
            .filter(|&level| level <= 100);
        let ram = sysctl::<u64>(c"hw.memsize").unwrap_or(0);
        Some(System {
            pressure,
            free_percent,
            ram_mb: ram >> 20,
            swap_mb: swap.xsu_used >> 20,
            compressed_mb: super::pages_mb(u64::from(vm.compressor_page_count), page_bytes),
            swapins: vm.swapins,
            swapouts: vm.swapouts,
            page_bytes,
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub(super) fn read() -> Option<super::System> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swapping_counts_pages_since_the_earlier_reading() {
        let earlier = System {
            swapins: 100,
            swapouts: 1000,
            page_bytes: 16 << 10,
            ..System::default()
        };
        let later = System {
            swapins: 164,
            swapouts: 1000 + 640,
            ..earlier
        };
        assert_eq!(later.swapped_out_mb_since(&earlier), 10);
        // A restart resets the counters. That is not negative swapping.
        assert_eq!(earlier.swapped_out_mb_since(&later), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_reads() {
        let now = system();
        assert!(now.is_some_and(|s| s.ram_mb > 0 && s.page_bytes >= 4096));
    }
}
