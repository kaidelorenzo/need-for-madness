//! Each confirmation belongs to one join or a temporary host invitation.
use super::{Nearby, Page};
use bevy::prelude::*;
use nfm_nearby::radio::{Command, PairingPrompt, PairingRequest};

#[derive(Default)]
pub(in crate::menu) struct Pairing {
    requests: Option<async_channel::Receiver<PairingRequest>>,
    current: Option<PairingRequest>,
    generation: u64,
    deadline: Option<std::time::Instant>,
}

impl Pairing {
    fn listen(&mut self) -> async_channel::Sender<PairingRequest> {
        self.cancel();
        let (prompts, requests) = async_channel::bounded(1);
        self.requests = Some(requests);
        prompts
    }

    #[cfg(target_os = "linux")]
    pub(super) fn sync_host(&mut self, host: Option<&nfm_net::nearby::Hub>) -> std::io::Result<()> {
        let Some(hub) = host else {
            // Closing the receiver also declines any pending comparison and
            // tells the agent to restore policy while the stream drains.
            self.cancel();
            return Ok(());
        };
        if self.requests.is_none() {
            let prompts = self.listen();
            if let Err(error) = hub.command(Command::AllowPairing(Some(prompts))) {
                self.cancel();
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn begin(
        &mut self,
        hub: &nfm_net::nearby::Hub,
        peer: u64,
        keep: bool,
    ) -> std::io::Result<()> {
        let prompts = self.listen();
        hub.command(Command::PairOnJoin {
            peer,
            options: nfm_nearby::radio::PairingOptions { prompts, keep },
        })?;
        self.deadline = Some(std::time::Instant::now() + nfm_nearby::radio::INVITE_TIMEOUT);
        Ok(())
    }

    pub fn seconds_left(&self) -> Option<u64> {
        let remaining = self
            .deadline?
            .checked_duration_since(std::time::Instant::now())?;
        Some(remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0))
    }

    pub fn cancel(&mut self) {
        self.deadline = None;
        self.requests = None;
        self.current = None;
    }

    pub fn prompt(&self) -> Option<&PairingPrompt> {
        self.current
            .as_ref()
            .filter(|r| !r.expired())
            .map(|r| &r.prompt)
    }

    pub fn text(&self) -> Option<String> {
        Some(match self.prompt()? {
            PairingPrompt::Compare(code) => format!(
                "Compare {code} with the code on the other device. Decline if they differ."
            ),
            #[cfg(target_os = "linux")]
            PairingPrompt::Incoming(address) => format!("No code provided. Approve only if you recognize {address} and your guest just pressed Join."),
            PairingPrompt::RetryEncryptedWrite => "Check the system pairing dialog on both devices. Retry only if you recognize the other device.".into(),
            PairingPrompt::Confirm => {
                "Confirm only if the other device is expecting this connection.".into()
            }
        })
    }

    pub fn action(&self) -> Option<(u64, &'static str)> {
        let label = match self.prompt()? {
            PairingPrompt::Compare(_) => "Codes match",
            #[cfg(target_os = "linux")]
            PairingPrompt::Incoming(_) => "Pair guest device",
            PairingPrompt::Confirm => "Pair devices",
            PairingPrompt::RetryEncryptedWrite => "Retry encrypted connection",
        };
        Some((self.generation, label))
    }

    pub fn approve(&mut self, generation: u64) {
        if self.action().is_some_and(|(id, _)| id == generation)
            && let Some(request) = self.current.take()
        {
            request.approve();
        }
    }

    #[cfg(target_os = "linux")]
    pub fn decline(&mut self, generation: u64) {
        if self.generation == generation {
            self.current = None;
        }
    }

    fn poll(&mut self, active: bool) {
        if !active {
            self.cancel();
            return;
        }
        if self.current.as_ref().is_some_and(PairingRequest::expired) {
            self.current = None;
        }
        if self.current.is_none()
            && let Some(request) = self.requests.as_ref().and_then(|rx| rx.try_recv().ok())
        {
            self.generation = self.generation.wrapping_add(1);
            self.current = Some(request);
        }
    }
}

pub(super) fn update(
    page: Option<Res<Page>>,
    network: Option<Res<super::NetworkMenu>>,
    mut nearby: ResMut<Nearby>,
) {
    if nearby.pairing.deadline.is_some()
        && nearby
            .connection
            .stage()
            .is_some_and(|s| s != super::connection::Stage::RequestingWifiDetails)
    {
        nearby.pairing.cancel();
    }
    if nearby.pairing.requests.is_some()
        && page.as_deref() == Some(&Page::NearbyConnecting)
        && network.is_some_and(|n| n.error.is_some())
    {
        nearby.cancel_connect();
    } else if nearby.pairing.requests.is_some() {
        nearby
            .pairing
            .poll(page.as_deref() == Some(&Page::NearbyConnecting));
    }
    #[cfg(target_os = "linux")]
    if nearby.host_pairing.requests.is_some() {
        nearby
            .host_pairing
            .poll(page.as_deref() == Some(&Page::Lobby));
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) fn shutdown(exits: MessageReader<AppExit>) {
    if !exits.is_empty() {
        nfm_nearby::radio::shutdown_bluetooth();
    }
}

// A normal app exit can otherwise terminate the radio thread before BlueZ
// restores PairableTimeout. Only wait at shutdown, never on a menu transition.
#[cfg(target_os = "linux")]
pub(super) fn close_on_exit(exits: MessageReader<AppExit>, mut nearby: ResMut<Nearby>) {
    use nfm_nearby::radio::HostPairing;
    use std::time::{Duration, Instant};
    if exits.is_empty() {
        return;
    }
    nearby.host_pairing.cancel();
    let Some(hub) = nearby
        .radios
        .get(&super::NativeKind::Bluetooth)
        .and_then(|r| r.hub.as_ref())
    else {
        return;
    };
    if hub.host_pairing() != Some(HostPairing::Temporary) {
        return;
    }
    if let Err(error) = hub.command(Command::AllowPairing(None)) {
        warn!(%error, "Could not request Bluetooth pairing cleanup on exit");
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while hub.host_pairing() == Some(HostPairing::Temporary) && hub.error().is_none() {
        if Instant::now() >= deadline {
            warn!("Timed out waiting for Bluetooth pairing cleanup on exit");
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_requires_the_current_prompt_and_preserves_leading_zeroes() {
        let (request, mut response) =
            PairingRequest::channel(PairingPrompt::Compare("012349".into()));
        let mut ui = Pairing {
            current: Some(request),
            generation: 4,
            ..Default::default()
        };
        assert!(ui.text().unwrap().contains("012349"));
        assert_eq!(ui.action().unwrap().1, "Codes match");
        ui.approve(3);
        assert!(response.try_recv().unwrap().is_none());
        ui.approve(4);
        assert_eq!(response.try_recv().unwrap(), Some(()));
        assert!(ui.text().is_none());
    }

    #[test]
    fn cancel_and_expiry_clear_the_prompt_without_approving() {
        let (request, mut answer) = PairingRequest::channel(PairingPrompt::Confirm);
        let mut ui = Pairing {
            current: Some(request),
            ..Default::default()
        };
        assert_eq!(ui.action().unwrap().1, "Pair devices");
        ui.cancel();
        assert!(answer.try_recv().is_err());
        let (request, answer) = PairingRequest::channel(PairingPrompt::Confirm);
        ui.current = Some(request);
        drop(answer);
        assert!(ui.text().is_none());
        assert!(ui.action().is_none());
    }
}
