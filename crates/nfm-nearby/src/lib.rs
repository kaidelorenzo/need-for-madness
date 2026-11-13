//! Nearby discovery and native link setup. No simulation, content trust or rollback state.
pub mod lan;

pub mod radio;

pub mod direct;

pub mod bootstrap;
#[cfg(target_os = "linux")]
pub mod wifi;
