//! Takes one stack sample of the main thread from the hang watcher's thread.
//!
//! The sample suspends the main thread, reads its program counter and frame
//! pointer, walks the frame pointer chain, and resumes it, in microseconds. While
//! the thread is suspended this code makes no allocation, takes no lock and logs
//! nothing, since the suspended thread may hold the allocator's or the logger's
//! lock. Stack memory is read with `mach_vm_read_overwrite`, which fails instead of
//! faulting on a bad address. Frames are named with `dladdr` after the thread runs
//! again. macOS keeps frame pointers on arm64, as its ABI requires, and in its own
//! x86_64 libraries.
//!
//! The only unsafe code in the crate.

use std::ffi::{CStr, c_void};

use crate::stack::{CHROMIUM_IMAGE, Frame, MAX_FRAMES, demangle};

type KernReturn = i32;
type MachPort = u32;

const KERN_SUCCESS: KernReturn = 0;

// SAFETY: these are libSystem's Mach calls, with the C signatures their headers
// declare. libSystem is always linked on macOS.
unsafe extern "C" {
    /// This task's port, which `mach_task_self()` reads in C.
    static mach_task_self_: MachPort;
    fn thread_suspend(thread: MachPort) -> KernReturn;
    fn thread_resume(thread: MachPort) -> KernReturn;
    fn thread_get_state(
        thread: MachPort,
        flavor: i32,
        state: *mut u32,
        count: *mut u32,
    ) -> KernReturn;
    fn mach_vm_read_overwrite(
        task: MachPort,
        address: u64,
        size: u64,
        data: u64,
        out_size: *mut u64,
    ) -> KernReturn;
}

/// The thread state's flavor, its length in 32-bit words, and where the frame
/// pointer and program counter sit in it, as 64-bit words.
#[cfg(target_arch = "aarch64")]
mod regs {
    /// `ARM_THREAD_STATE64`.
    pub(super) const FLAVOR: i32 = 6;
    /// `ARM_THREAD_STATE64_COUNT`: x0 to x28, fp, lr, sp, pc, cpsr and padding.
    pub(super) const COUNT: usize = 68;
    pub(super) const FP: usize = 29;
    pub(super) const PC: usize = 32;
}

#[cfg(target_arch = "x86_64")]
mod regs {
    /// `x86_THREAD_STATE64`.
    pub(super) const FLAVOR: i32 = 4;
    /// `x86_THREAD_STATE64_COUNT`: 21 registers.
    pub(super) const COUNT: usize = 42;
    pub(super) const FP: usize = 6;
    pub(super) const PC: usize = 16;
}

/// User space addresses fit in 47 bits. The bits above may hold a pointer
/// authentication code, which this strips.
const ADDRESS_MASK: u64 = (1 << 47) - 1;

/// A thread the watcher can sample.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    port: MachPort,
}

impl Target {
    /// The thread this is called on.
    #[must_use]
    pub fn this_thread() -> Target {
        // SAFETY: pthread_self is always valid for the calling thread, and the port
        // pthread_mach_thread_np returns lives as long as the thread, with no
        // reference to release.
        let port = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        Target { port }
    }

    /// The target's stack, innermost first. Empty if it could not be read.
    #[must_use]
    pub fn sample(self) -> Vec<Frame> {
        let mut pcs = [0u64; MAX_FRAMES];
        let n = self.walk(&mut pcs);
        pcs[..n]
            .iter()
            .enumerate()
            // A return address points after its call, so look up the byte before it.
            .map(|(i, &pc)| name(if i == 0 { pc } else { pc.saturating_sub(1) }))
            .collect()
    }

    /// Fills `pcs` while the thread is suspended. Returns how many it filled.
    /// Nothing here allocates.
    fn walk(self, pcs: &mut [u64; MAX_FRAMES]) -> usize {
        // SAFETY: the port names a live thread of this process. Each suspend is
        // paired with a resume below, on every path.
        if unsafe { thread_suspend(self.port) } != KERN_SUCCESS {
            return 0;
        }
        let mut state = [0u64; regs::COUNT / 2];
        let mut count = u32::try_from(regs::COUNT).unwrap_or(0);
        // SAFETY: `state` has room for `count` 32-bit words of this flavor.
        let got = unsafe {
            thread_get_state(
                self.port,
                regs::FLAVOR,
                state.as_mut_ptr().cast::<u32>(),
                &raw mut count,
            )
        };
        let mut n = 0;
        if got == KERN_SUCCESS {
            pcs[0] = state[regs::PC] & ADDRESS_MASK;
            n = 1;
            let mut fp = state[regs::FP] & ADDRESS_MASK;
            while n < MAX_FRAMES && fp != 0 && fp.is_multiple_of(8) {
                let Some([next, ret]) = read_frame(fp) else {
                    break;
                };
                let (next, ret) = (next & ADDRESS_MASK, ret & ADDRESS_MASK);
                if ret == 0 {
                    break;
                }
                pcs[n] = ret;
                n += 1;
                // The stack grows down, so each caller's frame sits higher.
                if next <= fp {
                    break;
                }
                fp = next;
            }
        }
        // SAFETY: the thread was suspended above.
        unsafe { thread_resume(self.port) };
        n
    }
}

/// The saved frame pointer and return address at `fp`, read without faulting.
fn read_frame(fp: u64) -> Option<[u64; 2]> {
    let mut frame = [0u64; 2];
    let mut read = 0u64;
    // SAFETY: the task port is set before any Rust code runs and never changes.
    // The kernel copies 16 bytes into `frame`, which holds 16, or fails without
    // touching it if `fp` is not readable.
    let ok = unsafe {
        mach_vm_read_overwrite(
            mach_task_self_,
            fp,
            16,
            frame.as_mut_ptr() as u64,
            &raw mut read,
        )
    };
    (ok == KERN_SUCCESS && read == 16).then_some(frame)
}

/// Names the code at `pc`: its image's file name, the offset into it, and the
/// nearest symbol, except in Chromium, whose nearest exported symbol is unrelated.
fn name(pc: u64) -> Frame {
    // SAFETY: Dl_info is plain old data, all zeros is a valid value, and dladdr
    // only writes to it.
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    // SAFETY: dladdr reads only the loader's tables and accepts any address.
    let found = unsafe { libc::dladdr(pc as *const c_void, &raw mut info) } != 0;
    if !found || info.dli_fname.is_null() {
        return Frame {
            image: "?".to_owned(),
            offset: pc,
            symbol: None,
        };
    }
    // SAFETY: dladdr found the image, so dli_fname is its NUL-terminated path,
    // which lives as long as the image stays loaded.
    let path = unsafe { CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    let image = path.rsplit('/').next().unwrap_or_default().to_owned();
    let offset = pc.saturating_sub(info.dli_fbase as u64);
    let symbol = (!info.dli_sname.is_null() && image != CHROMIUM_IMAGE).then(|| {
        // SAFETY: a non-null dli_sname is the symbol's NUL-terminated name.
        demangle(&unsafe { CStr::from_ptr(info.dli_sname) }.to_string_lossy())
    });
    Frame {
        image,
        offset,
        symbol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hang::own_image;
    use crate::stack::{Place, place};

    #[test]
    fn a_thread_sampled_while_it_sleeps_shows_its_own_code() {
        let (tx, rx) = std::sync::mpsc::channel();
        let sleeper = std::thread::spawn(move || {
            let _ = tx.send(Target::this_thread());
            std::thread::sleep(std::time::Duration::from_millis(300));
        });
        let target = rx.recv().ok();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let frames = target.map(Target::sample).unwrap_or_default();
        let _ = sleeper.join();
        assert!(frames.len() > 2, "{frames:?}");
        // Asleep in the kernel, called from the test binary's own code.
        assert!(
            frames[0].image.starts_with("libsystem_kernel"),
            "{frames:?}"
        );
        let own = own_image();
        assert!(frames.iter().any(|f| f.image == own), "{frames:?}");
        assert_eq!(place(&frames, &own), Place::Tandem);
    }
}
