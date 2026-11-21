//! A small RNG we own outright (xoshiro256** seeded by SplitMix64).
//!
//! It is hand-written rather than taken from the `rand` crate because game logs must replay
//! identically across dependency upgrades, and `rand` does not promise stable output streams
//! between versions. It also has no dependencies and builds unchanged for WASM.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    s: [u64; 4],
}

#[inline]
pub fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Well-mixed hash of two words, used to derive independent streams from one seed.
pub fn mix(a: u64, b: u64) -> u64 {
    let mut s = a ^ b.rotate_left(32) ^ 0xD6E8_FEB8_6659_FD93;
    splitmix64(&mut s);
    splitmix64(&mut s)
}

/// Named stream ids so the different consumers of randomness never share a sequence.
pub mod streams {
    pub const SETUP: u64 = 1;
    pub const DICE: u64 = 2;
    pub const CARDS: u64 = 3;
    /// Agents should derive their own stream from `AGENT_BASE + seat`.
    pub const AGENT_BASE: u64 = 1000;
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut sm = seed;
        let s = [
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
        ];
        Rng { s }
    }

    /// An independent stream derived from a master seed.
    pub fn stream(seed: u64, stream: u64) -> Self {
        Rng::new(mix(seed, stream))
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Uniform integer in `0..n` (unbiased: Lemire's method with rejection).
    #[inline]
    pub fn below(&mut self, n: u32) -> u32 {
        debug_assert!(n > 0);
        let n64 = n as u64;
        loop {
            let m = (self.next_u64() >> 32) * n64;
            let low = m as u32;
            if low >= n || low >= (n.wrapping_neg() % n) {
                return (m >> 32) as u32;
            }
        }
    }

    #[inline]
    pub fn die(&mut self) -> u8 {
        self.below(6) as u8 + 1
    }

    /// Uniform float in [0, 1).
    #[inline]
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i as u32 + 1) as usize;
            v.swap(i, j);
        }
    }

    pub fn choose<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        if v.is_empty() {
            None
        } else {
            Some(&v[self.below(v.len() as u32) as usize])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_streams_differ() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        assert_eq!(a.next_u64(), b.next_u64());
        let mut d = Rng::stream(7, streams::DICE);
        let mut c = Rng::stream(7, streams::CARDS);
        assert_ne!(d.next_u64(), c.next_u64());
    }

    #[test]
    fn stable_output() {
        // Guards replayability: if this changes, every stored log is invalidated.
        let mut r = Rng::new(42);
        let v: Vec<u64> = (0..3).map(|_| r.next_u64()).collect();
        assert_eq!(v, vec![0x15780b2e0c2ec716, 0x6104d9866d113a7e, 0xae17533239e499a1]);
        let mut r3 = Rng::new(42);
        let dice: Vec<u8> = (0..10).map(|_| r3.die()).collect();
        assert!(dice.iter().all(|d| (1..=6).contains(d)));
    }

    #[test]
    fn die_is_roughly_uniform() {
        let mut r = Rng::new(1);
        let mut counts = [0u32; 6];
        let n = 600_000;
        for _ in 0..n {
            counts[(r.die() - 1) as usize] += 1;
        }
        for c in counts {
            let p = c as f64 / n as f64;
            assert!((p - 1.0 / 6.0).abs() < 0.003, "{counts:?}");
        }
    }
}
