use libc::{c_char, c_int, pid_t};
use std::ffi::{CStr, CString};
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use std::ptr;

const EXIT_FATAL_SET_CLASSPATH: c_int = 3;
const EXIT_FATAL_FORK: c_int = 4;
const EXIT_FATAL_APP_PROCESS: c_int = 5;
const EXIT_FATAL_UID: c_int = 6;
const EXIT_FATAL_PM_PATH: c_int = 7;
const EXIT_FATAL_KILL: c_int = 9;
const EXIT_FATAL_BINDER_BLOCKED_BY_SELINUX: c_int = 10;
const PACKAGE_NAME: &str = "af.shizuku.plus.api";
const PACKAGE_NAME_DROPIN: &str = "moe.shizuku.privileged.api";
const SERVER_NAME: &str = "shizuku_plus_server";
const SERVER_CLASS_PATH: &str = "rikka.shizuku.server.ShizukuService";
const PROP_VALUE_MAX: usize = 92;

#[cfg(target_arch = "arm")]
const ABI: &str = "arm";
#[cfg(target_arch = "x86")]
const ABI: &str = "x86";
#[cfg(target_arch = "x86_64")]
const ABI: &str = "x86_64";
#[cfg(target_arch = "aarch64")]
const ABI: &str = "arm64";

extern "C" {
    fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
    fn __system_property_set(name: *const c_char, value: *const c_char) -> c_int;
    fn shizuku_selinux_init();
    fn shizuku_selinux_getcon(context: *mut *mut c_char) -> c_int;
    fn shizuku_selinux_check_access(
        source: *const c_char,
        target: *const c_char,
        class: *const c_char,
        permission: *const c_char,
        audit_data: *mut libc::c_void,
    ) -> c_int;
    fn shizuku_selinux_freecon(context: *mut c_char);
}

fn flush_stdout() {
    let _ = io::stdout().flush();
}

fn property(name: &str) -> Option<String> {
    let name = CString::new(name).ok()?;
    let mut value = [0 as c_char; PROP_VALUE_MAX + 1];
    let length = unsafe { __system_property_get(name.as_ptr(), value.as_mut_ptr()) };
    if length <= 0 {
        return None;
    }
    Some(unsafe { CStr::from_ptr(value.as_ptr()) }.to_string_lossy().into_owned())
}

fn set_property(name: &str, value: &str) -> bool {
    let (Ok(name), Ok(value)) = (CString::new(name), CString::new(value)) else {
        return false;
    };
    unsafe { __system_property_set(name.as_ptr(), value.as_ptr()) == 0 }
}

fn api_level() -> i32 {
    property("ro.build.version.sdk")
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0)
}

fn switch_cgroup() -> c_int {
    let pid = unsafe { libc::getpid() };
    for path in ["/acct", "/dev/cg2_bpf", "/sys/fs/cgroup"] {
        let path_c = CString::new(path).unwrap();
        if unsafe { crate::shizuku_cgroup_switch(path_c.as_ptr(), pid) } {
            println!("info: switch cgroup succeeded, cgroup in {path}");
            flush_stdout();
            return 0;
        }
    }

    if property("ro.config.per_app_memcg")
        .map(|value| !value.starts_with("false"))
        .unwrap_or(false)
    {
        let path = CString::new("/dev/memcg/apps").unwrap();
        if unsafe { crate::shizuku_cgroup_switch(path.as_ptr(), pid) } {
            println!("info: switch cgroup succeeded, cgroup in /dev/memcg/apps");
            flush_stdout();
            return 0;
        }
    }
    println!("warn: can't switch cgroup");
    flush_stdout();
    -1
}

fn check_selinux(source: &str, target: &CStr, class: &str, permission: &str, debuggable: bool) -> c_int {
    let source = CString::new(source).unwrap();
    let class = CString::new(class).unwrap();
    let permission = CString::new(permission).unwrap();
    let result = unsafe {
        shizuku_selinux_check_access(
            source.as_ptr(),
            target.as_ptr(),
            class.as_ptr(),
            permission.as_ptr(),
            ptr::null_mut(),
        )
    };
    if debuggable || result != 0 {
        println!(
            "info: selinux_check_access {} {} {} {}: {}",
            source.to_string_lossy(),
            target.to_string_lossy(),
            class.to_string_lossy(),
            permission.to_string_lossy(),
            result
        );
        flush_stdout();
    }
    result
}

fn run_server(dex_path: &str, main_class: &str, process_name: &str, debuggable: bool) -> ! {
    let dex_path_c = match CString::new(dex_path) {
        Ok(value) => value,
        Err(_) => unsafe { libc::exit(EXIT_FATAL_SET_CLASSPATH) },
    };
    if unsafe { libc::setenv(CString::new("CLASSPATH").unwrap().as_ptr(), dex_path_c.as_ptr(), 1) } != 0 {
        eprintln!("can't set CLASSPATH");
        unsafe { libc::exit(EXIT_FATAL_SET_CLASSPATH) }
    }

    let lib_path = Path::new(dex_path)
        .parent()
        .unwrap_or_else(|| Path::new("/"))
        .join("lib")
        .join(ABI);
    let lib_path = CString::new(lib_path.to_string_lossy().as_bytes()).unwrap();
    let java_class_path = CString::new(format!("-Djava.class.path={dex_path}")).unwrap();
    let shizuku_library_path =
        CString::new(format!("-Dshizuku.library.path={}", lib_path.to_string_lossy())).unwrap();
    let nice_name = CString::new(format!("--nice-name={process_name}")).unwrap();
    let main_class = CString::new(main_class).unwrap();

    let mut args = vec![
        CString::new("/system/bin/app_process").unwrap(),
        java_class_path,
        shizuku_library_path,
    ];
    if debuggable {
        let api = api_level();
        args.push(CString::new("-Xcompiler-option").unwrap());
        args.push(CString::new("--debuggable").unwrap());
        if api >= 30 {
            args.push(CString::new("-XjdwpProvider:adbconnection").unwrap());
            args.push(CString::new("-XjdwpOptions:suspend=n,server=y").unwrap());
        } else if api >= 28 {
            args.push(CString::new("-XjdwpProvider:internal").unwrap());
            args.push(CString::new("-XjdwpOptions:transport=dt_android_adb,suspend=n,server=y").unwrap());
        } else {
            args.push(CString::new("-agentlib:jdwp=transport=dt_android_adb,suspend=n,server=y").unwrap());
        }
    }
    args.push(CString::new("/system/bin").unwrap());
    args.push(nice_name);
    args.push(main_class);
    if debuggable {
        args.push(CString::new("--debug").unwrap());
    }
    let mut pointers: Vec<*const c_char> = args.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(ptr::null());

    println!("info: exec app_process");
    flush_stdout();
    unsafe {
        libc::execvp(pointers[0], pointers.as_ptr());
        libc::exit(EXIT_FATAL_APP_PROCESS);
    }
}

fn start_server(path: &str, main_class: &str, process_name: &str, debuggable: bool) -> ! {
    let mut fds = [0; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } < 0 {
        eprintln!("fatal: can't create pipe");
        unsafe { libc::exit(EXIT_FATAL_FORK) }
    }

    let pid = unsafe { libc::fork() };
    if pid < 0 {
        eprintln!("fatal: can't fork");
        unsafe { libc::close(fds[0]); libc::close(fds[1]); libc::exit(EXIT_FATAL_FORK) }
    }
    if pid == 0 {
        unsafe {
            libc::close(fds[0]);
            for signal in [libc::SIGHUP, libc::SIGPIPE, libc::SIGTERM, libc::SIGQUIT, libc::SIGTSTP] {
                libc::signal(signal, libc::SIG_IGN);
            }
            libc::setsid();
            switch_cgroup();
            libc::chdir(CString::new("/").unwrap().as_ptr());
            let null_fd = libc::open(CString::new("/dev/null").unwrap().as_ptr(), libc::O_RDWR);
            if null_fd >= 0 {
                libc::dup2(null_fd, libc::STDIN_FILENO);
                libc::dup2(null_fd, libc::STDOUT_FILENO);
                libc::dup2(null_fd, libc::STDERR_FILENO);
                if null_fd > libc::STDERR_FILENO {
                    libc::close(null_fd);
                }
            }
            let ready: u8 = 1;
            libc::write(fds[1], (&ready as *const u8).cast(), 1);
            libc::close(fds[1]);
        }
        run_server(path, main_class, process_name, debuggable);
    }

    unsafe {
        libc::close(fds[1]);
        let mut ready: u8 = 0;
        let mut poll_fd = libc::pollfd {
            fd: fds[0],
            events: libc::POLLIN,
            revents: 0,
        };
        let result = libc::poll(&mut poll_fd, 1, 5000);
        if result > 0 {
            libc::read(fds[0], (&mut ready as *mut u8).cast(), 1);
        } else if result == 0 {
            eprintln!("warn: starter timeout, server might not have started correctly");
        } else {
            eprintln!(
                "warn: poll failed: {}",
                io::Error::last_os_error()
            );
        }
        libc::close(fds[0]);

        if ready == 1 {
            println!("info: shizuku_server pid is {pid}");
            println!("info: shizuku_starter exit with 0");
            flush_stdout();
            libc::exit(libc::EXIT_SUCCESS);
        }
        eprintln!("fatal: shizuku_server failed to start");
        libc::exit(EXIT_FATAL_APP_PROCESS);
    }
}

extern "C" fn kill_old_server(pid: pid_t) {
    unsafe {
    if pid == libc::getpid() {
        return;
    }
    let mut name = [0 as c_char; 1024];
    if crate::shizuku_get_proc_name(pid, name.as_mut_ptr(), name.len()) != 0 {
        return;
    }
    if CStr::from_ptr(name.as_ptr()).to_bytes() != SERVER_NAME.as_bytes() {
        return;
    }
    if libc::kill(pid, libc::SIGKILL) == 0 {
        println!("info: killed {pid} ({SERVER_NAME})");
    } else if io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) {
        eprintln!("fatal: can't kill {pid}, please try to stop existing Shizuku from app first.");
        libc::exit(EXIT_FATAL_KILL);
    } else {
        println!("warn: failed to kill {pid} ({SERVER_NAME})");
    }
    }
}

fn resolve_apk_path(args: &[String], argv0: &str) -> Option<String> {
    if let Some(path) = args.iter().find_map(|arg| arg.strip_prefix("--apk=")) {
        if unsafe { libc::access(CString::new(path).ok()?.as_ptr(), libc::R_OK) } == 0 {
            println!("info: use apk path from argv");
            flush_stdout();
            return Some(path.to_owned());
        }
    }

    let mut exe = [0 as c_char; 4096];
    let exe_path = unsafe {
        let length = libc::readlink(
            CString::new("/proc/self/exe").unwrap().as_ptr(),
            exe.as_mut_ptr(),
            exe.len() - 1,
        );
        if length > 0 {
            exe[length as usize] = 0;
            Some(CStr::from_ptr(exe.as_ptr()).to_string_lossy().into_owned())
        } else {
            None
        }
    };
    if let Some(mut directory) = exe_path {
        for _ in 0..3 {
            if let Some(index) = directory.rfind('/') {
                directory.truncate(index);
            } else {
                directory.clear();
                break;
            }
        }
        if !directory.is_empty() {
            let candidate = format!("{directory}/base.apk");
            if let Ok(candidate_c) = CString::new(candidate.as_str()) {
                if unsafe { libc::access(candidate_c.as_ptr(), libc::R_OK) } == 0 {
                    println!("info: use apk the starter shipped in");
                    flush_stdout();
                    return Some(candidate);
                }
            }
        }
    }

    for package in [PACKAGE_NAME, PACKAGE_NAME_DROPIN] {
        let output = Command::new("pm").arg("path").arg(package).output();
        let Ok(output) = output else { continue };
        let line = String::from_utf8_lossy(&output.stdout);
        let line = line.lines().next().unwrap_or("").trim();
        if let Some(path) = line.strip_prefix("package:") {
            if !path.is_empty() {
                return Some(path.to_owned());
            }
        }
    }
    let _ = argv0;
    None
}

#[no_mangle]
pub unsafe extern "C" fn shizuku_starter_main(argc: c_int, argv: *const *const c_char, debuggable: c_int) -> c_int {
    let mut args = Vec::new();
    if !argv.is_null() && argc > 0 {
        for index in 0..argc as isize {
            let value = *argv.offset(index);
            if value.is_null() {
                break;
            }
            args.push(CStr::from_ptr(value).to_string_lossy().into_owned());
        }
    }
    let argv0 = args.first().map(String::as_str).unwrap_or("");

    let uid = libc::getuid();
    if uid != 0 && uid != 1000 && uid != 2000 {
        eprintln!("fatal: run Shizuku from non root/system/adb user (uid={uid}).");
        return EXIT_FATAL_UID;
    }

    shizuku_selinux_init();
    switch_cgroup();

    let enable_tcp = args.iter().skip(1).any(|arg| arg == "--tcp" || arg == "--tcpip");
    if uid == 2000 {
        let persist_port = property("persist.adb.tcp.port")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(0);
        if enable_tcp || persist_port > 0 {
            let target_port = if persist_port > 0 { persist_port } else { 5555 };
            let target = target_port.to_string();
            if persist_port != target_port {
                println!("info: configuring adbd persistent TCP mode (port {target})...");
                flush_stdout();
                set_property("persist.adb.tcp.port", &target);
            }
            let active_port = property("service.adb.tcp.port")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(0);
            if active_port != target_port {
                println!("info: configuring adbd active TCP mode (port {target})...");
                flush_stdout();
                set_property("service.adb.tcp.port", &target);
            }
        }
    }

    if uid == 0 || uid == 1000 {
        if api_level() >= 29 {
            println!("info: switching mount namespace to init...");
            flush_stdout();
            crate::shizuku_switch_mnt_ns(1);
        }
    }

    if uid == 0 || uid == 1000 {
        let mut context: *mut c_char = ptr::null_mut();
        if shizuku_selinux_getcon(&mut context) == 0 && !context.is_null() {
            let target = CStr::from_ptr(context);
            let mut result = 0;
            result |= check_selinux("u:r:untrusted_app:s0", target, "binder", "call", debuggable != 0);
            result |= check_selinux("u:r:untrusted_app:s0", target, "binder", "transfer", debuggable != 0);
            if result != 0 {
                eprintln!(
                    "fatal: the su you are using does not allow app (u:r:untrusted_app:s0) to connect to su ({}) with binder.",
                    target.to_string_lossy()
                );
                shizuku_selinux_freecon(context);
                return EXIT_FATAL_BINDER_BLOCKED_BY_SELINUX;
            }
            shizuku_selinux_freecon(context);
        }
    }

    println!("info: starter begin");
    flush_stdout();
    println!("info: killing old process...");
    flush_stdout();
    crate::shizuku_foreach_proc(Some(kill_old_server));

    let apk_path = resolve_apk_path(&args, argv0);
    let Some(apk_path) = apk_path else {
        eprintln!("fatal: can't get path of manager");
        return EXIT_FATAL_PM_PATH;
    };

    println!("info: apk path is {apk_path}");
    let Ok(apk_path_c) = CString::new(apk_path.as_str()) else {
        eprintln!("fatal: invalid manager APK path");
        return EXIT_FATAL_PM_PATH;
    };
    if libc::access(apk_path_c.as_ptr(), libc::R_OK) != 0 {
        eprintln!("fatal: can't access manager {apk_path}");
        return EXIT_FATAL_PM_PATH;
    }

    println!("info: starting server...");
    flush_stdout();
    start_server(&apk_path, SERVER_CLASS_PATH, SERVER_NAME, debuggable != 0);
}
