//! Cheaply shared immutable room content, with its hash computed at most once.
use std::{
    ops::Deref,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Debug)]
pub struct SharedContent(Arc<Inner>);
impl PartialEq for SharedContent {
    fn eq(&self, other: &Self) -> bool {
        self.0.bytes == other.0.bytes
    }
}
impl Eq for SharedContent {}
impl PartialEq<Vec<u8>> for SharedContent {
    fn eq(&self, other: &Vec<u8>) -> bool {
        self.0.bytes == *other
    }
}
impl<const N: usize> PartialEq<[u8; N]> for SharedContent {
    fn eq(&self, other: &[u8; N]) -> bool {
        self.0.bytes == other
    }
}
#[derive(Debug)]
struct Inner {
    bytes: Vec<u8>,
    hash: OnceLock<[u8; 32]>,
}
impl From<Vec<u8>> for SharedContent {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Arc::new(Inner {
            bytes,
            hash: OnceLock::new(),
        }))
    }
}
impl Deref for SharedContent {
    type Target = [u8];
    fn deref(&self) -> &Self::Target {
        &self.0.bytes
    }
}
impl AsRef<[u8]> for SharedContent {
    fn as_ref(&self) -> &[u8] {
        self
    }
}
impl SharedContent {
    pub(crate) fn hash(&self) -> [u8; 32] {
        *self
            .0
            .hash
            .get_or_init(|| *blake3::hash(&self.0.bytes).as_bytes())
    }
}

pub(crate) fn deserialize<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<SharedContent, D::Error> {
    let content = SharedContent::from(crate::protocol::bounded_bytes::<
        _,
        { crate::protocol::MAX_MANIFEST_BYTES },
    >(d)?);
    content.hash();
    Ok(content)
}
