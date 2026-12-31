//! Java's number syntax and printing: what `Integer.parseInt`,
//! `Float.parseFloat` and `Double.parseDouble` read, and what `Float.toString`
//! and `Double.toString` write. Literals and DOSDP patterns both take their
//! numbers this way, and a query writes the ones it computes so, which is why
//! the printing is in `spareval`.

pub(crate) use spareval::{double_to_string, float_to_string};

/// Have [`double_to_string`] and [`float_to_string`] print numbers as the Java of the release
/// does that this process writes as.
pub(crate) fn follow_emulation() {
    spareval::print_as_java_11(crate::emulation::Behaviour::DigitsOfJava11.is_reproduced());
}

/// `s` with what `String.trim` removes gone: every character up to `U+0020`
/// at either end.
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// `s` as an `int`, as `Integer.parseInt` reads one: an optional sign and
/// decimal digits of any script, in range.
pub(crate) fn parse_int(s: &str) -> Option<i32> {
    let (negative, digits) = match s.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for c in digits.chars() {
        v = v * 10 + i64::from(crate::dosdp::java::decimal_digit(c)?);
        if v > 1 << 31 {
            return None;
        }
    }
    i32::try_from(if negative { -v } else { v }).ok()
}

/// Whether `s` is a floating-point number as `Double.parseDouble` reads one,
/// and its text with any `f`/`d` suffix removed, for Rust to read.
fn java_float_text(s: &str) -> Option<String> {
    let t = trim(s);
    let (sign, body) = match t.strip_prefix(['+', '-']) {
        Some(b) => (&t[..1], b),
        None => ("", t),
    };
    if body == "NaN" || body == "Infinity" {
        return Some(format!("{sign}{}", if body == "NaN" { "NaN" } else { "inf" }));
    }
    let body = body.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(body);
    let lower = body.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        return hex_float(hex).map(|v| format!("{sign}{v:e}"));
    }
    let (mantissa, exponent) = match lower.split_once('e') {
        Some((m, e)) => (m, Some(e)),
        None => (lower.as_str(), None),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if int.is_empty() && frac.is_empty()
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if let Some(e) = exponent {
        let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    Some(format!("{sign}{}{}", if int.is_empty() { "0" } else { int }, &mantissa[int.len()..])
        + &exponent.map(|e| format!("e{e}")).unwrap_or_default())
}

/// A hexadecimal floating-point body (after `0x`): hex digits with an optional
/// point, then a binary exponent `p±N`.
fn hex_float(s: &str) -> Option<f64> {
    let (m, e) = s.split_once('p')?;
    let e: i32 = e.parse().ok()?;
    let (int, frac) = m.split_once('.').unwrap_or((m, ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    let mut v = 0f64;
    for c in int.chars() {
        v = v * 16.0 + c.to_digit(16)? as f64;
    }
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        v += c.to_digit(16)? as f64 * scale;
        scale /= 16.0;
    }
    Some(v * 2f64.powi(e))
}

/// Whether `Double.parseDouble` reads `s`.
pub(crate) fn is_double(s: &str) -> bool {
    java_float_text(s).is_some_and(|t| t.parse::<f64>().is_ok())
}

/// `s` read as `Float.parseFloat` reads it.
pub(crate) fn parse_float(s: &str) -> Option<f32> {
    java_float_text(s)?.parse::<f32>().ok()
}

/// `s` read as `Double.parseDouble` reads it.
pub(crate) fn parse_double(s: &str) -> Option<f64> {
    java_float_text(s)?.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_and_print_as_java_reads_and_prints_them() {
        assert_eq!(parse_int("+5"), Some(5));
        assert_eq!(parse_int("007"), Some(7));
        assert_eq!(parse_int("3000000000"), None);
        assert!(is_double("1e5") && is_double("1.5d") && is_double(".5") && !is_double("inf"));
        assert_eq!(float_to_string(1.5), "1.5");
        assert_eq!(float_to_string(1.0), "1.0");
        assert_eq!(float_to_string(1e10), "1.0E10");
        assert_eq!(float_to_string(0.0001), "1.0E-4");
        assert_eq!(float_to_string(0.001), "0.001");
        assert_eq!(double_to_string(1234567.0), "1234567.0");
        assert_eq!(double_to_string(12345678.0), "1.2345678E7");
        // The fewest digits are two where one digit is not the closest.
        assert_eq!(float_to_string(f32::from_bits(1)), "1.4E-45");
        assert_eq!(double_to_string(f64::from_bits(1)), "4.9E-324");
        assert_eq!(double_to_string(1e23), "1.0E23");
        assert_eq!(trim("\t 1 \u{a0}\n"), "1 \u{a0}");
    }
}
