//! An explicit, bounded invitation to pair. Guest confirmation is scoped to the invitation.
use crate::radio::{Event, HostPairing, PairingRequest, gatt::pairing::linux::host_agent};
pub(in crate::radio::gatt) type HostCommand = Option<Sender<PairingRequest>>;
use async_channel::{Receiver, Sender};
use futures::FutureExt;
use std::{
    io,
    time::{Duration, Instant},
};

const SECONDS: u32 = 120;

trait Policy {
    async fn enabled(&self) -> bluer::Result<bool>;
    async fn timeout(&self) -> bluer::Result<u32>;
    async fn set_enabled(&self, value: bool) -> bluer::Result<()>;
    async fn set_timeout(&self, seconds: u32) -> bluer::Result<()>;
}
impl Policy for bluer::Adapter {
    async fn enabled(&self) -> bluer::Result<bool> {
        self.is_pairable().await
    }
    async fn timeout(&self) -> bluer::Result<u32> {
        self.pairable_timeout().await
    }
    async fn set_enabled(&self, value: bool) -> bluer::Result<()> {
        self.set_pairable(value).await
    }
    async fn set_timeout(&self, seconds: u32) -> bluer::Result<()> {
        self.set_pairable_timeout(seconds).await
    }
}

struct Window {
    previous: u32,
    deadline: Instant,
}

async fn open(adapter: &impl Policy) -> bluer::Result<Option<Window>> {
    if adapter.enabled().await? {
        return Ok(None);
    }
    // Arm the system timeout before enabling pairing. Even an abrupt exit
    // must not leave an adapter with an unlimited pairing window.
    let previous = adapter.timeout().await?;
    adapter.set_timeout(SECONDS).await?;
    if let Err(error) = adapter.set_enabled(true).await {
        if matches!(adapter.enabled().await, Ok(false))
            && let Err(restore) = restore_timeout(adapter, previous).await
        {
            tracing::warn!(%restore, "Could not restore Bluetooth pairing timeout");
        }
        return Err(error);
    }
    Ok(Some(Window {
        previous,
        deadline: Instant::now() + Duration::from_secs(u64::from(SECONDS)),
    }))
}

async fn restore_timeout(adapter: &impl Policy, previous: u32) -> bluer::Result<()> {
    if previous != SECONDS && adapter.timeout().await? == SECONDS {
        adapter.set_timeout(previous).await?;
    }
    Ok(())
}

async fn close(adapter: &impl Policy, window: &mut Option<Window>) -> bluer::Result<()> {
    if let Some(saved) = window.as_ref() {
        // Respect another settings application's subsequent policy changes.
        if adapter.timeout().await? == SECONDS {
            if adapter.enabled().await? {
                adapter.set_enabled(false).await?;
            }
            restore_timeout(adapter, saved.previous).await?;
        }
        *window = None;
    }
    Ok(())
}

pub(super) fn start(
    adapter: bluer::Adapter,
    events: Sender<Event>,
) -> io::Result<Sender<HostCommand>> {
    let (tx, rx) = async_channel::bounded(1);
    // Dropping the last sender requests cleanup. Do not cancel an in-flight
    // D-Bus write when leaving the lobby.
    nfm_runtime::spawn(async move { monitor(adapter, events, rx).await })?.forget();
    Ok(tx)
}

async fn monitor(adapter: bluer::Adapter, events: Sender<Event>, commands: Receiver<HostCommand>) {
    let mut agent = None;
    let mut window = None;
    let mut last = None;
    let mut failed = false;
    loop {
        let status = match adapter.enabled().await {
            Ok(true) if window.is_some() => HostPairing::Temporary,
            Ok(true) => HostPairing::Allowed,
            Ok(false) if !failed => HostPairing::Blocked,
            Ok(false) => HostPairing::Failed,
            Err(error) => {
                if last != Some(HostPairing::Failed) {
                    tracing::warn!(%error, "Cannot read BlueZ pairing policy");
                }
                HostPairing::Failed
            }
        };
        if last != Some(status) {
            tracing::info!(?status, "Linux host Bluetooth pairing availability");
            if events.send(Event::HostPairing(status)).await.is_err() {
                break;
            }
            last = Some(status);
        }
        let command = futures::select! {
            command = commands.recv().fuse() => match command {
                Ok(value) if !commands.is_closed() => value,
                _ => break,
            },
            () = nfm_runtime::sleep(Duration::from_secs(1)).fuse() => {
                if !window.as_ref().is_some_and(|w: &Window| status != HostPairing::Temporary || Instant::now() >= w.deadline)
                    && !agent.as_ref().is_some_and(crate::radio::gatt::pairing::linux::HostAgent::closed) {
                    continue;
                }
                None
            }
        };
        let result = if let Some(prompts) = command {
            if window.is_some() || prompts.is_closed() {
                continue;
            }
            match open(&adapter).await {
                Ok(Some(new)) => {
                    window = Some(new);
                    match host_agent(&adapter, prompts).await {
                        Ok(handler) => {
                            agent = Some(handler);
                            Ok(())
                        }
                        Err(error) => {
                            if let Err(restore) = close(&adapter, &mut window).await {
                                tracing::warn!(%restore, "Could not restore pairing policy after agent failure");
                            }
                            Err(error)
                        }
                    }
                }
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            }
        } else {
            drop(agent.take());
            close(&adapter, &mut window).await
        };
        failed = result.is_err();
        if let Err(error) = result {
            tracing::warn!(%error, "Cannot change Bluetooth pairing availability");
        }
    }
    drop(agent);
    if window.is_some() {
        match close(&adapter, &mut window).await {
            Ok(()) => tracing::info!("Released temporary Bluetooth pairing window"),
            Err(error) => {
                tracing::warn!(%error, "Could not close temporary Bluetooth pairing window");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct Fake {
        enabled: Cell<bool>,
        timeout: Cell<u32>,
        reject: Cell<bool>,
    }
    #[allow(
        clippy::unused_async_trait_impl,
        reason = "The in-memory adapter completes D-Bus operations synchronously"
    )]
    impl Policy for Fake {
        async fn enabled(&self) -> bluer::Result<bool> {
            Ok(self.enabled.get())
        }
        async fn timeout(&self) -> bluer::Result<u32> {
            Ok(self.timeout.get())
        }
        async fn set_enabled(&self, value: bool) -> bluer::Result<()> {
            assert_eq!(self.timeout.get(), SECONDS);
            if self.reject.get() {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
            }
            self.enabled.set(value);
            Ok(())
        }
        async fn set_timeout(&self, seconds: u32) -> bluer::Result<()> {
            assert!(!self.enabled.get());
            self.timeout.set(seconds);
            Ok(())
        }
    }

    #[test]
    fn only_restore_timeouts_we_still_own() {
        futures::executor::block_on(async {
            let adapter = Fake::default();
            adapter.enabled.set(true);
            assert!(open(&adapter).await.unwrap().is_none());
            adapter.enabled.set(false);
            adapter.reject.set(true);
            assert!(open(&adapter).await.is_err());
            assert_eq!(adapter.timeout.get(), 0);
            adapter.reject.set(false);
            for previous in [0, 60, SECONDS] {
                adapter.timeout.set(previous);
                let mut window = open(&adapter).await.unwrap();
                assert!(adapter.enabled.get());
                close(&adapter, &mut window).await.unwrap();
                assert!(!adapter.enabled.get());
                assert_eq!(adapter.timeout.get(), previous);
            }
            let mut window = open(&adapter).await.unwrap();
            adapter.timeout.set(300);
            close(&adapter, &mut window).await.unwrap();
            assert_eq!(adapter.timeout.get(), 300);
            assert!(adapter.enabled.get());
        });
    }

    #[test]
    #[ignore = "temporarily allows incoming pairing on the default BlueZ adapter"]
    fn bluez_pairing_window_restores_policy_on_lobby_exit() {
        assert_eq!(std::env::var("NFM_TEST_ALLOW_PAIRING").as_deref(), Ok("1"));
        nfm_runtime::block_on(async {
            let session = bluer::Session::new().await.unwrap();
            let adapter = session.default_adapter().await.unwrap();
            assert!(!adapter.enabled().await.unwrap());
            let previous = adapter.timeout().await.unwrap();
            let (tx, rx) = async_channel::bounded(4);
            let (commands, input) = async_channel::bounded(1);
            let (prompts, _requests) = async_channel::bounded(1);
            let observer = async {
                assert!(matches!(
                    rx.recv().await,
                    Ok(Event::HostPairing(HostPairing::Blocked))
                ));
                commands.send(Some(prompts)).await.unwrap();
                let reply = rx.recv().await;
                drop(commands);
                reply
            };
            let ((), reply) = futures::join!(monitor(adapter.clone(), tx, input), observer);
            assert!(!adapter.enabled().await.unwrap());
            assert_eq!(adapter.timeout().await.unwrap(), previous);
            assert!(
                matches!(reply, Ok(Event::HostPairing(HostPairing::Temporary))),
                "{reply:?}"
            );
        })
        .unwrap();
    }
}
