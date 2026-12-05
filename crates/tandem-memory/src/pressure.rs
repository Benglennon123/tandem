//! The memory pressure macOS reports for the whole system.
//!
//! The kernel keeps one level for every process: normal, warning or critical.
//! `kern.memorystatus_vm_pressure_level` reads it. `TANDEM_MEMORY_PRESSURE`, set to
//! `warn` or `critical`, overrides it, so a background run can try what tandem does
//! under pressure without filling the Mac's memory. [`pretend`] does the same from
//! inside the process, for the day benchmark's pressure spells.

use std::sync::atomic::{AtomicU8, Ordering};

/// How short of memory the system is.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Pressure {
    /// Memory to spare.
    #[default]
    Normal,
    /// The system has started compressing and swapping. Give back what is cheap.
    Warn,
    /// The system is about to end processes. Give back all that can be.
    Critical,
}

/// The environment variable that overrides the level read from the system.
pub const PRESSURE_ENV: &str = "TANDEM_MEMORY_PRESSURE";

impl Pressure {
    /// The level for the kernel's value: 1 normal, 2 warning, 4 critical.
    #[must_use]
    pub fn from_kernel(level: i32) -> Pressure {
        match level {
            4.. => Pressure::Critical,
            2..=3 => Pressure::Warn,
            _ => Pressure::Normal,
        }
    }

    /// The level an override names, if it names one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Pressure> {
        match name.trim() {
            "normal" => Some(Pressure::Normal),
            "warn" | "warning" => Some(Pressure::Warn),
            "critical" => Some(Pressure::Critical),
            _ => None,
        }
    }
}

/// The level [`pretend`] set: 0 for none, else the level's index plus one.
static PRETEND: AtomicU8 = AtomicU8::new(0);

/// Pretends the system reports `level` until called again with `None`. Wins over
/// the environment variable.
pub fn pretend(level: Option<Pressure>) {
    let value = match level {
        None => 0,
        Some(Pressure::Normal) => 1,
        Some(Pressure::Warn) => 2,
        Some(Pressure::Critical) => 3,
    };
    PRETEND.store(value, Ordering::Relaxed);
}

/// The system's memory pressure now. Normal if it cannot be read.
#[must_use]
pub fn pressure() -> Pressure {
    match PRETEND.load(Ordering::Relaxed) {
        1 => return Pressure::Normal,
        2 => return Pressure::Warn,
        3 => return Pressure::Critical,
        _ => {}
    }
    if let Some(level) = std::env::var(PRESSURE_ENV)
        .ok()
        .and_then(|v| Pressure::from_name(&v))
    {
        return level;
    }
    read().map_or(Pressure::Normal, Pressure::from_kernel)
}

#[cfg(target_os = "macos")]
fn read() -> Option<i32> {
    let mut level: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    // SAFETY: the name is NUL terminated, and `level` is a c_int of `size` bytes.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0).then_some(level)
}

#[cfg(not(target_os = "macos"))]
fn read() -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_read_from_the_kernel_and_names() {
        assert_eq!(Pressure::from_kernel(1), Pressure::Normal);
        assert_eq!(Pressure::from_kernel(2), Pressure::Warn);
        assert_eq!(Pressure::from_kernel(4), Pressure::Critical);
        assert_eq!(Pressure::from_name("warn"), Some(Pressure::Warn));
        assert_eq!(Pressure::from_name(" critical\n"), Some(Pressure::Critical));
        assert_eq!(Pressure::from_name("high"), None);
        assert!(Pressure::Critical > Pressure::Warn);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_level_reads() {
        assert!(read().is_some());
    }
}
