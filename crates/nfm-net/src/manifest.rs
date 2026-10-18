//! Retried, bounded transfer of opaque pre-race settings, separate from GGRS traffic.
use crate::{Error, Result, protocol::MAX_MANIFEST_PARTS};
use std::time::{Duration, Instant};
#[derive(Default)]
pub(crate) struct Download {
    parts: Vec<Option<Vec<u8>>>,
    ready: Option<Vec<u8>>,
    requested: Option<Instant>,
}
impl Download {
    pub fn bytes(&self) -> Option<&[u8]> {
        self.ready.as_deref()
    }
    pub fn receive(&mut self, part: u16, parts: u16, bytes: &[u8]) -> Result<()> {
        if self.ready.is_some() {
            return Ok(());
        }
        if parts == 0 || parts > MAX_MANIFEST_PARTS || part >= parts {
            return Err(Error::InvalidManifest);
        }
        if self.parts.is_empty() {
            self.parts.resize(usize::from(parts), None);
        }
        if self.parts.len() != usize::from(parts) {
            return Err(Error::InvalidManifest);
        }
        let slot = &mut self.parts[usize::from(part)];
        if slot.as_ref().is_some_and(|old| old != bytes) {
            return Err(Error::InvalidManifest);
        }
        *slot = Some(bytes.to_vec());
        if self.parts.iter().all(Option::is_some) {
            self.ready = Some(self.parts.iter().flatten().flatten().copied().collect());
            self.parts.clear();
        }
        Ok(())
    }
    pub fn requests(&mut self, now: Instant) -> Vec<u16> {
        if self.ready.is_some()
            || self.requested.is_some_and(|last| {
                now.saturating_duration_since(last) < Duration::from_millis(125)
            })
        {
            return Vec::new();
        }
        self.requested = Some(now);
        if self.parts.is_empty() {
            return vec![0];
        }
        self.parts
            .iter()
            .enumerate()
            .filter(|(_, bytes)| bytes.is_none())
            .filter_map(|(part, _)| u16::try_from(part).ok())
            .take(32)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{PAYLOAD_BYTES, Packet};
    #[test]
    fn retries_loss_accepts_reordering_and_duplicates_and_bounds_state() {
        let mut transfer = Download::default();
        let now = Instant::now();
        assert_eq!(transfer.requests(now), [0]);
        assert_eq!(transfer.requests(now), [] as [u16; 0]);
        assert_eq!(transfer.requests(now + Duration::from_millis(125)), [0]);
        let full = vec![7; PAYLOAD_BYTES];
        transfer.receive(0, 3, &full).unwrap();
        transfer.receive(0, 3, &full).unwrap();
        transfer.receive(2, 3, &[9]).unwrap();
        assert_eq!(transfer.requests(now + Duration::from_millis(250)), [1]);
        assert!(transfer.bytes().is_none());
        assert!(transfer.receive(1, 4, &full).is_err());
        transfer.receive(1, 3, &full).unwrap();
        let mut expected = vec![7; PAYLOAD_BYTES * 2];
        expected.push(9);
        assert_eq!(transfer.bytes().unwrap(), expected);
        assert_eq!(
            transfer.requests(now + Duration::from_secs(1)),
            [] as [u16; 0]
        );
        assert!(
            Packet::ManifestPart {
                session: 1,
                nonce: 2,
                part: 0,
                parts: MAX_MANIFEST_PARTS + 1,
                payload: full.clone()
            }
            .encode()
            .is_err()
        );
        assert!(
            Packet::ManifestPart {
                session: 1,
                nonce: 2,
                part: 0,
                parts: 2,
                payload: vec![1]
            }
            .encode()
            .is_err()
        );
        let mut conflicting = Download::default();
        conflicting.receive(1, 3, &full).unwrap();
        assert!(conflicting.receive(1, 3, &vec![8; PAYLOAD_BYTES]).is_err());
    }
}
