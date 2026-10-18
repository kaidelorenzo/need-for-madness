//! Connection metadata uses OS entropy, independent of the deterministic simulation RNG.
/// Generate a process/session nonce. Callers can inject explicit identities in tests.
/// # Errors
/// Reports unavailable operating-system entropy.
pub fn new_nonce() -> crate::Result<u64> {
    getrandom::u64().map_err(|error| std::io::Error::other(error).into())
}
