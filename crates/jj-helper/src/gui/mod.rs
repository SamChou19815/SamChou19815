//! Optional native macOS app (`jj-helper --gui`) alongside the terminal TUI.

use crate::jj::Jj;
use crate::stack::SubmitOptions;

pub struct Config {
    pub revset: String,
    pub remote: String,
    pub submit: SubmitOptions,
    pub merge_method: Option<String>,
    pub auto_fetch_minutes: u64,
    pub auto_rebase: bool,
    pub refresh_seconds: u64,
}

#[cfg(target_os = "macos")]
mod model;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac;

#[cfg(target_os = "macos")]
pub fn run(jj: Jj, cfg: Config) -> anyhow::Result<()> {
    mac::run(jj, cfg)
}

#[cfg(not(target_os = "macos"))]
pub fn run(jj: Jj, cfg: Config) -> anyhow::Result<()> {
    let _ = jj.repo;
    let _ = cfg.revset;
    let _ = cfg.remote;
    let _ = cfg.submit;
    let _ = cfg.merge_method;
    let _ = cfg.auto_fetch_minutes;
    let _ = cfg.auto_rebase;
    let _ = cfg.refresh_seconds;
    anyhow::bail!("--gui is only available on macOS; run jj-helper without --gui for the TUI")
}
