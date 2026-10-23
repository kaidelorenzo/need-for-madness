//! Headless server application: discovery, rooms, and independent race authorities.
pub mod application;
mod handoff;
mod room;
mod service;
pub use service::Service;
