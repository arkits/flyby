//! The Microsoft C runtime `rand()`/`srand()` that the original Windows build
//! links against: `holdrand = holdrand*214013 + 2531011`, returning bits
//! 16..30, so `RAND_MAX` is 32767.
//!
//! A consequence the port keeps: `rand()%0x10000` in `FlyByMain` can only
//! produce headings 0..32767, i.e. half of the compass.

pub struct MsvcRand {
    holdrand: u32,
}

impl MsvcRand {
    pub fn new() -> Self {
        MsvcRand { holdrand: 1 }
    }

    pub fn srand(&mut self, seed: u32) {
        self.holdrand = seed;
    }

    pub fn rand(&mut self) -> i32 {
        self.holdrand = self.holdrand.wrapping_mul(214013).wrapping_add(2531011);
        ((self.holdrand >> 16) & 0x7fff) as i32
    }
}

impl Default for MsvcRand {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_msvc_sequence() {
        // srand(1) sequence of the Microsoft CRT.
        let mut r = MsvcRand::new();
        let v: Vec<i32> = (0..5).map(|_| r.rand()).collect();
        assert_eq!(v, vec![41, 18467, 6334, 26500, 19169]);
    }
}
