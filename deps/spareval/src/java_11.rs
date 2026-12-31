//! owlmake: the digits a number of floating point has in the text that Java makes of it up to
//! release 18.
//!
//! They read back as the number, and are now and then one more than it needs, or not the
//! nearest of their length: `2.0E-3` is as it is everywhere, 2^63 - 1024 is
//! `9.2233720368547748E18` where `9.223372036854775E18` would do. The digits are worked out one
//! after another until what is left is less than half the way to the number next to it, and a
//! whole number below 2^63 has its own, less those that its 53 bits do not settle.

use num_bigint::BigUint;

/// The bits of a number behind the first of them.
const FRACTION: i32 = 52;

/// The digits of a finite number above 0 as `d.dddE…` in Rust's `{:e}` form.
pub fn double(value: f64) -> String {
    let bits = value.to_bits();
    let (fraction, exponent) = (bits & ((1 << FRACTION) - 1), ((bits >> FRACTION) & 0x7ff) as i32);
    let (fraction, exponent, significant) = normal(fraction, exponent, 1);
    scientific(fraction, exponent - 1023, significant)
}

/// [`double`], of a number of single precision.
pub fn float(value: f32) -> String {
    const OWN: i32 = 23;
    let bits = value.to_bits();
    let (fraction, exponent) = (bits & ((1 << OWN) - 1), ((bits >> OWN) & 0xff) as i32);
    let (fraction, exponent, significant) = normal(u64::from(fraction) << (FRACTION - OWN), exponent, 1);
    scientific(fraction, exponent - 127, significant - (FRACTION - OWN))
}

/// The fraction with its first bit in place, the exponent for that, and how many bits of the
/// fraction are the number's. One with the exponent 0 has no first bit of its own.
fn normal(fraction: u64, exponent: i32, least: i32) -> (u64, i32, i32) {
    if exponent != 0 {
        return (fraction | 1 << FRACTION, exponent, FRACTION + 1);
    }
    let shift = fraction.leading_zeros() as i32 - (63 - FRACTION);
    (fraction << shift, least - shift, FRACTION + 1 - shift)
}

/// The digits of `fraction * 2^(exponent - 52)`.
fn scientific(fraction: u64, exponent: i32, significant: i32) -> String {
    let (digits, first) = digits(fraction, exponent, significant);
    let (head, rest) = digits.split_at(1);
    format!("{head}.{}e{first}", if rest.is_empty() { "0" } else { rest })
}

/// The digits, and the power of ten the first of them counts.
fn digits(fraction: u64, exponent: i32, significant: i32) -> (String, i32) {
    let zeros = fraction.trailing_zeros() as i32;
    let own_bits = FRACTION + 1 - zeros;
    // How many bits stand behind the point.
    let behind = (own_bits - exponent - 1).max(0);
    if (-21..=62).contains(&exponent) && behind == 0 {
        let whole = if exponent >= FRACTION {
            fraction << (exponent - FRACTION)
        } else {
            fraction >> (FRACTION - exponent)
        };
        return of_a_whole_number(whole, exponent - significant - 1);
    }
    // The number is b / s * 10^at, and m / s half the way to the next.
    let mut at = estimated_power(fraction, exponent);
    let (b5, s5) = ((-at).max(0), at.max(0));
    let (mut b2, mut s2) = (b5 + behind + exponent, s5 + behind);
    let mut m2 = b2 - significant;
    b2 -= own_bits - 1;
    let common = b2.min(s2);
    (b2, s2, m2) = (b2 - common, s2 - common, m2 - common);
    // The number below a power of two is half as far away.
    if own_bits == 1 {
        m2 -= 1;
    }
    if m2 < 0 {
        (b2, s2, m2) = (b2 - m2, s2 - m2, 0);
    }
    let of = |fives: i32, twos: i32| BigUint::from(5_u32).pow(fives as u32) << twos as u32;
    let mut b = BigUint::from(fraction >> zeros) * of(b5, b2);
    let (s, mut m) = (of(s5, s2), of(b5, m2));
    let ten_s = &s * 10_u32;
    // The numbers are of 64 bits where they fit in those, and of any size otherwise.
    let bits_of = |fives: i32| match fives {
        0 => 0,
        1..27 => (5_u64.pow(fives as u32)).ilog2() as i32 + 1,
        _ => fives * 3,
    };
    let bits = (own_bits + b2 + bits_of(b5)).max(s2 + 1 + bits_of(s5 + 1));
    // Whether b and m are more than `ten_s`. A sum of 64 bits is less than nothing where it has
    // the bit that is the sign, and an m that has it is looked for and is more than either.
    let is_more = |b: &BigUint, m: &BigUint| match bits < 64 {
        true => m.bit(63) || !(b + m).bit(63) && b + m > ten_s,
        false => b + m >= ten_s,
    };
    let mut next = || {
        let digit = u8::try_from(&b / &s).unwrap_or_default();
        b = (&b % &s) * 10_u32;
        m *= 10_u32;
        // The last is whether what is left is less than half of one, half of it or more.
        (digit, b < m, is_more(&b, &m), (&b << 1_u32).cmp(&ten_s))
    };
    let mut digits: Vec<u8> = Vec::new();
    let (digit, mut low, mut high, mut left) = next();
    if digit == 0 && !high {
        at -= 1;
    } else {
        digits.push(digit);
    }
    // The form with an exponent has a digit behind the point whichever it is.
    if !(-3..8).contains(&at) {
        (low, high) = (false, false);
    }
    while !low && !high {
        let digit;
        (digit, low, high, left) = next();
        digits.push(digit);
    }
    let is_odd = digits.last().is_some_and(|digit| digit % 2 == 1);
    if high && (!low || left.is_gt() || left.is_eq() && is_odd) {
        at += i32::from(round_up(&mut digits));
    }
    (digits.into_iter().map(|digit| char::from(b'0' + digit)).collect(), at)
}

/// Add one to the last of the digits. Whether that takes a digit more, which leaves a 1 and as
/// many zeros as there were digits behind the first.
fn round_up(digits: &mut [u8]) -> bool {
    for at in (0..digits.len()).rev() {
        if digits[at] < 9 {
            digits[at] += 1;
            return false;
        }
        digits[at] = 0;
    }
    digits[0] = 1;
    true
}

/// The digits of a whole number of which `loose` bits are not the number's own, less those that
/// they leave open.
fn of_a_whole_number(whole: u64, loose: i32) -> (String, i32) {
    let open = if loose > 1 { (1_u64 << loose).ilog10() } else { 0 };
    let unit = 10_u64.pow(open);
    let up = open > 0 && whole % unit >= unit / 2;
    let digits = (whole / unit + u64::from(up)).to_string();
    let first = digits.len() as i32 - 1 + open as i32;
    let settled = digits.trim_end_matches('0');
    (settled.to_owned(), first)
}

/// The power of ten of the first digit, or one more.
fn estimated_power(fraction: u64, exponent: i32) -> i32 {
    let near_one = f64::from_bits(1023 << FRACTION | fraction & ((1 << FRACTION) - 1));
    let power = (near_one - 1.5) * 0.289_529_654 + 0.176_091_259 + f64::from(exponent) * 0.301_029_995_663_981;
    power.floor() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Java 11.0.30 prints them, by their bits.
    #[test]
    fn the_digits_are_those_of_java_11() {
        for (bits, digits) in [
            (0x43DF_FFFF_FFFF_FFFF, "9.2233720368547748e18"),
            (0x4383_B859_CAC9_5698, "1.77623051241444096e17"),
            (0x43D0_4872_3826_5B69, "4.6932531536690964e18"),
            (0x3F66_B45F_5E2D_8986, "2.7715552000000003e-3"),
            (0x453F_96D9_1488_5D09, "3.8189059803482716e25"),
            (0x3FF8_0000_0000_0000, "1.5e0"),
            (0x3FF0_0000_0000_0000, "1.0e0"),
            (1, "4.9e-324"),
        ] {
            assert_eq!(double(f64::from_bits(bits)), digits, "{bits:x}");
        }
        for (bits, digits) in
            [(0x6A26_1119, "5.0190606e25"), (0x3D43_0600, "4.7613144e-2"), (0x3F80_0000, "1.0e0"), (1, "1.4e-45")]
        {
            assert_eq!(float(f32::from_bits(bits)), digits, "{bits:x}");
        }
    }
}
