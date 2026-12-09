use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::Path};

type Hwnd = isize;
type Handle = isize;

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(Hwnd, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(window: Hwnd, pid: *mut u32) -> u32;
    fn IsWindowVisible(window: Hwnd) -> i32;
    fn IsIconic(window: Hwnd) -> i32;
    fn ShowWindowAsync(window: Hwnd, command: i32) -> i32;
    fn SetForegroundWindow(window: Hwnd) -> i32;
    fn GetForegroundWindow() -> Hwnd;
}
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn QueryFullProcessImageNameW(process: Handle, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

fn same_executable(pid: u32, expected: &Path) -> bool {
    unsafe {
        // PROCESS_QUERY_LIMITED_INFORMATION does not grant memory or termination access.
        let handle = OpenProcess(0x1000, 0, pid);
        if handle == 0 { return false; }
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        if ok == 0 { return false; }
        let actual = OsString::from_wide(&path[..length as usize]);
        match (std::fs::canonicalize(Path::new(&actual)), std::fs::canonicalize(expected)) {
            (Ok(actual), Ok(expected)) => actual == expected,
            _ => false,
        }
    }
}

struct Search<'a> {
    pids: &'a [u32],
    expected: &'a Path,
    window: Hwnd,
}

unsafe extern "system" fn find_window(window: Hwnd, data: isize) -> i32 {
    let search = &mut *(data as *mut Search<'_>);
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    if search.pids.contains(&pid) && IsWindowVisible(window) != 0 && same_executable(pid, search.expected) {
        search.window = window;
        return 0;
    }
    1
}

pub fn focus_existing(pids: &[u32], expected: &Path) -> bool {
    if pids.is_empty() { return false; }
    let mut search = Search { pids, expected, window: 0 };
    unsafe {
        EnumWindows(find_window, (&mut search as *mut Search<'_>) as isize);
        let window = search.window;
        if window == 0 { return false; }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if !pids.contains(&pid) || !same_executable(pid, expected) { return false; }
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, 9); // SW_RESTORE
        }
        SetForegroundWindow(window);
        GetForegroundWindow() == window
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn process_identity_checks_the_actual_executable() {
        let own = std::env::current_exe().unwrap();
        assert!(same_executable(std::process::id(), &own));
        assert!(!same_executable(std::process::id(), &own.with_file_name("nonexistent.exe")));
        assert!(!focus_existing(&[], &own));
    }
}
