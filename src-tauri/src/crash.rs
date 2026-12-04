//! Crash capture: when Bloom's own process faults, write a minidump next to
//! the diagnostics log and record the exception code and faulting module.
//!
//! Windows Error Reporting can be off (and its LocalDumps key needs admin), so
//! without this a native crash leaves nothing but the watchdog's exit code.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HMODULE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE,
};
use windows::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, MiniDumpWithIndirectlyReferencedMemory, MiniDumpWithThreadInfo,
    MiniDumpWithUnloadedModules, MiniDumpWriteDump, SetUnhandledExceptionFilter,
    EXCEPTION_POINTERS, MINIDUMP_EXCEPTION_INFORMATION, MINIDUMP_TYPE,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
};

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
/// Fail-fast codes skip the unhandled-exception filter, so a vectored handler
/// catches them on first chance (heap corruption, stack buffer overrun).
const STATUS_HEAP_CORRUPTION: i32 = 0xC000_0374_u32 as i32;
const STATUS_STACK_BUFFER_OVERRUN: i32 = 0xC000_0409_u32 as i32;
const MAX_DUMPS: usize = 3;

/// Prebuilt NUL-terminated dump path: no allocation while the heap is suspect.
static DUMP_PATH: OnceLock<(PathBuf, Vec<u16>)> = OnceLock::new();
static HANDLED: AtomicBool = AtomicBool::new(false);

pub fn install() {
    let Some(local_data) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let directory = PathBuf::from(local_data)
        .join("com.sehaz.bloom")
        .join("crashes");
    if std::fs::create_dir_all(&directory).is_err() {
        return;
    }
    prune_old_dumps(&directory);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let path = directory.join(format!("bloom-{stamp}-{}.dmp", std::process::id()));
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let _ = DUMP_PATH.set((path, wide));
    unsafe {
        AddVectoredExceptionHandler(1, Some(vectored_handler));
        SetUnhandledExceptionFilter(Some(unhandled_filter));
    }
}

/// Keeps the newest few dumps; each can be tens of MB.
fn prune_old_dumps(directory: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut dumps: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "dmp"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    dumps.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    for (_, path) in dumps.into_iter().skip(MAX_DUMPS - 1) {
        let _ = std::fs::remove_file(path);
    }
}

unsafe extern "system" fn vectored_handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    let code = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) }
        .map(|r| r.ExceptionCode.0)
        .unwrap_or_default();
    if code == STATUS_HEAP_CORRUPTION || code == STATUS_STACK_BUFFER_OVERRUN {
        unsafe { capture(info) };
    }
    EXCEPTION_CONTINUE_SEARCH
}

unsafe extern "system" fn unhandled_filter(info: *const EXCEPTION_POINTERS) -> i32 {
    unsafe { capture(info.cast_mut()) };
    EXCEPTION_CONTINUE_SEARCH
}

unsafe fn capture(info: *mut EXCEPTION_POINTERS) {
    if HANDLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some((path, wide)) = DUMP_PATH.get() else {
        return;
    };
    let (code, address) = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) }
        .map(|r| (r.ExceptionCode.0 as u32, r.ExceptionAddress as usize))
        .unwrap_or_default();

    // Dump first: it allocates nothing on Bloom's heap.
    let written = unsafe {
        match CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) {
            Ok(file) => {
                let exception = MINIDUMP_EXCEPTION_INFORMATION {
                    ThreadId: GetCurrentThreadId(),
                    ExceptionPointers: info,
                    ClientPointers: false.into(),
                };
                let kind = MINIDUMP_TYPE(
                    MiniDumpWithIndirectlyReferencedMemory.0
                        | MiniDumpWithThreadInfo.0
                        | MiniDumpWithUnloadedModules.0,
                );
                let ok = MiniDumpWriteDump(
                    GetCurrentProcess(),
                    GetCurrentProcessId(),
                    file,
                    kind,
                    Some(&exception),
                    None,
                    None,
                )
                .is_ok();
                let _ = CloseHandle(file);
                ok
            }
            Err(_) => false,
        }
    };

    let (module, offset) = unsafe { module_of(address) };
    crate::diagnostics::record(
        "crash",
        &format!(
            "code=0x{code:08X} module={module}+0x{offset:X} dump={}",
            if written {
                path.display().to_string()
            } else {
                "failed".into()
            }
        ),
    );
}

unsafe fn module_of(address: usize) -> (String, usize) {
    let mut module = HMODULE::default();
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(address as *const u16),
            &mut module,
        )
    }
    .is_ok();
    if !found {
        return ("?".into(), address);
    }
    let mut buf = [0u16; 512];
    let len = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    let path = String::from_utf16_lossy(&buf[..len]);
    let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
    (name, address.wrapping_sub(module.0 as usize))
}
