//! Verification stays on the connecting screen and belongs to one join attempt.
use super::{Nearby, Page};
use bevy::prelude::*;
use nfm_nearby::radio::{Command, PairingPrompt, PairingRequest};

#[derive(Default)]
pub(in crate::menu) struct Pairing {
    requests: Option<async_channel::Receiver<PairingRequest>>,
    current: Option<PairingRequest>,
    generation: u64,
}

impl Pairing {
    pub fn begin(
        &mut self,
        hub: &nfm_net::nearby::Hub,
        peer: u64,
        keep: bool,
    ) -> std::io::Result<()> {
        self.cancel();
        let (prompts, requests) = async_channel::bounded(1);
        hub.command(Command::PairOnJoin {
            peer,
            options: nfm_nearby::radio::PairingOptions { prompts, keep },
        })?;
        self.requests = Some(requests);
        Ok(())
    }

    pub fn cancel(&mut self) {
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
                "Compare {code} with the code on the other device. Choose Back if they differ."
            ),
            PairingPrompt::RetryEncryptedWrite => "Check the system pairing dialog on both devices. Retry only if you recognize the other device.".into(),
            PairingPrompt::Confirm => {
                "Confirm only if the other device is expecting this connection.".into()
            }
        })
    }

    pub fn action(&self) -> Option<(u64, &'static str)> {
        let label = match self.prompt()? {
            PairingPrompt::Compare(_) => "Codes match",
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
}

pub(super) fn update(page: Option<Res<Page>>, mut nearby: ResMut<Nearby>) {
    if nearby.pairing.requests.is_none() {
        return;
    }
    let pairing = &mut nearby.pairing;
    if page.as_deref() != Some(&Page::NearbyConnecting) {
        pairing.cancel();
        return;
    }
    if pairing
        .current
        .as_ref()
        .is_some_and(PairingRequest::expired)
    {
        pairing.current = None;
    }
    if pairing.current.is_none()
        && let Some(request) = pairing.requests.as_ref().and_then(|rx| rx.try_recv().ok())
    {
        pairing.generation = pairing.generation.wrapping_add(1);
        pairing.current = Some(request);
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
