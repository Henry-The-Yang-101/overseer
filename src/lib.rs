pub mod agents;
pub mod app;
pub mod caffeinate;
pub mod config;
pub mod control;
#[cfg(target_os = "macos")]
mod logi;
pub mod metrics;
pub mod motion;
pub mod now_playing;
pub mod ui;

pub mod audio;
mod trends;
