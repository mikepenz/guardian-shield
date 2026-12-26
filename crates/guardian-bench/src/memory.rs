//! How much memory the program holds right now, as the system counts it. This is what a person sees in Activity Monitor,
//! and it can stay high after everything was freed, if the allocator keeps what it got.

/// Resident bytes. Zero where this cannot be found out.
#[cfg(target_os = "macos")]
pub fn resident() -> u64 {
    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        virtual_size: u64,
        resident_size: u64,
        resident_size_max: u64,
        user_time: [i32; 2],
        system_time: [i32; 2],
        policy: i32,
        suspend_count: i32,
    }
    unsafe extern "C" {
        fn mach_task_self() -> u32;
        fn task_info(task: u32, flavor: u32, info: *mut Basic, count: *mut u32) -> i32;
    }
    const MACH_TASK_BASIC_INFO: u32 = 20;
    let mut info = Basic::default();
    let mut count = (size_of::<Basic>() / 4) as u32;
    // SAFETY: `info` is as large as `count` says, and the call only writes into it.
    let status = unsafe { task_info(mach_task_self(), MACH_TASK_BASIC_INFO, &mut info, &mut count) };
    if status == 0 { info.resident_size } else { 0 }
}

#[cfg(target_os = "linux")]
pub fn resident() -> u64 {
    let pages = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok());
    pages.unwrap_or(0) * 4096
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn resident() -> u64 {
    0
}
