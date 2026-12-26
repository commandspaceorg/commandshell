// https://docs.rs/sysinfo/latest/sysinfo/struct.System.html#method.refresh_processes

use cba::{_trace, wbog};
use std::sync::{LazyLock, Mutex};
use sysinfo::System;

pub fn have(cmd: &str) -> bool {
    which::which(cmd).is_ok()
}

#[derive(Debug)]
pub struct HostInfo {
    pub host: Option<String>,
    pub arch: String,
    pub os: &'static str,
    pub distro: Option<String>,
    pub kernel: String,
}

/// (eg. x86, amd64, aarch64, ...).
pub static HOST_INFO: LazyLock<HostInfo> = LazyLock::new(|| {
    let ret = HostInfo {
        host: System::host_name().ok(),
        arch: System::cpu_arch(),
        os: std::env::consts::OS,
        distro: System::name().ok(),
        kernel: System::kernel_version().unwrap_or_default().to_lowercase(),
    };

    if ret.host.is_none() {
        wbog!("Host name could not be determined");
    }
    if ret.distro.is_none() {
        wbog!("Distro name could not be determined");
    }

    _trace!(ret);
    ret
});

// waiting for nightly get_mut
pub static SYSTEM: LazyLock<Mutex<System>> =
    LazyLock::new(|| Mutex::new(System::new().expect("failed to initialize `System`")));
