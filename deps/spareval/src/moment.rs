//! owlmake: dates, times and durations, and what a query computes of them.
//!
//! A value is held by the fields it is written in, and an operation gives the fields it is
//! made of: `PT90M` is ninety minutes and no hours, twice `PT90M` is `PT180M`, and a date
//! and time less another is a duration with its days, hours, minutes and milliseconds.

use crate::eval::{Dialect, Rules};
use crate::number::double_to_string;
use oxrdf::vocab::xsd;
use oxrdf::{Literal, LiteralRef, NamedNodeRef};
use spargebra::algebra::Function;

/// A decimal number with the fraction digits it is written with: `digits` over ten to the
/// `scale`.
#[derive(Clone, Copy, Debug)]
struct Number {
    digits: i128,
    scale: i32,
}

impl Number {
    const ZERO: Self = Self { digits: 0, scale: 0 };

    fn whole(digits: i128) -> Self {
        Self { digits, scale: 0 }
    }

    fn parse(text: &str) -> Option<Self> {
        let (mantissa, exponent) = match text.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
            None => (text, 0),
        };
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits = format!("{whole}{fraction}").parse().ok()?;
        Some(Self { digits, scale: i32::try_from(fraction.len()).ok()? - exponent })
    }

    /// The number an operand is: an integer, a decimal, or a double by the shortest decimal
    /// that is it.
    fn of(literal: LiteralRef<'_>) -> Option<Self> {
        let value = literal.value();
        match literal.datatype() {
            xsd::DOUBLE => {
                let value: f64 = value.parse().ok().filter(|value: &f64| value.is_finite())?;
                Self::parse(&double_to_string(value))
            }
            xsd::DECIMAL if !value.contains(['e', 'E']) => Self::parse(value),
            datatype if crate::number::is_integer(value, datatype) => Self::parse(value),
            _ => None,
        }
    }

    fn over(self, scale: i32) -> Option<i128> {
        let zeros = u32::try_from(scale - self.scale).ok()?;
        self.digits.checked_mul(10_i128.checked_pow(zeros)?)
    }

    fn add(self, other: Self) -> Option<Self> {
        let scale = self.scale.max(other.scale);
        Some(Self { digits: self.over(scale)?.checked_add(other.over(scale)?)?, scale })
    }

    fn mul(self, other: Self) -> Option<Self> {
        Some(Self { digits: self.digits.checked_mul(other.digits)?, scale: self.scale + other.scale })
    }

    /// One over the number. `None` where that has no last digit.
    fn inverse(self) -> Option<Self> {
        (-self.scale..=40).find_map(|scale| {
            let ones = 10_i128.checked_pow(u32::try_from(self.scale + scale).ok()?)?;
            (self.digits != 0 && ones % self.digits == 0).then(|| Self { digits: ones / self.digits, scale })
        })
    }

    /// The whole number of it towards zero.
    fn truncated(self) -> Option<i128> {
        if self.scale <= 0 {
            return self.over(0);
        }
        Some(10_i128.checked_pow(self.scale.unsigned_abs()).map_or(0, |ones| self.digits / ones))
    }

    /// The largest whole number that sixty times is no more than it.
    fn sixties(self) -> Option<i128> {
        Some(self.truncated()?.div_euclid(60))
    }

    fn plain(self) -> String {
        let digits = self.digits.unsigned_abs().to_string();
        let sign = if self.digits < 0 { "-" } else { "" };
        match usize::try_from(self.scale) {
            Ok(0) => format!("{sign}{digits}"),
            Ok(scale) => {
                let digits = format!("{digits:0>width$}", width = scale + 1);
                let (whole, fraction) = digits.split_at(digits.len() - scale);
                format!("{sign}{whole}.{fraction}")
            }
            Err(_) if self.digits == 0 => "0".to_owned(),
            Err(_) => format!("{sign}{digits}{}", "0".repeat(self.scale.unsigned_abs() as usize)),
        }
    }
}

/// A duration: its years, months, days, hours and minutes, each `None` where it is not
/// written, and its seconds.
#[derive(Clone, Debug)]
struct Duration {
    negative: bool,
    fields: [Option<i128>; 5],
    seconds: Option<Number>,
}

/// How many of the next field each field is, but for a month, which is no number of days.
const PARTS: [i128; 5] = [12, 0, 24, 60, 60];

impl Duration {
    fn parse(text: &str, datatype: NamedNodeRef<'_>) -> Option<Self> {
        let (negative, rest) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
        let mut rest = rest.strip_prefix('P')?;
        let (mut fields, mut seconds) = ([None; 5], None);
        let (mut next, mut in_time) = (0, false);
        while !rest.is_empty() {
            if let Some(time) = rest.strip_prefix('T').filter(|time| !in_time && !time.is_empty()) {
                (rest, in_time, next) = (time, true, 3);
                continue;
            }
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').filter(|end| *end > 0)?;
            let (number, unit) = (&rest[..end], rest[end..].chars().next()?);
            let field = match (unit, in_time) {
                ('Y', false) => 0,
                ('M', false) => 1,
                ('D', false) => 2,
                ('H', true) => 3,
                ('M', true) => 4,
                ('S', true) => 5,
                _ => return None,
            };
            if field < next {
                return None;
            }
            if field == 5 {
                if number.starts_with('.') || number.ends_with('.') || number.matches('.').count() > 1 {
                    return None;
                }
                seconds = Some(Number::parse(number)?);
            } else {
                fields[field] = Some(number.parse().ok()?);
            }
            (next, rest) = (field + 1, &rest[end + 1..]);
        }
        let duration = Self { negative, fields, seconds };
        let fits = match datatype {
            xsd::YEAR_MONTH_DURATION => duration.is_year_month(),
            xsd::DAY_TIME_DURATION => duration.is_day_time(),
            _ => duration.is_year_month() || !duration.is_empty(),
        };
        fits.then_some(duration)
    }

    fn is_empty(&self) -> bool {
        self.seconds.is_none() && self.fields.iter().all(Option::is_none)
    }

    fn is_year_month(&self) -> bool {
        !self.is_empty() && self.seconds.is_none() && self.fields[2..].iter().all(Option::is_none)
    }

    fn is_day_time(&self) -> bool {
        !self.is_empty() && self.fields[..2].iter().all(Option::is_none)
    }

    /// The fields with the sign of the whole, one that is not written as zero.
    fn signed(&self) -> Option<[Number; 6]> {
        let sign = Number::whole(if self.negative { -1 } else { 1 });
        let mut all = [Number::ZERO; 6];
        for (at, one) in all.iter_mut().enumerate() {
            let field = if at == 5 { self.seconds } else { self.fields[at].map(Number::whole) };
            *one = field.unwrap_or(Number::ZERO).mul(sign)?;
        }
        Some(all)
    }

    /// Its months, or its seconds without their fraction.
    fn whole_units(&self) -> Option<i128> {
        let [years, months, days, hours, minutes, seconds] = self.signed()?.map(Number::truncated);
        if self.is_year_month() {
            return Some(years? * 12 + months?);
        }
        Some(((days? * 24 + hours?) * 60 + minutes?) * 60 + seconds?)
    }

    fn negated(&self) -> Self {
        Self { negative: !self.negative, ..self.clone() }
    }

    /// `None` where the months and the days of the sum have two signs.
    fn add(&self, other: &Self) -> Option<Self> {
        let (a, b) = (self.signed()?, other.signed()?);
        let mut sum = [Number::ZERO; 6];
        for at in 0..6 {
            sum[at] = a[at].add(b[at])?;
        }
        same_sign(&mut sum, 0, 2)?;
        same_sign(&mut sum, 2, 6)?;
        let negative = sum.iter().any(|field| field.digits < 0);
        if negative && sum.iter().any(|field| field.digits > 0) {
            return None;
        }
        let mut fields = [None; 5];
        for at in 0..5 {
            let written = self.fields[at].is_some() || other.fields[at].is_some();
            fields[at] = Some(sum[at].truncated()?.abs()).filter(|field| written || *field != 0);
        }
        let seconds = Number { digits: sum[5].digits.abs(), ..sum[5] };
        let written = self.seconds.is_some() || other.seconds.is_some();
        Some(Self { negative, fields, seconds: Some(seconds).filter(|seconds| written || seconds.digits != 0) })
    }

    /// `None` where a part of a month is left over.
    fn times(&self, factor: Number) -> Option<Self> {
        let by = Number { digits: factor.digits.abs(), ..factor };
        let (mut fields, mut carry) = ([None; 5], Number::ZERO);
        for at in 0..5 {
            let product = Number::whole(self.fields[at].unwrap_or(0)).mul(by)?.add(carry)?;
            let whole = product.truncated()?;
            let rest = product.add(Number::whole(-whole))?;
            if at == 1 && rest.digits != 0 {
                return None;
            }
            carry = if at == 1 { Number::ZERO } else { rest.mul(Number::whole(PARTS[at]))? };
            fields[at] = Some(whole).filter(|whole| *whole != 0 || self.fields[at].is_some());
        }
        let seconds = match self.seconds {
            Some(seconds) => seconds.mul(by)?.add(carry)?,
            None => carry,
        };
        let seconds = Some(seconds).filter(|seconds| seconds.digits != 0 || self.seconds.is_some());
        Some(Self { negative: self.negative != (factor.digits < 0), fields, seconds })
    }

    /// A duration of so many milliseconds, with the fields up to its largest.
    fn of_milliseconds(milliseconds: i128) -> Self {
        let rest = milliseconds.abs();
        let minutes = rest / 60_000;
        let (hours, days) = (minutes / 60, minutes / 1440);
        let some = |all: i128, own: i128| (all != 0).then_some(own);
        Self {
            negative: milliseconds < 0,
            fields: [None, None, some(days, days), some(hours, hours % 24), some(minutes, minutes % 60)],
            seconds: Some(Number { digits: rest % 60_000, scale: 3 }),
        }
    }

    fn text(&self) -> String {
        let nothing = self.fields.iter().flatten().all(|field| *field == 0)
            && self.seconds.is_none_or(|seconds| seconds.digits == 0);
        let mut text = String::from(if self.negative && !nothing { "-P" } else { "P" });
        for (at, unit) in "YMDHM".chars().enumerate() {
            if at == 3 && (self.fields[3].is_some() || self.fields[4].is_some() || self.seconds.is_some()) {
                text.push('T');
            }
            if let Some(field) = self.fields[at] {
                text.push_str(&format!("{field}{unit}"));
            }
        }
        if let Some(seconds) = self.seconds {
            text.push_str(&format!("{}S", seconds.plain()));
        }
        text
    }
}

/// Give the fields from `start` to `end` one sign, that of the first that is not zero, by
/// taking from each what the one after it is short of.
fn same_sign(fields: &mut [Number; 6], start: usize, end: usize) -> Option<()> {
    loop {
        let (mut touched, mut sign) = (false, 0);
        for at in start..end {
            if sign * fields[at].digits.signum() < 0 {
                touched = true;
                let part = PARTS[at - 1];
                let whole = Number { digits: fields[at].digits.abs(), ..fields[at] };
                let less = whole.truncated()?;
                let exact = whole.add(Number::whole(-less))?.digits == 0;
                let taken = less / part + i128::from(less % part != 0 || !exact);
                let taken = if fields[at].digits > 0 { -taken } else { taken };
                fields[at - 1] = fields[at - 1].add(Number::whole(-taken))?;
                fields[at] = fields[at].add(Number::whole(taken * part))?;
            }
            if fields[at].digits != 0 {
                sign = fields[at].digits.signum();
            }
        }
        if !touched {
            return Some(());
        }
    }
}

/// A date and time, a date, a time, or a part of a date: the fields it is written in.
#[derive(Clone, Copy, Debug, Default)]
struct Moment {
    year: Option<i128>,
    month: Option<i128>,
    day: Option<i128>,
    hour: Option<i128>,
    minute: Option<i128>,
    second: Option<i128>,
    fraction: Option<Number>,
    /// The minutes ahead of the universal time.
    zone: Option<i128>,
}

fn days_in_month(year: i128, month: i128) -> i128 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || year % 100 != 0 && year % 4 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

impl Moment {
    fn parse(text: &str, datatype: NamedNodeRef<'_>, rules: Rules) -> Option<Self> {
        /// The number in the next `digits` digits.
        fn number(rest: &mut &str, digits: usize) -> Option<i128> {
            let (number, after) = rest.split_at_checked(digits)?;
            *rest = after;
            number.bytes().all(|c| c.is_ascii_digit()).then(|| number.parse().ok())?
        }
        fn sign(rest: &mut &str, sign: &str) -> Option<()> {
            *rest = rest.strip_prefix(sign)?;
            Some(())
        }
        let (mut moment, mut rest) = (Self::default(), text);
        let (year, month, day, time) = match datatype {
            xsd::DATE_TIME => (true, true, true, true),
            xsd::DATE => (true, true, true, false),
            xsd::TIME => (false, false, false, true),
            xsd::G_YEAR => (true, false, false, false),
            xsd::G_YEAR_MONTH => (true, true, false, false),
            xsd::G_MONTH => (false, true, false, false),
            xsd::G_MONTH_DAY => (false, true, true, false),
            xsd::G_DAY => (false, false, true, false),
            _ => return None,
        };
        if year {
            let (before, digits) = rest.strip_prefix('-').map_or((1, rest), |digits| (-1, digits));
            let length = digits.bytes().take_while(u8::is_ascii_digit).count();
            if length < 4 || length > 4 && digits.starts_with('0') {
                return None;
            }
            rest = digits;
            let year = number(&mut rest, length)?;
            if year == 0 && (rules.dialect == Dialect::Query || before < 0) {
                return None;
            }
            moment.year = Some(before * year);
        } else if month || day {
            sign(&mut rest, "-")?;
        }
        if month {
            sign(&mut rest, "-")?;
            moment.month = Some(number(&mut rest, 2).filter(|month| (1..=12).contains(month))?);
        } else if day {
            sign(&mut rest, "-")?;
        }
        if day {
            sign(&mut rest, "-")?;
            // A leap year's, where there is no year.
            let most = days_in_month(moment.year.unwrap_or(0), moment.month.unwrap_or(1));
            moment.day = Some(number(&mut rest, 2).filter(|day| (1..=most).contains(day))?);
        }
        if time {
            if day {
                sign(&mut rest, "T")?;
            }
            let hour = number(&mut rest, 2).filter(|hour| *hour <= 24)?;
            sign(&mut rest, ":")?;
            let minute = number(&mut rest, 2).filter(|minute| *minute < 60)?;
            sign(&mut rest, ":")?;
            let second = number(&mut rest, 2).filter(|second| *second < 60)?;
            if let Some(after) = rest.strip_prefix('.') {
                let length = after.bytes().take_while(u8::is_ascii_digit).count();
                let (digits, after) = after.split_at(length);
                moment.fraction = Some(Number { digits: digits.parse().ok()?, scale: i32::try_from(length).ok()? });
                rest = after;
            }
            let none = moment.fraction.is_none_or(|fraction| fraction.digits == 0);
            if hour == 24 && !(minute == 0 && second == 0 && none) {
                return None;
            }
            (moment.hour, moment.minute, moment.second) = (Some(hour), Some(minute), Some(second));
        }
        if !rest.is_empty() {
            moment.zone = Some(if rest == "Z" {
                0
            } else {
                let ahead = if rest.starts_with('-') { -1 } else { 1 };
                sign(&mut rest, if ahead < 0 { "-" } else { "+" })?;
                let hours = number(&mut rest, 2)?;
                sign(&mut rest, ":")?;
                let minutes = number(&mut rest, 2).filter(|minutes| *minutes < 60)?;
                (rest.is_empty() && hours * 60 + minutes <= 14 * 60).then_some(ahead * (hours * 60 + minutes))?
            });
        }
        Some(moment)
    }

    fn add(&self, duration: &Duration) -> Option<Self> {
        let [years, months, days, hours, minutes, seconds] = duration.signed()?;
        let whole = |number: Number| number.truncated();
        let month = self.month.unwrap_or(1) + whole(months)? - 1;
        let mut year = self.year.unwrap_or(0) + whole(years)? + month.div_euclid(12);
        let mut month = month.rem_euclid(12) + 1;
        let second = Number::whole(self.second.unwrap_or(0)).add(self.fraction.unwrap_or(Number::ZERO))?;
        let second = second.add(seconds)?;
        // Towards the minute before, where the sum is before it.
        let mut carry = second.sixties()?;
        let mut second = second.add(Number::whole(-60 * carry))?;
        if second.digits < 0 {
            carry -= 1;
            second = second.add(Number::whole(60))?;
        }
        let minute = self.minute.unwrap_or(0) + whole(minutes)? + carry;
        let hour = self.hour.unwrap_or(0) + whole(hours)? + minute.div_euclid(60);
        let day = self.day.unwrap_or(1).min(days_in_month(year, month));
        let mut day = day + whole(days)? + hour.div_euclid(24);
        // A duration of more is no date's.
        if day.abs() > 1 << 40 || year.abs() > 1 << 40 {
            return None;
        }
        loop {
            if day < 1 {
                (year, month) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
                day += days_in_month(year, month);
            } else if day > days_in_month(year, month) {
                day -= days_in_month(year, month);
                (year, month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
            } else {
                break;
            }
        }
        let whole_second = second.truncated()?;
        Some(Self {
            year: self.year.map(|_| year),
            month: self.month.map(|_| month),
            day: self.day.map(|_| day),
            hour: self.hour.map(|_| hour.rem_euclid(24)),
            minute: self.minute.map(|_| minute.rem_euclid(60)),
            second: self.second.map(|_| whole_second),
            fraction: Some(second.add(Number::whole(-whole_second))?),
            zone: self.zone,
        })
    }

    /// The milliseconds from the start of 1970, of which it has the year, the month and the day
    /// where it has none of its own.
    fn milliseconds(&self) -> i128 {
        let (year, month) = (self.year.unwrap_or(1970), self.month.unwrap_or(1));
        // The year before the year 1 is 1 BC.
        let year = if year < 0 { year + 1 } else { year };
        let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
        let day_of_year = (153 * m + 2) / 5 + self.day.unwrap_or(1) - 1;
        let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + day_of_year - 719_468;
        let minutes = (days * 24 + self.hour.unwrap_or(0)) * 60 + self.minute.unwrap_or(0) - self.zone.unwrap_or(0);
        let fraction = self.fraction.map_or(0, |fraction| {
            Number { scale: fraction.scale - 3, ..fraction }.truncated().unwrap_or(0)
        });
        (minutes * 60 + self.second.unwrap_or(0)) * 1000 + fraction
    }

    fn text(&self) -> String {
        let mut text = String::new();
        if let Some(year) = self.year {
            text.push_str(&format!("{}{:04}", if year < 0 { "-" } else { "" }, year.abs()));
        } else if self.hour.is_none() {
            text.push('-');
        }
        match (self.month, self.day) {
            (Some(month), Some(day)) => text.push_str(&format!("-{month:02}-{day:02}")),
            (Some(month), None) => text.push_str(&format!("-{month:02}")),
            (None, Some(day)) => text.push_str(&format!("--{day:02}")),
            (None, None) => {}
        }
        if let (Some(hour), Some(minute), Some(second)) = (self.hour, self.minute, self.second) {
            if self.day.is_some() {
                text.push('T');
            }
            text.push_str(&format!("{hour:02}:{minute:02}:{second:02}"));
            text.push_str(self.fraction.map(Number::plain).as_deref().map_or("", |fraction| &fraction[1..]));
        }
        match self.zone {
            Some(0) => text.push('Z'),
            Some(zone) => {
                let sign = if zone < 0 { '-' } else { '+' };
                text.push_str(&format!("{sign}{:02}:{:02}", zone.abs() / 60, zone.abs() % 60));
            }
            None => {}
        }
        text
    }
}

fn is_moment(datatype: NamedNodeRef<'_>) -> bool {
    [
        xsd::DATE_TIME,
        xsd::DATE,
        xsd::TIME,
        xsd::G_YEAR,
        xsd::G_YEAR_MONTH,
        xsd::G_MONTH,
        xsd::G_MONTH_DAY,
        xsd::G_DAY,
    ]
    .contains(&datatype)
}

fn is_duration(datatype: NamedNodeRef<'_>) -> bool {
    [xsd::DURATION, xsd::DAY_TIME_DURATION, xsd::YEAR_MONTH_DURATION].contains(&datatype)
}

/// Whether [`compute`] is what works out an operation with an operand of this datatype.
pub fn is_temporal(datatype: NamedNodeRef<'_>) -> bool {
    is_moment(datatype) || is_duration(datatype)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// What `operator` gives for two operands of which one is a date, a time or a duration. `None`
/// where it is an error.
pub fn compute(operator: Operator, a: LiteralRef<'_>, b: LiteralRef<'_>, rules: Rules) -> Option<Literal> {
    let duration = |a: LiteralRef<'_>| is_duration(a.datatype()).then(|| Duration::parse(a.value(), a.datatype()))?;
    let moment = |a: LiteralRef<'_>| Moment::parse(a.value(), a.datatype(), rules);
    let sum = |at: LiteralRef<'_>, duration: &Duration| {
        let datatype = match at.datatype() {
            own @ (xsd::DATE_TIME | xsd::DATE | xsd::TIME) => own,
            _ if rules.faults.date_time_of_a_part => xsd::DATE_TIME,
            _ => return None,
        };
        Some(Literal::new_typed_literal(moment(at)?.add(duration)?.text(), datatype))
    };
    match operator {
        Operator::Add | Operator::Subtract => {
            let less = operator == Operator::Subtract;
            match (is_duration(a.datatype()), is_duration(b.datatype())) {
                (true, true) => {
                    let (one, other) = (duration(a)?, duration(b)?);
                    let sum = one.add(&if less { other.negated() } else { other })?;
                    let alike = a.datatype() == b.datatype();
                    let datatype = if alike { a.datatype() } else { xsd::DURATION };
                    Some(Literal::new_typed_literal(sum.text(), datatype))
                }
                (false, true) => {
                    let duration = duration(b)?;
                    sum(a, &if less { duration.negated() } else { duration })
                }
                (true, false) if !less && rules.dialect != Dialect::Arq => sum(b, &duration(a)?),
                (false, false) if less => {
                    let (one, other) = (moment(a)?, moment(b)?);
                    if one.zone.is_some() != other.zone.is_some() {
                        return None;
                    }
                    let between = Duration::of_milliseconds(one.milliseconds() - other.milliseconds());
                    Some(Literal::new_typed_literal(between.text(), xsd::DURATION))
                }
                _ => None,
            }
        }
        Operator::Multiply => {
            let product = duration(a).filter(Duration::is_day_time)?.times(Number::of(b)?)?;
            let datatype = if rules.dialect == Dialect::Arq { xsd::DURATION } else { xsd::DAY_TIME_DURATION };
            Some(Literal::new_typed_literal(product.text(), datatype))
        }
        // How many times the one is in the other, by their whole seconds or their months.
        Operator::Divide if rules.dialect == Dialect::Arq && is_duration(b.datatype()) => {
            let (one, other) = (duration(a)?, duration(b)?);
            if !(one.is_day_time() && other.is_day_time() || one.is_year_month() && other.is_year_month()) {
                return None;
            }
            // Without their signs.
            let units = |duration: &Duration| duration.whole_units().map(|units| units.abs() as f64);
            let times = units(&one)? / units(&other).filter(|units| *units != 0.0)?;
            Some(Literal::new_typed_literal(Number::parse(&double_to_string(times))?.plain(), xsd::DECIMAL))
        }
        Operator::Divide if rules.dialect == Dialect::Arq => {
            let part = duration(a)?.times(Number::of(b)?.inverse()?)?;
            Some(Literal::new_typed_literal(part.text(), xsd::DURATION))
        }
        Operator::Divide => None,
    }
}

/// The part of a duration that `function` takes, without its sign. A part it is not written
/// with is zero.
pub fn duration_part(function: &Function, literal: LiteralRef<'_>) -> Option<Literal> {
    let duration = is_duration(literal.datatype()).then(|| Duration::parse(literal.value(), literal.datatype()))??;
    let at = match function {
        Function::Year => 0,
        Function::Month => 1,
        Function::Day => 2,
        Function::Hours => 3,
        Function::Minutes => 4,
        _ => {
            let seconds = duration.seconds.map_or_else(|| "0.0".to_owned(), Number::plain);
            let seconds = if seconds.contains('.') { seconds } else { format!("{seconds}.0") };
            return Some(Literal::new_typed_literal(seconds, xsd::DECIMAL));
        }
    };
    Some(Literal::new_typed_literal(duration.fields[at].unwrap_or(0).to_string(), xsd::INTEGER))
}

/// Whether the text of a date or a time is one its datatype has.
pub fn is_written_right(literal: LiteralRef<'_>, rules: Rules) -> bool {
    if is_duration(literal.datatype()) {
        Duration::parse(literal.value(), literal.datatype()).is_some()
    } else {
        Moment::parse(literal.value(), literal.datatype(), rules).is_some()
    }
}

/// `literal` as the date, time or duration `datatype`. A date gives its year and its month
/// without a time zone.
pub fn cast(literal: LiteralRef<'_>, datatype: NamedNodeRef<'_>, rules: Rules) -> Option<Literal> {
    let (value, own) = (literal.value(), literal.datatype());
    let made = |text: String| Some(Literal::new_typed_literal(text, datatype));
    if own == datatype || own == xsd::STRING {
        let made = Literal::new_typed_literal(value, datatype);
        let bare = Literal::new_typed_literal(crate::number::without_blanks(value), datatype);
        let written = if own == datatype { &bare } else { &made };
        return is_written_right(written.as_ref(), rules).then_some(made);
    }
    if is_duration(datatype) {
        let duration = is_duration(own).then(|| Duration::parse(value, own))??;
        let [years, months, days, hours, minutes] = duration.fields;
        return match datatype {
            xsd::YEAR_MONTH_DURATION if duration.is_day_time() => made("P0M".to_owned()),
            xsd::DAY_TIME_DURATION if duration.is_year_month() => made("PT0S".to_owned()),
            xsd::YEAR_MONTH_DURATION => {
                made(Duration { fields: [years, months, None, None, None], seconds: None, ..duration }.text())
            }
            xsd::DAY_TIME_DURATION => {
                made(Duration { fields: [None, None, days, hours, minutes], ..duration }.text())
            }
            _ => made(value.to_owned()),
        };
    }
    if ![xsd::DATE_TIME, xsd::DATE].contains(&own) {
        return None;
    }
    let moment = Moment::parse(value, own, rules)?;
    let (year, month, day) = (moment.year?, moment.month?, moment.day?);
    let zone = zone(literal)?;
    let year = if year < 0 { format!("-{:03}", -year) } else { format!("{year:04}") };
    match datatype {
        xsd::DATE_TIME => made(format!("{year}-{month:02}-{day:02}T00:00:00{zone}")),
        xsd::DATE => made(format!("{year}-{month:02}-{day:02}{zone}")),
        xsd::TIME => made(value.split_once('T')?.1.to_owned()),
        xsd::G_YEAR => made(year),
        xsd::G_YEAR_MONTH => made(format!("{year}-{month:02}")),
        xsd::G_MONTH => made(format!("--{month:02}")),
        xsd::G_MONTH_DAY => made(format!("--{month:02}-{day:02}")),
        xsd::G_DAY => made(format!("---{day:02}")),
        _ => None,
    }
}

/// The time zone a date or a time is written with, empty where it has none.
pub fn zone(literal: LiteralRef<'_>) -> Option<&str> {
    let (value, datatype) = (literal.value(), literal.datatype());
    is_moment(datatype).then(|| &value[value.len() - written_zone(value, datatype)..])
}

/// How far that is ahead of the universal time. `None` where there is none.
pub fn zone_ahead(literal: LiteralRef<'_>) -> Option<Literal> {
    let zone = zone(literal).filter(|zone| !zone.is_empty())?;
    let sign = if zone.starts_with('-') { "-" } else { "" };
    let number = |at: std::ops::Range<usize>, unit: char| {
        let number: u8 = zone.get(at)?.parse().ok()?;
        (number > 0).then(|| format!("{number}{unit}"))
    };
    let time = [number(1..3, 'H'), number(4..6, 'M')].into_iter().flatten().collect::<String>();
    let time = if time.is_empty() { "0S".to_owned() } else { time };
    Some(Literal::new_typed_literal(format!("{sign}PT{time}"), xsd::DAY_TIME_DURATION))
}

/// How long the time zone at the end of a date is.
fn written_zone(text: &str, datatype: NamedNodeRef<'_>) -> usize {
    let time = if datatype == xsd::DATE_TIME { text.find('T').unwrap_or(0) } else { text.len().saturating_sub(6) };
    if text.ends_with('Z') {
        1
    } else if text[time..].contains(':') && text[text.len().saturating_sub(6)..].starts_with(['+', '-']) {
        6
    } else {
        0
    }
}
