//! Real-time scheduling for the threads that move audio.
//!
//! Failure is ignored: a normal-priority thread still works, it is just more
//! likely to be late on a busy machine.

#[cfg(windows)]
pub fn raise_priority() {
    #[link(name = "avrt")]
    extern "system" {
        fn AvSetMmThreadCharacteristicsW(task: *const u16, index: *mut u32) -> isize;
    }
    let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
    let mut index = 0u32;
    // SAFETY: `task` is NUL-terminated and outlives the call. The returned handle
    // is released by the OS when the thread exits.
    unsafe {
        AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index);
    }
}

#[cfg(target_os = "android")]
pub fn raise_priority() {
    extern "C" {
        fn setpriority(which: i32, who: u32, prio: i32) -> i32;
    }
    // ANDROID_PRIORITY_URGENT_AUDIO on the calling thread (PRIO_PROCESS, 0).
    // SAFETY: plain libc call with no pointers.
    unsafe {
        setpriority(0, 0, -19);
    }
}

#[cfg(not(any(windows, target_os = "android")))]
pub fn raise_priority() {}
