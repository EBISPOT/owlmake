//! The numbers an expression computes: integers and decimals of any size, how a
//! number is written, and the casts between numbers and text.

use crate::eval::Rules;
use std::cmp::Ordering;
use std::str::FromStr;
use std::sync::atomic::{self, AtomicBool};
use crate::java_11;

use num_bigint::{BigInt, Sign};
use oxrdf::vocab::xsd;
use oxrdf::{Literal, LiteralRef, NamedNodeRef, Term};
use oxsdatatypes::{Boolean, Double, Float};

/// The fraction digits a quotient without a finite expansion is rounded to.
const QUOTIENT_DIGITS: u32 = 24;

/// A decimal number, exact whatever its size.
///
/// Its value is `digits` over ten to the `scale`. The last fraction digit is
/// never a zero, so each value has one form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Decimal {
    digits: BigInt,
    scale: u32,
}

fn ten_to(power: u32) -> BigInt {
    BigInt::from(10).pow(power)
}

impl Decimal {
    fn new(mut digits: BigInt, mut scale: u32) -> Self {
        if digits.sign() == Sign::NoSign {
            scale = 0;
        }
        let ten = BigInt::from(10);
        while scale > 0 && (&digits % &ten).sign() == Sign::NoSign {
            digits /= &ten;
            scale -= 1;
        }
        Self { digits, scale }
    }

    /// The digits of both over one scale.
    fn aligned(&self, other: &Self) -> (BigInt, BigInt, u32) {
        let scale = self.scale.max(other.scale);
        let over = |d: &Self| &d.digits * ten_to(scale - d.scale);
        (over(self), over(other), scale)
    }

    pub fn is_zero(&self) -> bool {
        self.digits.sign() == Sign::NoSign
    }

    #[must_use]
    pub fn add(&self, other: &Self) -> Self {
        let (a, b, scale) = self.aligned(other);
        Self::new(a + b, scale)
    }

    #[must_use]
    pub fn sub(&self, other: &Self) -> Self {
        self.add(&other.neg())
    }

    #[must_use]
    pub fn mul(&self, other: &Self) -> Self {
        Self::new(&self.digits * &other.digits, self.scale + other.scale)
    }

    /// The quotient: exact where it has a finite expansion, else to
    /// [`QUOTIENT_DIGITS`] fraction digits, a half to the even digit. `None` by
    /// zero.
    pub fn checked_div(&self, other: &Self) -> Option<Self> {
        if other.is_zero() {
            return None;
        }
        let (dividend, divisor, _) = self.aligned(other);
        // A quotient whose divisor, in lowest terms, is made of twos and fives
        // alone ends after as many digits as the greater of the two has factors.
        let mut lowest = (&divisor / greatest_common_divisor(&dividend, &divisor)).magnitude().clone();
        let mut digits = 0;
        for factor in [2_u32, 5] {
            let mut factors = 0;
            while (&lowest % factor) == num_bigint::BigUint::ZERO {
                lowest /= factor;
                factors += 1;
            }
            digits = digits.max(factors);
        }
        let finite = lowest == num_bigint::BigUint::from(1_u32);
        let digits = if finite { digits } else { QUOTIENT_DIGITS };
        let scaled = dividend * ten_to(digits);
        let mut quotient = &scaled / &divisor;
        let rest = &scaled % &divisor;
        let away = match (rest.magnitude() * 2_u32).cmp(divisor.magnitude()) {
            Ordering::Less => false,
            Ordering::Equal => (&quotient % 2_i32).sign() != Sign::NoSign,
            Ordering::Greater => true,
        };
        if away {
            let negative = (scaled.sign() == Sign::Minus) != (divisor.sign() == Sign::Minus);
            quotient += if negative { -1_i32 } else { 1 };
        }
        Some(Self::new(quotient, digits))
    }

    #[must_use]
    pub fn neg(&self) -> Self {
        Self { digits: -&self.digits, scale: self.scale }
    }

    #[must_use]
    pub fn abs(&self) -> Self {
        Self { digits: self.digits.magnitude().clone().into(), scale: self.scale }
    }

    #[must_use]
    pub fn floor(&self) -> Self {
        let one = ten_to(self.scale);
        let mut whole = &self.digits / &one;
        if self.digits.sign() == Sign::Minus && self.scale > 0 {
            whole -= 1;
        }
        Self::new(whole, 0)
    }

    #[must_use]
    pub fn ceil(&self) -> Self {
        self.neg().floor().neg()
    }

    /// The nearest whole number, the greater of two as near.
    #[must_use]
    pub fn round(&self) -> Self {
        self.add(&Self::new(5.into(), 1)).floor()
    }

    /// The whole part.
    fn whole(&self) -> BigInt {
        &self.digits / ten_to(self.scale)
    }

    fn scientific(&self) -> String {
        format!("{}e-{}", self.digits, self.scale)
    }

    /// The shortest decimal that reads back as `value`, unless that is no number
    /// or infinite.
    pub fn from_f64(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        // Without an exponent, however large or small.
        value.to_string().parse().ok()
    }

    /// The number without a fraction where it is whole.
    pub fn plain(&self) -> String {
        let digits = self.digits.magnitude().to_string();
        let sign = if self.digits.sign() == Sign::Minus { "-" } else { "" };
        let scale = self.scale as usize;
        if scale == 0 {
            return format!("{sign}{digits}");
        }
        let digits = format!("{digits:0>width$}", width = scale + 1);
        let (whole, fraction) = digits.split_at(digits.len() - scale);
        format!("{sign}{whole}.{fraction}")
    }
}

/// The form a computed `xsd:decimal` is written in: always with a fraction.
impl std::fmt::Display for Decimal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.plain())?;
        if self.scale == 0 {
            f.write_str(".0")?;
        }
        Ok(())
    }
}

fn greatest_common_divisor(a: &BigInt, b: &BigInt) -> BigInt {
    let (mut a, mut b) = (a.clone(), b.clone());
    while b.sign() != Sign::NoSign {
        let rest = &a % &b;
        a = b;
        b = rest;
    }
    a
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b, _) = self.aligned(other);
        a.cmp(&b)
    }
}

/// A whole number, exact whatever its size.
///
/// One that fits 64 bits is held in them, so each value has one form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Integer {
    Small(i64),
    Big(BigInt),
}

impl Integer {
    fn into_big(self) -> BigInt {
        match self {
            Self::Small(value) => value.into(),
            Self::Big(value) => value,
        }
    }

    /// `small` of the two where that does not overflow, else `big` of them.
    fn of_both(
        self,
        other: Self,
        small: impl FnOnce(i64, i64) -> Option<i64>,
        big: impl FnOnce(BigInt, BigInt) -> BigInt,
    ) -> Self {
        if let (Self::Small(a), Self::Small(b)) = (&self, &other) {
            if let Some(value) = small(*a, *b) {
                return Self::Small(value);
            }
        }
        big(self.into_big(), other.into_big()).into()
    }

    #[must_use]
    pub fn add(self, other: Self) -> Self {
        self.of_both(other, i64::checked_add, |a, b| a + b)
    }

    #[must_use]
    pub fn sub(self, other: Self) -> Self {
        self.of_both(other, i64::checked_sub, |a, b| a - b)
    }

    #[must_use]
    pub fn mul(self, other: Self) -> Self {
        self.of_both(other, i64::checked_mul, |a, b| a * b)
    }

    #[must_use]
    pub fn neg(self) -> Self {
        Self::Small(0).sub(self)
    }

    #[must_use]
    pub fn abs(self) -> Self {
        if self < Self::Small(0) { self.neg() } else { self }
    }

    pub fn is_zero(&self) -> bool {
        *self == Self::Small(0)
    }

    /// The number as a count of something, `None` for one below zero or too large.
    pub fn as_count(&self) -> Option<usize> {
        match self {
            Self::Small(value) => usize::try_from(*value).ok(),
            Self::Big(_) => None,
        }
    }
}

impl From<BigInt> for Integer {
    fn from(value: BigInt) -> Self {
        match i64::try_from(&value) {
            Ok(value) => Self::Small(value),
            Err(_) => Self::Big(value),
        }
    }
}

impl From<i64> for Integer {
    fn from(value: i64) -> Self {
        Self::Small(value)
    }
}

impl From<u8> for Integer {
    fn from(value: u8) -> Self {
        Self::Small(value.into())
    }
}

impl std::fmt::Display for Integer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Small(value) => value.fmt(f),
            Self::Big(value) => value.fmt(f),
        }
    }
}

/// Text that is not an `xsd:integer`.
#[derive(Debug)]
pub struct NotAnInteger;

impl FromStr for Integer {
    type Err = NotAnInteger;

    fn from_str(text: &str) -> Result<Self, NotAnInteger> {
        if let Ok(value) = text.parse() {
            return Ok(Self::Small(value));
        }
        let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(NotAnInteger);
        }
        text.parse::<BigInt>().map(Self::from).map_err(|_| NotAnInteger)
    }
}

impl PartialOrd for Integer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Integer {
    fn cmp(&self, other: &Self) -> Ordering {
        // One past 64 bits is beyond every one in them, on the side of its sign.
        match (self, other) {
            (Self::Small(a), Self::Small(b)) => a.cmp(b),
            (Self::Big(a), Self::Big(b)) => a.cmp(b),
            (Self::Small(_), Self::Big(b)) => BigInt::ZERO.cmp(b),
            (Self::Big(a), Self::Small(_)) => a.cmp(&BigInt::ZERO),
        }
    }
}

impl From<&Integer> for Double {
    fn from(value: &Integer) -> Self {
        match value {
            Integer::Small(value) => (*value as f64).into(),
            Integer::Big(value) => value.to_string().parse::<f64>().unwrap_or(f64::NAN).into(),
        }
    }
}

impl From<&Integer> for Float {
    fn from(value: &Integer) -> Self {
        match value {
            Integer::Small(value) => (*value as f32).into(),
            Integer::Big(value) => value.to_string().parse::<f32>().unwrap_or(f32::NAN).into(),
        }
    }
}

/// Text that is not an `xsd:decimal`.
#[derive(Debug)]
pub struct NotADecimal;

impl FromStr for Decimal {
    type Err = NotADecimal;

    fn from_str(text: &str) -> Result<Self, NotADecimal> {
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        let digits = format!("{whole}{fraction}");
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(NotADecimal);
        }
        let digits: BigInt = digits.parse().map_err(|_| NotADecimal)?;
        let digits = if text.starts_with('-') { -digits } else { digits };
        Ok(Self::new(digits, u32::try_from(fraction.len()).map_err(|_| NotADecimal)?))
    }
}

impl From<Integer> for Decimal {
    fn from(value: Integer) -> Self {
        Self { digits: value.into_big(), scale: 0 }
    }
}

impl From<oxsdatatypes::Decimal> for Decimal {
    fn from(value: oxsdatatypes::Decimal) -> Self {
        // One writes what the other reads.
        value.to_string().parse().unwrap_or_else(|_| Self::new(BigInt::ZERO, 0))
    }
}

impl From<&Decimal> for Double {
    fn from(value: &Decimal) -> Self {
        value.scientific().parse::<f64>().unwrap_or(f64::NAN).into()
    }
}

impl From<&Decimal> for Float {
    fn from(value: &Decimal) -> Self {
        value.scientific().parse::<f32>().unwrap_or(f32::NAN).into()
    }
}

/// Whether numbers are printed as [`java_11`] says.
static AS_JAVA_11: AtomicBool = AtomicBool::new(false);

/// Have this process print numbers of floating point as Java 11 does, or as Java does from
/// release 19 on.
pub fn print_as_java_11(as_java_11: bool) {
    AS_JAVA_11.store(as_java_11, atomic::Ordering::Relaxed);
}

fn is_as_java_11() -> bool {
    AS_JAVA_11.load(atomic::Ordering::Relaxed)
}

/// `v` printed as `Float.toString` prints it.
pub fn float_to_string(v: f32) -> String {
    let a = v.abs();
    let digits = match is_as_java_11() && a.is_finite() && a > 0.0 {
        true => java_11::float(a),
        false => shortest(&format!("{a:e}"), &format!("{a:.1e}"), || format!("{a:.160e}"), |s| {
            s.parse::<f32>().ok() == Some(a)
        }),
    };
    java_decimal(v.is_nan(), v.is_infinite(), v.is_sign_negative(), v == 0.0, &digits)
}

/// `v` printed as `Double.toString` prints it.
pub fn double_to_string(v: f64) -> String {
    let a = v.abs();
    let digits = match is_as_java_11() && a.is_finite() && a > 0.0 {
        true => java_11::double(a),
        false => shortest(&format!("{a:e}"), &format!("{a:.1e}"), || format!("{a:.800e}"), |s| {
            s.parse::<f64>().ok() == Some(a)
        }),
    };
    java_decimal(v.is_nan(), v.is_infinite(), v.is_sign_negative(), v == 0.0, &digits)
}

/// The decimal a finite number prints as, in Rust's `{:e}` form: the closest
/// of the fewest digits that read back as the number (`reads_back`), counting
/// two digits as few as one, and of two equally close the one ending in an
/// even digit. `sci` is the shortest Rust finds, `two` the closest two digits,
/// and `exact` the number's full expansion.
fn shortest(sci: &str, two: &str, exact: impl Fn() -> String, reads_back: impl Fn(&str) -> bool) -> String {
    let Some((m, e)) = sci.split_once('e') else { return sci.to_string() };
    let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() == 1 {
        return if reads_back(two) { two.to_string() } else { sci.to_string() };
    }
    // Halfway between two of its length, the number lies one digit further
    // out on a 5 and ends there.
    let exact = exact();
    let Some((xm, xe)) = exact.split_once('e') else { return sci.to_string() };
    let full: String = xm.chars().filter(|c| c.is_ascii_digit()).collect();
    let full = full.trim_end_matches('0');
    if xe != e || full.len() != digits.len() + 1 || !full.ends_with('5') {
        return sci.to_string();
    }
    let below = &full[..digits.len()];
    let even = if below.ends_with(['0', '2', '4', '6', '8']) {
        below.to_string()
    } else {
        // One more in the last place, which ends in an even digit: a 9
        // carries and leaves a 0.
        let mut up: Vec<u8> = below.bytes().collect();
        let mut i = up.len();
        loop {
            if i == 0 {
                return sci.to_string();
            }
            i -= 1;
            if up[i] == b'9' {
                up[i] = b'0';
            } else {
                up[i] += 1;
                break;
            }
        }
        String::from_utf8(up).unwrap_or_default()
    };
    let candidate = format!("{}.{}e{e}", &even[..1], &even[1..]);
    if reads_back(&candidate) {
        candidate
    } else {
        sci.to_string()
    }
}

/// The digits of a finite number (`sci`, its magnitude in Rust's `{:e}` form)
/// in Java's layout: plain from 10⁻³ up to 10⁷, else `d.dddE±n`, with at least
/// one digit after the point.
fn java_decimal(nan: bool, infinite: bool, negative: bool, zero: bool, sci: &str) -> String {
    if nan {
        return "NaN".to_string();
    }
    let sign = if negative { "-" } else { "" };
    if infinite {
        return format!("{sign}Infinity");
    }
    if zero {
        return format!("{sign}0.0");
    }
    let (m, e) = sci.split_once('e').unwrap_or((sci, "0"));
    let exp: i32 = e.parse().unwrap_or(0);
    let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = match digits.trim_end_matches('0') {
        "" => "0",
        d => d,
    };
    let body = if (-3..7).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            let int: String = digits.chars().chain(std::iter::repeat('0')).take(int_len).collect();
            let frac = if digits.len() > int_len { &digits[int_len..] } else { "0" };
            format!("{int}.{frac}")
        } else {
            format!("0.{}{digits}", "0".repeat((-exp - 1) as usize))
        }
    } else {
        let frac = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{}.{frac}E{exp}", &digits[..1])
    };
    format!("{sign}{body}")
}

fn not_finite(value: f64) -> Option<&'static str> {
    if value.is_nan() {
        Some("NaN")
    } else if value.is_infinite() {
        Some(if value > 0.0 { "INF" } else { "-INF" })
    } else {
        None
    }
}

/// The nearest whole number, the greater of two as near. `single` says the number is an
/// `xsd:float`.
pub fn round(value: f64, single: bool, rules: Rules) -> f64 {
    let nearest = if value - value.floor() == 0.5 { value.ceil() } else { value.round() };
    let integer = if single { f64::from(nearest as i32) } else { nearest as i64 as f64 };
    let faults = rules.faults;
    let is_held = value.is_finite() && integer != 0.0 && faults.rounds_to_an_integer;
    if is_held || faults.rounds_infinity { integer } else { nearest }
}

/// A computed `xsd:integer`.
pub fn integer_literal(value: &Integer) -> Literal {
    Literal::new_typed_literal(value.to_string(), xsd::INTEGER)
}

/// A computed `xsd:decimal`: `2.0`, `1.75`.
pub fn decimal_literal(value: &Decimal) -> Literal {
    Literal::new_typed_literal(value.to_string(), xsd::DECIMAL)
}

/// A computed `xsd:double`, always with an exponent: `2.5e0`, `1.0E10`.
pub fn double_literal(value: Double) -> Literal {
    let text = match not_finite(value.into()) {
        Some(text) => text.to_owned(),
        None => {
            let text = double_to_string(value.into());
            if text.contains('E') { text } else { format!("{text}e0") }
        }
    };
    Literal::new_typed_literal(text, xsd::DOUBLE)
}

/// A computed `xsd:float`: `2.5`, `1.0E10`.
pub fn float_literal(value: Float) -> Literal {
    let value = f32::from(value);
    let text = not_finite(value.into()).map_or_else(|| float_to_string(value), str::to_owned);
    Literal::new_typed_literal(text, xsd::FLOAT)
}

/// The integer datatypes, with the least and the greatest value of each.
const INTEGERS: [(NamedNodeRef<'_>, Option<i128>, Option<i128>); 13] = [
    (xsd::INTEGER, None, None),
    (xsd::LONG, Some(i64::MIN as i128), Some(i64::MAX as i128)),
    (xsd::INT, Some(i32::MIN as i128), Some(i32::MAX as i128)),
    (xsd::SHORT, Some(i16::MIN as i128), Some(i16::MAX as i128)),
    (xsd::BYTE, Some(i8::MIN as i128), Some(i8::MAX as i128)),
    (xsd::NON_POSITIVE_INTEGER, None, Some(0)),
    (xsd::NEGATIVE_INTEGER, None, Some(-1)),
    (xsd::NON_NEGATIVE_INTEGER, Some(0), None),
    (xsd::POSITIVE_INTEGER, Some(1), None),
    (xsd::UNSIGNED_LONG, Some(0), Some(u64::MAX as i128)),
    (xsd::UNSIGNED_INT, Some(0), Some(u32::MAX as i128)),
    (xsd::UNSIGNED_SHORT, Some(0), Some(u16::MAX as i128)),
    (xsd::UNSIGNED_BYTE, Some(0), Some(u8::MAX as i128)),
];

/// A literal of an integer datatype or an `xsd:decimal` as every literal of its
/// value is written here: `"1"^^xsd:integer` for `"01"^^xsd:long` and for `1.0`.
/// `None` for one that is no such number.
pub fn plain_number(literal: LiteralRef<'_>) -> Option<Literal> {
    let datatype = literal.datatype();
    if datatype != xsd::DECIMAL && !is_integer(literal.value(), datatype) {
        return None;
    }
    let value: Decimal = literal.value().parse().ok()?;
    let datatype = if value.scale == 0 { xsd::INTEGER } else { xsd::DECIMAL };
    Some(Literal::new_typed_literal(value.plain(), datatype))
}

/// Whether [`cast`] casts to `datatype`.
pub fn is_cast(datatype: NamedNodeRef<'_>) -> bool {
    datatype != xsd::UNSIGNED_BYTE && INTEGERS.iter().any(|(t, ..)| *t == datatype)
        || [xsd::STRING, xsd::BOOLEAN, xsd::DECIMAL, xsd::DOUBLE, xsd::FLOAT].contains(&datatype)
}

/// Whether `datatype` is an integer datatype and `text` is written as it has its
/// values.
pub fn is_integer(text: &str, datatype: NamedNodeRef<'_>) -> bool {
    INTEGERS.iter().any(|(t, least, greatest)| {
        *t == datatype
            && !text.contains('.')
            && text.parse::<Decimal>().is_ok_and(|n| {
                least.is_none_or(|least| n.digits >= least.into())
                    && greatest.is_none_or(|greatest| n.digits <= greatest.into())
            })
    })
}

/// Whether the characters of `text` are those of a double: `INF` is not written `inf` or
/// `+INF`.
pub fn is_floating(text: &str) -> bool {
    ["INF", "-INF", "NaN"].contains(&text) || text.bytes().all(|b| b"0123456789+-.eE".contains(&b))
}

/// Whether `text` is written as `datatype` has its values.
fn is_written_as(text: &str, datatype: NamedNodeRef<'_>) -> bool {
    match datatype {
        xsd::STRING => true,
        xsd::DECIMAL => text.parse::<Decimal>().is_ok(),
        xsd::DOUBLE | xsd::FLOAT => is_floating(text) && text.parse::<Double>().is_ok(),
        xsd::BOOLEAN => text.parse::<Boolean>().is_ok(),
        _ => is_integer(text, datatype),
    }
}

/// The text of a number, a date or a boolean without the blanks that may stand around it, which
/// XML Schema leaves out of the value.
pub fn without_blanks(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\n', '\r'])
}

/// `term` as a value of `datatype` ([`is_cast`]), `None` where it is none.
///
/// Text and a number of another datatype keep their spelling (`07`), but that a
/// double, a float or a decimal is cast by its value to a decimal, an integer or
/// a string, which has no fraction where the number is whole. An IRI is text and
/// no number, and a blank node neither.
pub fn cast(term: &Term, datatype: NamedNodeRef<'_>, rules: Rules) -> Option<Literal> {
    let literal = match term {
        Term::NamedNode(iri) if datatype == xsd::STRING => return Some(Literal::from(iri.as_str())),
        Term::Literal(literal) => literal,
        _ => return None,
    };
    let (text, from) = (literal.value(), literal.datatype());
    if from == datatype {
        return is_written_as(without_blanks(text), datatype).then(|| literal.clone());
    }
    let as_written = |text: &str| {
        is_written_as(text, datatype).then(|| match datatype {
            xsd::STRING => Literal::from(text),
            _ => Literal::new_typed_literal(text, datatype),
        })
    };
    let floating = match from {
        _ if !is_floating(text) => None,
        xsd::DOUBLE => text.parse::<Double>().ok().map(f64::from),
        xsd::FLOAT => text.parse::<Float>().ok().map(|f| f64::from(f32::from(f))),
        _ => None,
    };
    let boolean = (from == xsd::BOOLEAN).then(|| text.parse::<Boolean>().ok().map(bool::from)).flatten();
    match datatype {
        xsd::STRING => {
            if let Some(value) = floating {
                if value == 0.0 {
                    return Some(Literal::from(if value.is_sign_negative() { "-0" } else { "0" }));
                }
                if let Some(text) = not_finite(value) {
                    return Some(Literal::from(text));
                }
                if (1e-6..1e6).contains(&value.abs()) {
                    return Some(Literal::from(Decimal::from_f64(value)?.plain()));
                }
            }
            if from == xsd::DECIMAL {
                if let Ok(value) = text.parse::<Decimal>() {
                    return Some(Literal::from(value.plain()));
                }
            }
            if let Some(value) = boolean {
                return Some(Literal::from(if value { "true" } else { "false" }));
            }
            as_written(text)
        }
        xsd::BOOLEAN => match (floating, plain_number(literal.as_ref())) {
            (Some(value), _) => {
                let is_true = value != 0.0 && (rules.faults.nan_is_true || !value.is_nan());
                as_written(if is_true { "true" } else { "false" })
            }
            (None, Some(_)) => {
                as_written(if text.parse::<Decimal>().is_ok_and(|n| !n.is_zero()) { "true" } else { "false" })
            }
            (None, None) if [xsd::DOUBLE, xsd::FLOAT].contains(&from) => None,
            (None, None) if from == xsd::STRING => match text {
                "1" | "true" => as_written("true"),
                "0" | "false" => as_written("false"),
                _ => None,
            },
            (None, None) => as_written(text),
        },
        xsd::DECIMAL => match (floating, boolean) {
            (Some(value), _) => Some(decimal_literal(&Decimal::from_f64(value)?)),
            (_, Some(value)) => as_written(if value { "1.0" } else { "0.0" }),
            _ => as_written(text),
        },
        xsd::DOUBLE | xsd::FLOAT => match boolean {
            Some(value) => as_written(if value { "1.0E0" } else { "0.0E0" }),
            None => as_written(text),
        },
        _ => {
            let value = match floating {
                Some(value) => Some(Decimal::from_f64(value)?),
                None if from == xsd::DECIMAL => text.parse::<Decimal>().ok(),
                None => None,
            };
            match (value, boolean) {
                (Some(value), _) => as_written(&value.whole().to_string()),
                (_, Some(value)) if rules.faults.plain_integers => Some(Literal::from(i64::from(value))),
                (_, Some(value)) if rules.faults.integers_out_of_range => {
                    Some(Literal::new_typed_literal(if value { "1" } else { "0" }, datatype))
                }
                (_, Some(value)) => as_written(if value { "1" } else { "0" }),
                _ => as_written(text),
            }
        }
    }
}
