//! Serialize native association through teardown, including late completion after Back.
use super::Details;
use futures::{channel::oneshot, lock::Mutex};
use std::{io, net::IpAddr, time::Duration};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod native;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod native;

pub(super) static ADAPTER: Mutex<()> = Mutex::new(());

struct Lease(Option<(native::Link, futures::lock::MutexGuard<'static, ()>)>);
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some((link, guard)) = self.0.take()
            && let Ok(task) = nfm_runtime::spawn_blocking(move || {
                let _guard = guard;
                link.disconnect();
            })
        {
            task.forget();
        }
    }
}

pub(super) async fn join(details: &Details) -> io::Result<(impl Send + 'static, IpAddr)> {
    let IpAddr::V4(host) = details.endpoint.ip() else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    let guard = ADAPTER.lock().await;
    #[cfg(target_os = "macos")]
    native::authorize().await?;
    let credentials = details.credentials.clone();
    let (cancel, _lifetime) = oneshot::channel::<()>();
    // Native association may block past cancellation. Its result owns cleanup
    // even if the menu has already dropped the receiving task.
    let lease = nfm_runtime::spawn_blocking(move || {
        let link = native::connect(&credentials, &cancel)?;
        Ok::<_, io::Error>(Lease(Some((link, guard))))
    })?
    .await??;
    let link = &lease.0.as_ref().unwrap().0;
    // Association can precede DHCP. Check the selected interface, since
    // another adapter may already have an address on a similar subnet.
    loop {
        for interface in if_addrs::get_if_addrs()? {
            if link.matches(&interface)
                && let if_addrs::IfAddr::V4(v4) = interface.addr
                && super::on_subnet(v4.ip, v4.prefixlen, host)
            {
                return Ok((lease, IpAddr::V4(v4.ip)));
            }
        }
        nfm_runtime::sleep(Duration::from_millis(150)).await;
    }
}
