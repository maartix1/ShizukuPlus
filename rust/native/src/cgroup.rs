use libc::{c_char, c_int};
use std::ffi::{CStr, CString};

#[no_mangle]
pub unsafe extern "C" fn shizuku_cgroup_switch(path: *const c_char, pid: c_int) -> bool {
    if path.is_null() {
        return false;
    }
    let base = CStr::from_ptr(path).to_string_lossy();
    let Ok(file) = CString::new(format!("{base}/cgroup.procs")) else {
        return false;
    };
    let fd = libc::open(
        file.as_ptr(),
        libc::O_WRONLY | libc::O_APPEND | libc::O_CLOEXEC,
    );
    if fd < 0 {
        return false;
    }
    let contents = format!("{pid}\n");
    let bytes = contents.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let written = libc::write(fd, bytes[offset..].as_ptr().cast(), bytes.len() - offset);
        if written < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            libc::close(fd);
            return false;
        }
        if written == 0 {
            libc::close(fd);
            return false;
        }
        offset += written as usize;
    }
    libc::close(fd);
    true
}
