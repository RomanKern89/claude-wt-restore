//! Windowless helper started at Windows sign-in (HKCU Run key, opt-in via `install --at-logon`).
//! A console program started from the Run key would open a terminal window, so this one is built for
//! the Windows GUI subsystem and does the restore without any window of its own.
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(cwr::restore::cmd_logon());
}
