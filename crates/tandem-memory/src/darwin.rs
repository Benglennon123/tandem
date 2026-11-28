//! The process list and process memory on macOS, through libproc.
//!
//! Only processes of the current user are listed. Others cannot be read anyway.

use std::ffi::{CStr, c_int};
use std::mem::size_of;

use crate::{MemoryError, ProcessInfo, Usage};

/// Longest path `proc_pidpath` writes. `PROC_PIDPATHINFO_MAXSIZE` in libproc.h.
const PATH_MAX: usize = 4 * 1024;

/// Every process of the current user, with its parent and executable name.
pub(crate) fn processes() -> Result<Vec<ProcessInfo>, MemoryError> {
    // SAFETY: a null buffer asks only for the number of processes.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let count = usize::try_from(count).map_err(|_| os("proc_listallpids"))?;
    // Room for processes that start between the two calls.
    let mut pids: Vec<c_int> = vec![0; count + 64];
    let bytes = c_int::try_from(pids.len() * size_of::<c_int>()).unwrap_or(c_int::MAX);
    // SAFETY: the buffer holds `pids.len()` ints and `bytes` is its size in bytes.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let listed = usize::try_from(listed).map_err(|_| os("proc_listallpids"))?;
    pids.truncate(listed.min(pids.len()));
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    Ok(pids.into_iter().filter_map(|pid| info(pid, uid)).collect())
}

/// The process's footprint now and at its peak. None once it has exited.
pub(crate) fn usage(pid: i32) -> Option<Usage> {
    // SAFETY: rusage_info_v4 is plain integers, so all zeroes is a valid value.
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: RUSAGE_INFO_V4 tells the kernel the buffer is a rusage_info_v4.
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V4,
            (&raw mut info).cast::<libc::rusage_info_t>(),
        )
    };
    (rc == 0).then_some(Usage {
        footprint: info.ri_phys_footprint,
        peak: info.ri_lifetime_max_phys_footprint,
    })
}

fn info(pid: c_int, uid: libc::uid_t) -> Option<ProcessInfo> {
    // SAFETY: proc_bsdinfo is plain integers and byte arrays, so zeroes are valid.
    let mut bsd: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the buffer is a proc_bsdinfo of `size` bytes, as PROC_PIDTBSDINFO wants.
    let written =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut bsd).cast(), size) };
    if written != size || bsd.pbi_uid != uid {
        return None;
    }
    let name = path_name(pid).unwrap_or_else(|| {
        // SAFETY: the kernel writes a NUL terminated name into the zeroed array.
        unsafe { CStr::from_ptr(bsd.pbi_name.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    });
    Some(ProcessInfo {
        pid,
        parent: i32::try_from(bsd.pbi_ppid).unwrap_or(0),
        name,
    })
}

/// When the process started, by the wall clock. None once it has exited.
pub(crate) fn started(pid: c_int) -> Option<std::time::SystemTime> {
    // SAFETY: proc_bsdinfo is plain integers and byte arrays, so zeroes are valid.
    let mut bsd: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the buffer is a proc_bsdinfo of `size` bytes, as PROC_PIDTBSDINFO wants.
    let written =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut bsd).cast(), size) };
    if written != size {
        return None;
    }
    let since_epoch = std::time::Duration::from_secs(bsd.pbi_start_tvsec)
        + std::time::Duration::from_micros(bsd.pbi_start_tvusec);
    std::time::UNIX_EPOCH.checked_add(since_epoch)
}

/// The file name of the process's executable. The BSD name is cut at 32 bytes,
/// which is too short for names like `Google Chrome Helper (Renderer)`.
fn path_name(pid: c_int) -> Option<String> {
    let mut buf = vec![0u8; PATH_MAX];
    let len = u32::try_from(buf.len()).ok()?;
    // SAFETY: the buffer holds `len` bytes.
    let written = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), len) };
    let written = usize::try_from(written).ok().filter(|&n| n > 0)?;
    let path = String::from_utf8_lossy(&buf[..written.min(buf.len())]);
    path.rsplit('/').next().map(str::to_owned)
}

fn os(call: &'static str) -> MemoryError {
    MemoryError::Os {
        call,
        source: std::io::Error::last_os_error(),
    }
}

/// The process's arguments after the executable path, from `KERN_PROCARGS2`.
/// Empty if the process has exited or cannot be read.
pub(crate) fn args(pid: c_int) -> Vec<String> {
    procargs(pid)
        .map(|buf| parse_procargs(&buf))
        .unwrap_or_default()
}

fn procargs(pid: c_int) -> Option<Vec<u8>> {
    let mut max: c_int = 0;
    let mut len = size_of::<c_int>();
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: `max` is a c_int and `len` is its size, as KERN_ARGMAX wants.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&raw mut max).cast(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    let mut buf = vec![0u8; usize::try_from(max).ok().filter(|_| rc == 0)?];
    let mut len = buf.len();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: the buffer holds `len` bytes and the kernel writes at most that many.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0).then(|| {
        buf.truncate(len);
        buf
    })
}

/// `KERN_PROCARGS2` is `argc` as a native int, the executable path, NUL padding,
/// then `argc` NUL terminated arguments, the first being `argv[0]`.
fn parse_procargs(buf: &[u8]) -> Vec<String> {
    let Some((argc, rest)) = buf.split_first_chunk::<4>() else {
        return Vec::new();
    };
    let argc = usize::try_from(i32::from_ne_bytes(*argc)).unwrap_or(0);
    let Some(path_end) = rest.iter().position(|&b| b == 0) else {
        return Vec::new();
    };
    let start = rest[path_end..]
        .iter()
        .position(|&b| b != 0)
        .map_or(rest.len(), |i| path_end + i);
    rest[start..]
        .split(|&b| b == 0)
        .take(argc)
        .skip(1)
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procargs_skip_the_path_and_argv0() {
        let mut buf = 3i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/a/b Helper\0\0\0\0b Helper\0--type=gpu-process\0-x\0ENV=1\0");
        assert_eq!(parse_procargs(&buf), ["--type=gpu-process", "-x"]);
        assert!(parse_procargs(&[1, 0]).is_empty());
    }

    #[test]
    fn this_process_has_its_test_arguments() {
        let pid = i32::try_from(std::process::id()).unwrap_or(0);
        assert_eq!(args(pid).len(), std::env::args().len() - 1);
    }
}
