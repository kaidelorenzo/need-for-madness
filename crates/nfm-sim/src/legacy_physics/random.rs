//! Medium.random's digit cycling, backed by a seeded Java-compatible LCG.
//! Rendering must never consume this stream. Its complete state is rollback state.
//!
//! Pinned Java reference:
//! - [Medium.random](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L229).
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhysicsRandom {
    seed: u64,
    digits: [i32; 3],
    ascending: [bool; 3],
    counter: i32,
    turn: usize,
}
impl Default for PhysicsRandom {
    fn default() -> Self {
        Self::new(0)
    }
}
impl PhysicsRandom {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            seed: (seed ^ 0x0005_DEEC_E66D) & ((1 << 48) - 1),
            digits: [0; 3],
            ascending: [false; 3],
            counter: 0,
            turn: 0,
        }
    }
    fn next_bits(&mut self, bits: u32) -> u64 {
        self.seed = self.seed.wrapping_mul(0x0005_DEEC_E66D).wrapping_add(11) & ((1 << 48) - 1);
        self.seed >> (48 - bits)
    }
    fn next_double(&mut self) -> f64 {
        ((self.next_bits(26) << 27) + self.next_bits(27)) as f64 / 9_007_199_254_740_992.0
    }
    pub fn random(&mut self) -> f32 {
        if self.counter == 0 {
            for i in 0..3 {
                self.digits[i] = (10.0 * self.next_double()) as i32;
                self.ascending[i] = self.next_double() <= self.next_double();
            }
            self.counter = 20;
        } else {
            self.counter -= 1;
        }
        for i in 0..3 {
            if self.ascending[i] {
                self.digits[i] += 1;
                if self.digits[i] == 10 {
                    self.digits[i] = 0;
                }
            } else {
                self.digits[i] -= 1;
                if self.digits[i] == -1 {
                    self.digits[i] = 9;
                }
            }
        }
        self.turn += 1;
        if self.turn == 3 {
            self.turn = 0;
        }
        self.digits[self.turn] as f32 / 10.0
    }

    /// One source RNG advance, expanded to a stable unit-interval sample.
    ///
    /// `Medium.random` intentionally returns only the ten decimal tenths. A
    /// timestep-adjusted probability can be smaller than one tenth, so using
    /// that value directly can make an otherwise valid event impossible. The
    /// mixer adds resolution without advancing or replacing the source stream.
    pub(crate) fn adapted_random(&mut self) -> f64 {
        let source = self.random();
        let mut value = self.seed ^ u64::from(source.to_bits());
        value ^= u64::from(self.counter.cast_unsigned()) << 32;
        value ^= u64::try_from(self.turn).unwrap_or_default() << 60;
        for (index, digit) in self.digits.into_iter().enumerate() {
            value ^= u64::from(digit.cast_unsigned()) << (index * 8);
        }
        // SplitMix64 finalizer: deterministic diffusion, not a second RNG
        // stream and therefore not additional simulation entropy.
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^= value >> 31;
        (value >> 11) as f64 / 9_007_199_254_740_992.0
    }
}
impl PhysicsRandom {
    pub(crate) fn digest(&self, d: &mut crate::digest::Digest) {
        d.u64(self.seed);
        for n in self.digits {
            d.i32(n);
        }
        for flag in self.ascending {
            d.flag(flag);
        }
        d.i32(self.counter);
        d.u64(u64::try_from(self.turn).unwrap_or(u64::MAX));
    }
}
