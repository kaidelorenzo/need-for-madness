//! The host lobby owns a renewable, time-limited `BlueZ` pairing window.
use crate::radio::{Event, HostPairing, PairingRequest, gatt::pairing::linux::host_agent};
pub(in crate::radio::gatt) type HostCommand = Option<Sender<PairingRequest>>;
use async_channel::{Receiver, Sender};
use futures::FutureExt;
use std::{
    io,
    time::{Duration, Instant},
};

const SECONDS: u32 = 120;
const RENEW_MARGIN: u32 = 30;
const RENEW_AFTER: Duration = Duration::from_secs((SECONDS - RENEW_MARGIN) as u64);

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
    renew_at: Instant,
}

async fn open<A>(
    adapter: &impl Policy,
    register: impl Future<Output = bluer::Result<A>>,
) -> bluer::Result<Option<(Window, A)>> {
    if adapter.enabled().await? {
        return Ok(None);
    }
    // Registering a default agent can itself enable pairing on BlueZ.
    // Capture ownership and arm the system timer before registration.
    let previous = adapter.timeout().await?;
    adapter.set_timeout(SECONDS).await?;
    let window = Window {
        previous,
        renew_at: Instant::now() + RENEW_AFTER,
    };
    let result = async {
        let agent = register.await?;
        if !adapter.enabled().await? {
            adapter.set_enabled(true).await?;
        }
        Ok(agent)
    }
    .await;
    match result {
        Ok(agent) => Ok(Some((window, agent))),
        Err(error) => {
            if let Err(restore) = close(adapter, &mut Some(window)).await {
                tracing::warn!(%restore, "Could not restore Bluetooth pairing policy");
            }
            Err(error)
        }
    }
}

impl Window {
    async fn renew(&mut self, adapter: &impl Policy, now: Instant) -> bluer::Result<bool> {
        if adapter.timeout().await? != SECONDS {
            return Ok(false);
        }
        if !adapter.enabled().await? {
            // A suspended or delayed host can miss its renewal. Respect an
            // early disable by the user, but reopen after the timer expired.
            let expires = self.renew_at + Duration::from_secs(RENEW_MARGIN.into());
            if now < expires {
                return Ok(false);
            }
            tracing::warn!("Reopening expired Bluetooth pairing window");
            adapter.set_timeout(SECONDS).await?;
            adapter.set_enabled(true).await?;
            if !adapter.enabled().await? {
                return Ok(false);
            }
            self.renew_at = now + RENEW_AFTER;
        }
        if now >= self.renew_at {
            // BlueZ restarts its countdown on a PairableTimeout write, even
            // when the value is unchanged. Never use an unlimited timeout.
            adapter.set_timeout(SECONDS).await?;
            self.renew_at = now + RENEW_AFTER;
        }
        Ok(true)
    }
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
    supervise(
        &adapter,
        events,
        commands,
        |prompts| host_agent(&adapter, prompts),
        Duration::from_secs(1),
    )
    .await;
}

async fn supervise<A, F: Future<Output = bluer::Result<A>>>(
    adapter: &impl Policy,
    events: Sender<Event>,
    commands: Receiver<HostCommand>,
    register: impl Fn(Sender<PairingRequest>) -> F,
    interval: Duration,
) {
    let mut agent = None;
    let mut requested: HostCommand = None;
    let mut window: Option<Window> = None;
    let mut last = None;
    let mut failures = 0;
    let mut release = false;
    let mut external_timeout = None;
    loop {
        let active = requested.as_ref().filter(|p| !p.is_closed());
        let result = async {
            if release || active.is_none() {
                close(adapter, &mut window).await?;
                drop(agent.take());
                external_timeout = None;
                release = false;
            }
            let Some(prompts) = active else {
                return Ok(if adapter.enabled().await? {
                    HostPairing::Allowed
                } else {
                    HostPairing::Blocked
                });
            };
            if let Some(current) = &mut window {
                if !current.renew(adapter, Instant::now()).await? {
                    return Err(io::Error::other(
                        "Bluetooth pairing policy changed outside the game",
                    ));
                }
            } else if external_timeout == Some(0) && !adapter.enabled().await? {
                return Err(io::Error::other(
                    "Bluetooth pairing was disabled outside the game",
                ));
            } else if let Some((new, handler)) = open(adapter, register(prompts.clone())).await? {
                window = Some(new);
                agent = Some(handler);
            } else {
                // Pairing was already allowed. Keep monitoring in case the
                // desktop's own finite window expires while the lobby is open.
                external_timeout = Some(adapter.timeout().await?);
                return Ok(HostPairing::Allowed);
            }
            Ok::<_, io::Error>(HostPairing::Temporary)
        }
        .await;
        let status = match result {
            Ok(status) => {
                if failures > 0 && active.is_some() {
                    tracing::info!(failures, "Bluetooth pairing recovered");
                }
                failures = 0;
                status
            }
            Err(error) => {
                if active.is_some_and(|p| !p.is_closed()) && !commands.is_closed() {
                    failures += 1;
                    tracing::warn!(%error, failures, "Cannot maintain Bluetooth pairing");
                    if failures >= 3 {
                        let reason = format!(
                            "Could not maintain Bluetooth pairing after {failures} attempts. {error}"
                        );
                        tracing::error!(%reason, "Bluetooth host pairing failed");
                        let _ = events.send(Event::Failed(reason)).await;
                        break;
                    }
                } else if last != Some(HostPairing::Failed) {
                    tracing::warn!(%error, "Cannot read or restore Bluetooth pairing policy");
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
        futures::select! {
            command = commands.recv().fuse() => match command {
                Ok(value) if !commands.is_closed() => {
                    if let Some(old) = requested.take() { old.close(); }
                    requested = value;
                    failures = 0;
                    release = true;
                }
                _ => break,
            },
            () = nfm_runtime::sleep(interval).fuse() => {}
        }
    }
    if let Some(old) = requested {
        old.close();
    }
    restore_on_exit(adapter, window).await;
}

async fn restore_on_exit(adapter: &impl Policy, mut window: Option<Window>) {
    if window.is_some() {
        match close(adapter, &mut window).await {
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
            self.timeout.set(seconds);
            Ok(())
        }
    }

    async fn open_fake(adapter: &Fake) -> bluer::Result<Option<Window>> {
        Ok(open(adapter, async { Ok(()) })
            .await?
            .map(|(window, ())| window))
    }

    #[test]
    fn agent_registration_can_enable_pairing() {
        futures::executor::block_on(async {
            let adapter = Fake::default();
            let (window, ()) = open(&adapter, async {
                assert_eq!(adapter.timeout.get(), SECONDS);
                adapter.enabled.set(true);
                Ok(())
            })
            .await
            .unwrap()
            .unwrap();
            close(&adapter, &mut Some(window)).await.unwrap();
            assert!(!adapter.enabled.get());
            assert_eq!(adapter.timeout.get(), 0);
        });
    }

    #[test]
    fn renews_only_while_the_lobby_owns_pairing() {
        futures::executor::block_on(async {
            let adapter = Fake::default();
            let mut window = open_fake(&adapter).await.unwrap().unwrap();
            let due = window.renew_at;
            assert!(window.renew(&adapter, due).await.unwrap());
            assert_eq!(window.renew_at, due + RENEW_AFTER);
            assert!(adapter.enabled.get());
            adapter.timeout.set(300);
            assert!(!window.renew(&adapter, window.renew_at).await.unwrap());
            assert_eq!(adapter.timeout.get(), 300);
            adapter.timeout.set(SECONDS);
            adapter.enabled.set(false);
            assert!(!window.renew(&adapter, window.renew_at).await.unwrap());
            assert!(!adapter.enabled.get());
        });
    }

    #[test]
    fn missed_renewal_reopens_after_expiry_and_restores_previous_timeout() {
        futures::executor::block_on(async {
            let adapter = Fake::default();
            adapter.timeout.set(45);
            let mut window = open_fake(&adapter).await.unwrap().unwrap();
            adapter.enabled.set(false);
            let later = window.renew_at + Duration::from_secs(600);
            adapter.reject.set(true);
            assert!(window.renew(&adapter, later).await.is_err());
            adapter.reject.set(false);
            assert!(window.renew(&adapter, later).await.unwrap());
            assert!(adapter.enabled.get());
            assert_eq!(window.renew_at, later + RENEW_AFTER);
            close(&adapter, &mut Some(window)).await.unwrap();
            assert_eq!(adapter.timeout.get(), 45);
            assert!(!adapter.enabled.get());
        });
    }

    #[test]
    fn pairing_supervisor_retries_then_recovers_or_closes_host() {
        for recover in [true, false] {
            nfm_runtime::block_on(async {
                let adapter = Fake::default();
                adapter.reject.set(true);
                let (tx, rx) = async_channel::bounded(8);
                let (commands, input) = async_channel::bounded(1);
                let (prompts, requests) = async_channel::bounded(1);
                let attempts = Cell::new(0);
                let register = |_| {
                    attempts.set(attempts.get() + 1);
                    adapter.reject.set(!recover || attempts.get() < 3);
                    async { Ok(()) }
                };
                let observe = async {
                    assert!(matches!(rx.recv().await, Ok(Event::HostPairing(HostPairing::Blocked))));
                    commands.send(Some(prompts)).await.unwrap();
                    assert!(matches!(rx.recv().await, Ok(Event::HostPairing(HostPairing::Failed))));
                    let outcome = rx.recv().await.unwrap();
                    if recover {
                        assert!(matches!(outcome, Event::HostPairing(HostPairing::Temporary)));
                        adapter.reject.set(false);
                    } else {
                        assert!(matches!(outcome, Event::Failed(reason) if reason.contains("3 attempts")));
                    }
                    drop(commands);
                };
                futures::join!(supervise(&adapter, tx, input, register, Duration::from_millis(1)), observe);
                assert!(requests.is_closed());
                assert_eq!(attempts.get(), 3);
                assert!(!adapter.enabled.get());
                assert_eq!(adapter.timeout.get(), 0);
            }).unwrap();
        }
    }

    #[test]
    fn only_restore_timeouts_we_still_own() {
        futures::executor::block_on(async {
            let adapter = Fake::default();
            adapter.enabled.set(true);
            assert!(open_fake(&adapter).await.unwrap().is_none());
            adapter.enabled.set(false);
            adapter.reject.set(true);
            assert!(open_fake(&adapter).await.is_err());
            assert_eq!(adapter.timeout.get(), 0);
            adapter.reject.set(false);
            for previous in [0, 60, SECONDS] {
                adapter.timeout.set(previous);
                let mut window = open_fake(&adapter).await.unwrap();
                assert!(adapter.enabled.get());
                close(&adapter, &mut window).await.unwrap();
                assert!(!adapter.enabled.get());
                assert_eq!(adapter.timeout.get(), previous);
            }
            let mut window = open_fake(&adapter).await.unwrap();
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
            let (prompts, requests) = async_channel::bounded(1);
            let observer = async {
                assert!(matches!(
                    rx.recv().await,
                    Ok(Event::HostPairing(HostPairing::Blocked))
                ));
                commands.send(Some(prompts)).await.unwrap();
                let reply = rx.recv().await;
                let mut renewed = false;
                if matches!(reply, Ok(Event::HostPairing(HostPairing::Temporary))) {
                    // Stay past the initial OS deadline, declining any requests.
                    let wait =
                        nfm_runtime::sleep(Duration::from_secs(u64::from(SECONDS) + 5)).fuse();
                    futures::pin_mut!(wait);
                    loop {
                        futures::select! {
                            () = wait => break,
                            request = requests.recv().fuse() => if request.is_err() { break; },
                        }
                    }
                    renewed = adapter.enabled().await.unwrap_or(false);
                }
                drop(requests);
                drop(commands);
                (reply, renewed)
            };
            let ((), (reply, renewed)) =
                futures::join!(monitor(adapter.clone(), tx, input), observer);
            assert!(!adapter.enabled().await.unwrap());
            assert_eq!(adapter.timeout().await.unwrap(), previous);
            assert!(
                matches!(reply, Ok(Event::HostPairing(HostPairing::Temporary))),
                "{reply:?}"
            );
            assert!(renewed, "BlueZ pairing expired while hosting");
        })
        .unwrap();
    }
}
