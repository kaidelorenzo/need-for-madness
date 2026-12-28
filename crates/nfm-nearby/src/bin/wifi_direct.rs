//! The system service is built only for the optional Linux helper package.
#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    nfm_runtime::block_on(nfm_nearby::direct::linux::broker::serve())?
}
#[cfg(not(target_os = "linux"))]
fn main() {}
