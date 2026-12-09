//! JavaScript's numbers, exactly: the drills were written for the website first, and both
//! apps must draw the same target for the same seed, to the character. So: the website's
//! seeded generator (mulberry32 after a murmur3 scramble), `Math.round`, and numbers
//! printed as a template string prints them (`String(+v.toFixed(1))`).

/// The website's seeded generator: floats in [0, 1), the same sequence for a seed.
#[derive(Debug, Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        let mut a = seed;
        a = (a ^ (a >> 16)).wrapping_mul(0x85eb_ca6b);
        a = (a ^ (a >> 13)).wrapping_mul(0xc2b2_ae35);
        Rng(a ^ (a >> 16))
    }

    /// The next float in [0, 1).
    pub fn float(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }

    /// `a + rng() * (b - a)`.
    pub fn between(&mut self, a: f64, b: f64) -> f64 {
        a + self.float() * (b - a)
    }

    /// One of `xs`.
    pub fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.float() * xs.len() as f64).floor() as usize]
    }
}

/// `Math.round`: halves go up (towards +∞).
pub fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A number as JavaScript prints it (`${v}`): the shortest form that reads back the same,
/// no `-0`. (Every number here is far from the exponent forms.)
pub fn show(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    format!("{v}")
}

/// `+v.toFixed(d)`: `d` decimals from the number's exact binary value, an exact half going
/// away from zero (as JavaScript does).
pub fn fixed(v: f64, d: usize) -> f64 {
    if !v.is_finite() || v == 0.0 {
        return v;
    }
    // the exact decimal expansion (every f64 here has far fewer than 90 decimals)
    let exact = format!("{:.90}", v.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = int
        .bytes()
        .chain(frac.bytes().take(d))
        .map(|c| c - b'0')
        .collect();
    if frac.as_bytes().get(d).is_some_and(|&c| c >= b'5') {
        // up one in the last kept digit
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let k = digits.len() - d;
    let text: String = digits[..k]
        .iter()
        .map(|c| (c + b'0') as char)
        .chain(std::iter::once('.'))
        .chain(digits[k..].iter().map(|c| (c + b'0') as char))
        .collect();
    let r: f64 = text.parse().unwrap_or(v.abs());
    r.copysign(v)
}

/// `+v.toFixed(1)`.
pub fn fixed1(v: f64) -> f64 {
    fixed(v, 1)
}

/// `${n(v)}`: a coordinate as the drills print it.
pub fn n(v: f64) -> String {
    show(fixed1(v))
}

/// `${u(v)}`: a model-unit coordinate (4 decimals).
pub fn u(v: f64) -> String {
    show(fixed(v, 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_matches_the_websites() {
        let want: Vec<f64> =
            serde_json::from_str(include_str!("../tests/fixtures/rng.json")).unwrap();
        let mut r = Rng::new(99);
        for w in want {
            assert_eq!(r.float(), w);
        }
    }

    #[test]
    fn numbers_print_as_javascript_prints_them() {
        assert_eq!(n(12.0), "12");
        assert_eq!(n(-0.04), "0");
        assert_eq!(n(0.25), "0.3");
        assert_eq!(n(-0.25), "-0.3");
        assert_eq!(n(0.35), "0.3"); // 0.35 is 0.34999… in binary
        assert_eq!(n(1.05), "1.1"); // 1.05 is 1.0500000000000000444…
        assert_eq!(n(799.96), "800");
        assert_eq!(show(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(u(0.123449999), "0.1234");
        assert_eq!(u(0.00005), "0.0001");
        assert_eq!(u(-0.00004), "0");
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(2.5), 3.0);
    }
}
