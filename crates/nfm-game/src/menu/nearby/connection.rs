//! One IP connection attempt and its physical lease, shared by native adapters.
//! All native objects are acquired/retained on the I/O executor. The UI only
//! polls results and a coalesced, attempt-local progress channel.
use futures::FutureExt as _;
use std::{future::Future, io, net::SocketAddr, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    RequestingWifiDetails,
    JoiningWifi,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    ConnectingDirect,
    ConnectingGame,
}
impl Stage {
    pub const fn label(self) -> &'static str {
        match self {
            Self::RequestingWifiDetails => "Getting Wi-Fi details over Bluetooth...",
            Self::JoiningWifi => "Joining the host's Wi-Fi network...",
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Self::ConnectingDirect => "Establishing Wi-Fi Direct connection...",
            Self::ConnectingGame => "Connecting to game over Wi-Fi...",
        }
    }
}
pub(super) type Progress = async_channel::Sender<Stage>;

/// Construct on the I/O executor after the adapter establishes its native link.
/// Keeping the native lease alive is independent of lobby/race ownership.
pub(super) struct Established {
    addresses: Vec<SocketAddr>,
    local: SocketAddr,
    lease: nfm_runtime::Task<()>,
}
impl Established {
    pub fn new(
        lease: impl Send + 'static,
        addresses: Vec<SocketAddr>,
        local: SocketAddr,
    ) -> io::Result<Self> {
        // The existing lobby connector validates/bounds candidates before I/O.
        // Keep the adapter's preferred order and IPv6 scopes unchanged.
        let lease = nfm_runtime::spawn(async move {
            let _lease = lease;
            futures::future::pending::<()>().await;
        })?;
        Ok(Self {
            addresses,
            local,
            lease,
        })
    }
}

struct Pending {
    task: nfm_runtime::Task<io::Result<Established>>,
    progress: async_channel::Receiver<Stage>,
    stage: Stage,
    spectating: bool,
}
#[derive(Default)]
enum State {
    #[default]
    Idle,
    Connecting(Pending),
    Connected {
        _lease: nfm_runtime::Task<()>,
    },
}
#[derive(Default)]
pub(super) struct Connection {
    state: State,
}
pub(super) struct Joined {
    pub addresses: Vec<SocketAddr>,
    pub local: SocketAddr,
    pub spectating: bool,
}
impl Connection {
    pub fn begin<F>(
        &mut self,
        spectating: bool,
        stage: Stage,
        timeout: Duration,
        open: impl FnOnce(Progress) -> F,
    ) -> io::Result<()>
    where
        F: Future<Output = io::Result<Established>> + Send + 'static,
    {
        self.cancel();
        let (progress, updates) = async_channel::bounded(1);
        let open = open(progress);
        let task = nfm_runtime::spawn(async move {
            futures::pin_mut!(open);
            match futures::future::select(open, Box::pin(nfm_runtime::sleep(timeout))).await {
                futures::future::Either::Left((result, _)) => result,
                futures::future::Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
            }
        })?;
        self.state = State::Connecting(Pending {
            task,
            progress: updates,
            stage,
            spectating,
        });
        Ok(())
    }

    pub fn stage(&self) -> Option<Stage> {
        match &self.state {
            State::Idle => None,
            State::Connecting(pending) => Some(pending.stage),
            State::Connected { .. } => Some(Stage::ConnectingGame),
        }
    }

    /// The caller cancels before polling when the menu/session no longer owns
    /// this connection, so a completed attempt cannot reconnect after Back.
    pub fn poll(&mut self) -> Option<io::Result<Joined>> {
        let State::Connecting(pending) = &mut self.state else {
            return None;
        };
        while let Ok(stage) = pending.progress.try_recv() {
            pending.stage = stage;
        }
        let result = (&mut pending.task).now_or_never()?;
        let spectating = pending.spectating;
        self.state = State::Idle;
        Some(result.map(|established| {
            self.state = State::Connected {
                _lease: established.lease,
            };
            Joined {
                addresses: established.addresses,
                local: established.local,
                spectating,
            }
        }))
    }

    pub fn cancel(&mut self) {
        self.state = State::Idle;
    }
}

#[cfg(test)]
mod tests;
