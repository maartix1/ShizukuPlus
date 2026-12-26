use libc::{c_char, c_int, pid_t, size_t, ssize_t};
use std::ffi::{CStr, CString};
use std::fs;
use std::ptr;

#[no_mangle]
pub unsafe extern "C" fn shizuku_fdgets(buf: *mut c_char, size: size_t, fd: c_int) -> ssize_t {
    if buf.is_null() || size == 0 {
        return -1;
    }
    *buf = 0;
    let mut result;
    loop {
        result = libc::read(fd, buf.cast(), size.saturating_sub(1));
        if result >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            break;
        }
    }
    if result < 0 {
        return -1;
    }
    *buf.add(result as usize) = 0;
    result
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_get_proc_name(pid: c_int, name: *mut c_char, size: size_t) -> c_int {
    if name.is_null() || size == 0 {
        return 1;
    }
    let path = format!("/proc/{pid}/cmdline");
    let Ok(path) = CString::new(path) else { return 1 };
    let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
    if fd < 0 {
        return 1;
    }
    let _ = shizuku_fdgets(name, size, fd);
    libc::close(fd);
    0
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_is_num(value: *const c_char) -> c_int {
    if value.is_null() {
        return 0;
    }
    CStr::from_ptr(value)
        .to_bytes()
        .iter()
        .all(u8::is_ascii_digit) as c_int
}

unsafe fn copy_fd(src: c_int, dst: c_int) -> c_int {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = libc::read(src, buffer.as_mut_ptr().cast(), buffer.len());
        if count == 0 {
            return 0;
        }
        if count < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return -1;
        }
        let mut written = 0usize;
        while written < count as usize {
            let result = libc::write(dst, buffer[written..].as_ptr().cast(), count as usize - written);
            if result < 0 {
                if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return -1;
            }
            if result == 0 {
                return -1;
            }
            written += result as usize;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_copyfileat(
    src_dir: c_int,
    src_path: *const c_char,
    dst_dir: c_int,
    dst_path: *const c_char,
) -> c_int {
    if src_path.is_null() || dst_path.is_null() {
        return -1;
    }
    let src = libc::openat(src_dir, src_path, libc::O_RDONLY | libc::O_CLOEXEC);
    if src < 0 {
        return -1;
    }
    let mut stat: libc::stat = std::mem::zeroed();
    if libc::fstat(src, &mut stat) != 0 {
        libc::close(src);
        return -1;
    }
    let dst = libc::openat(
        dst_dir,
        dst_path,
        libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
        stat.st_mode,
    );
    if dst < 0 {
        libc::close(src);
        return -1;
    }
    let result = copy_fd(src, dst);
    libc::close(src);
    libc::close(dst);
    if result != 0 {
        libc::unlinkat(dst_dir, dst_path, 0);
    }
    result
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_copyfile(src_path: *const c_char, dst_path: *const c_char) -> c_int {
    shizuku_copyfileat(libc::AT_FDCWD, src_path, libc::AT_FDCWD, dst_path)
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_memsearch(
    start: usize,
    end: usize,
    value: *const libc::c_void,
    size: size_t,
) -> usize {
    if value.is_null() || size == 0 || start >= end {
        return 0;
    }
    let Some(last) = end.checked_sub(size) else { return 0 };
    if start > last {
        return 0;
    }
    let needle = std::slice::from_raw_parts(value.cast::<u8>(), size);
    let mut cursor = start;
    while cursor <= last {
        if std::slice::from_raw_parts(cursor as *const u8, size) == needle {
            return cursor;
        }
        cursor += 1;
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_switch_mnt_ns(pid: c_int) -> c_int {
    let path = format!("/proc/{pid}/ns/mnt");
    let Ok(path) = CString::new(path) else { return -1 };
    let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
    if fd < 0 {
        return -1;
    }
    let result = libc::setns(fd, 0);
    libc::close(fd);
    result
}

#[no_mangle]
pub extern "C" fn shizuku_foreach_proc(callback: Option<extern "C" fn(pid_t)>) {
    let Some(callback) = callback else { return };
    let Ok(entries) = fs::read_dir("/proc") else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        if let Ok(pid) = name.parse::<pid_t>() {
            callback(pid);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_trim(value: *mut c_char) -> *mut c_char {
    if value.is_null() {
        return ptr::null_mut();
    }
    let length = libc::strlen(value);
    let bytes = std::slice::from_raw_parts_mut(value.cast::<u8>(), length + 1);
    let start = bytes[..length]
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(length);
    let end = bytes[..length]
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map(|index| index + 1)
        .unwrap_or(start);
    let new_len = end.saturating_sub(start);
    ptr::copy(bytes.as_ptr().add(start), bytes.as_mut_ptr(), new_len);
    bytes[new_len] = 0;
    value
}
