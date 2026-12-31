//! Cuts this process, and every child it starts, off from the network.
//! There is no way to undo it: only starting a new process does.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;

/// Everything stays allowed except networking. `network*` covers local sockets
/// too, which matters: DNS goes through one. The two services listed after it
/// would otherwise make requests on our behalf.
#[cfg(target_os = "macos")]
const PROFILE: &std::ffi::CStr = c"(version 1)(allow default)(deny network*)\
(deny mach-lookup (global-name \"com.apple.nsurlsessiond\")(global-name \"com.apple.dnssd.service\"))";

#[cfg(target_os = "macos")]
pub fn engage() -> Result<(), String> {
    use std::ffi::{c_char, c_int, CStr};
    extern "C" {
        fn sandbox_init_with_parameters(
            profile: *const c_char,
            flags: u64,
            params: *const *const c_char,
            error: *mut *mut c_char,
        ) -> c_int;
    }
    let mut error: *mut c_char = std::ptr::null_mut();
    let rc = unsafe {
        sandbox_init_with_parameters(PROFILE.as_ptr(), 0, std::ptr::null(), &mut error)
    };
    if rc == 0 {
        return Ok(());
    }
    let why = if error.is_null() {
        "unknown error".into()
    } else {
        unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned()
    };
    Err(format!("macOS refused the network lock: {why}"))
}

/// Refuses internet sockets. Local desktop sockets (Wayland, X11, D-Bus) stay open.
/// io_uring is refused too because it can open sockets without calling `socket`.
#[cfg(target_os = "linux")]
pub fn engage() -> Result<(), String> {
    use seccompiler::*;
    let family = |f: i32| -> Result<SeccompRule, BackendError> {
        SeccompRule::new(vec![SeccompCondition::new(
            0,
            SeccompCmpArgLen::Dword,
            SeccompCmpOp::Eq,
            f as u64,
        )?])
    };
    let build = || -> Result<BpfProgram, Box<dyn std::error::Error>> {
        let sockets = [libc::AF_INET, libc::AF_INET6, libc::AF_PACKET, libc::AF_VSOCK]
            .into_iter()
            .map(family)
            .collect::<Result<Vec<_>, _>>()?;
        let rules = [
            (libc::SYS_socket, sockets),
            (libc::SYS_io_uring_setup, vec![]),
        ]
        .into_iter()
        .collect();
        let filter = SeccompFilter::new(
            rules,
            SeccompAction::Allow,
            SeccompAction::Errno(libc::EPERM as u32),
            std::env::consts::ARCH.try_into()?,
        )?;
        Ok(filter.try_into()?)
    };
    let program = build().map_err(|e| e.to_string())?;
    apply_filter_all_threads(&program).map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn engage() -> Result<(), String> {
    Err("There is no network lock for this system yet, so Berkelium Dive will not start.".into())
}

pub struct Probe {
    pub name: &'static str,
    pub blocked: bool,
    pub detail: String,
}

/// Tries to get out, every way we know. Run it after `engage`.
pub fn probe() -> Vec<Probe> {
    let wait = Duration::from_secs(4);
    let result = |name, r: Result<String, String>| match r {
        Ok(detail) => Probe { name, blocked: false, detail },
        Err(detail) => Probe { name, blocked: true, detail },
    };
    let tcp = |a: &str| {
        let addr: SocketAddr = a.parse().expect("literal address");
        TcpStream::connect_timeout(&addr, wait).map(|_| "connected".into()).map_err(|e| e.to_string())
    };
    let udp = || -> std::io::Result<String> {
        UdpSocket::bind("0.0.0.0:0")?.send_to(b"x", "1.1.1.1:53")?;
        Ok("sent".into())
    };
    let dns = || ("example.com", 443).to_socket_addrs().map(|_| "resolved".into()).map_err(|e| e.to_string());
    let child = || match std::process::Command::new("curl")
        .args(["-s", "-m", "4", "-o", "/dev/null", "https://1.1.1.1"])
        .status()
    {
        Ok(s) if s.success() => Ok("connected".into()),
        Ok(s) => Err(s.to_string()),
        Err(e) => Err(e.to_string()),
    };
    vec![
        result("Internet (TCP)", tcp("1.1.1.1:443")),
        result("Internet (UDP)", udp().map_err(|e| e.to_string())),
        result("Name lookup (DNS)", dns()),
        result("Child program (curl)", child()),
    ]
}
