//! How often a fetch is tried, how long it waits for a server and how fast it reads.
//!
//! A fetch that no recipe limits is tried up to five times, a minute for a connection
//! and five for a server that sends nothing each time. A recipe's own limits
//! (`curl --retry 4 --max-time 200`, `wget -t 3 -T 20`) stand in place of those
//! ([`Limits`]), over HTTP and over FTP.

// wasm has no network: a fetch there fails, and what it would use is unused.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::io::Read;
use std::time::{Duration, Instant};

/// How many times a fetch is tried where nothing says.
const TRIES: u32 = 5;

/// How long a connection may take to be made where nothing says.
const CONNECT: Duration = Duration::from_secs(60);

/// How long a server may send nothing before a fetch is taken to have stalled, where
/// nothing says. Without a bound a mirror fetch that stalls mid-body hangs the whole
/// build with nothing on stdout, one idle socket open and no CPU; with one, a stall is
/// another try rather than a failure.
const SILENCE: Duration = Duration::from_secs(300);

/// The longest wait ahead of another try where nothing says.
const LONGEST_DELAY: Duration = Duration::from_secs(600);

/// The limits a recipe gives a fetch, each of them absent where it gives none. Times are
/// in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// How many times it is tried in all (`curl --retry`, one more than that says;
    /// `wget --tries`), with 0 for as often as it takes where the server goes silent or
    /// the connection breaks. Absent: up to 5 times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tries: Option<u32>,
    /// A server that takes no connection is tried as often as `tries` says (`wget
    /// --retry-connrefused`). Absent: up to 5 times, and no more than `tries`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
    /// The wait ahead of each further try (`curl --retry-delay`). Absent: 1 second, then 2,
    /// 4 and so on.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "seconds")]
    #[schemars(with = "Option<f64>")]
    pub delay: Option<Duration>,
    /// The longest of those waits (`wget --waitretry`). Absent: 600 seconds, where `delay`
    /// is absent too.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "seconds")]
    #[schemars(with = "Option<f64>")]
    pub longest_delay: Option<Duration>,
    /// There is no further try once the fetch has gone on for this long (`curl
    /// --retry-max-time`).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "seconds")]
    #[schemars(with = "Option<f64>")]
    pub retry_time: Option<Duration>,
    /// How long one try may take from its start to the last byte (`curl --max-time`), and
    /// where nothing says how many `tries` there may be, how long all of them may.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "seconds")]
    #[schemars(with = "Option<f64>")]
    pub time: Option<Duration>,
    /// How long a connection may take to be made (`curl --connect-timeout`, `wget
    /// --timeout`), with 0 for as long as it likes. Absent: 60 seconds.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "seconds")]
    #[schemars(with = "Option<f64>")]
    pub connect: Option<Duration>,
    /// How long the server may send nothing (`wget --read-timeout`, `wget --timeout`), with
    /// 0 for as long as it likes. Absent: 300 seconds, or as long as `time` lasts, beside
    /// which it is not stated.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "seconds")]
    #[schemars(with = "Option<f64>")]
    pub silence: Option<Duration>,
    /// How many bytes a second are read at the most (`--limit-rate`). Absent: as many as
    /// there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<u64>,
}

/// A time as a number of seconds, a whole one where it is one.
mod seconds {
    use serde::{Deserialize as _, Deserializer, Serializer};
    use std::time::Duration;

    pub(super) fn serialize<S: Serializer>(time: &Option<Duration>, to: S) -> Result<S::Ok, S::Error> {
        match time {
            Some(time) if time.subsec_nanos() == 0 => to.serialize_u64(time.as_secs()),
            Some(time) => to.serialize_f64(time.as_secs_f64()),
            None => to.serialize_none(),
        }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Duration>, D::Error> {
        let Some(number) = Option::<f64>::deserialize(from)? else { return Ok(None) };
        if number.is_nan() || number < 0.0 {
            return Err(serde::de::Error::custom(format!("{number} is no number of seconds")));
        }
        Ok(Some(Duration::try_from_secs_f64(number).unwrap_or(Duration::MAX)))
    }
}

/// Why a try came to nothing, where another may not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The server went silent, or the connection broke.
    Lost,
    /// The server said that it cannot answer now.
    Busy,
    /// There is no server to connect to.
    Unreached,
}

impl Failed {
    /// What it is that the connection failed with `kind`.
    pub(crate) fn connecting(kind: std::io::ErrorKind) -> Failed {
        use std::io::ErrorKind::{ConnectionRefused, HostUnreachable, NetworkUnreachable, NotFound};
        match kind {
            ConnectionRefused | HostUnreachable | NetworkUnreachable | NotFound => Failed::Unreached,
            _ => Failed::Lost,
        }
    }
}

impl Limits {
    /// The limits a step of a plan file states. A fetch keeps to one of `time` and `silence`,
    /// so one that states both is refused.
    pub(crate) fn stated<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Limits, D::Error> {
        let limits = <Limits as serde::Deserialize>::deserialize(from)?;
        if limits.time.is_some() && limits.silence.is_some() {
            let why = "`limits` states `time`, how long a try may take in all, and `silence`, how long the server may \
                       send nothing: state one of them";
            return Err(serde::de::Error::custom(why));
        }
        Ok(limits)
    }

    /// Whether there are none.
    pub(crate) fn are_none(&self) -> bool {
        *self == Limits::default()
    }

    /// Whether a fetch that has gone on since `began` is tried again after `tried` tries, the
    /// last of which `failed`: true once the wait ahead of the next one is over.
    pub(crate) fn again(&self, tried: u32, began: Instant, failed: Failed) -> bool {
        let Some(delay) = self.wait_after(tried, began.elapsed(), failed) else { return false };
        std::thread::sleep(delay);
        true
    }

    /// The wait ahead of the try after `tried` of them, `gone` into the fetch, where there is
    /// to be one.
    fn wait_after(&self, tried: u32, gone: Duration, failed: Failed) -> Option<Duration> {
        let told = self.tries.unwrap_or(TRIES);
        // A server that is not there, or says it is busy, may never be otherwise, so those
        // are not tried without end.
        let most = match failed {
            Failed::Lost => told,
            Failed::Unreached if self.refused => told,
            Failed::Busy if told != 0 => told,
            Failed::Busy | Failed::Unreached => if told == 0 { TRIES } else { told.min(TRIES) },
        };
        if (most != 0 && tried >= most) || self.retry_time.is_some_and(|limit| gone >= limit) {
            return None;
        }
        let doubled = Duration::from_secs(1 << tried.saturating_sub(1).min(16));
        let (delay, longest) = self.delay.map_or((doubled, LONGEST_DELAY), |given| (given, Duration::MAX));
        let delay = delay.min(self.longest_delay.unwrap_or(longest));
        let in_time = self.tries.is_some() || self.time.is_none_or(|limit| gone.saturating_add(delay) < limit);
        in_time.then_some(delay)
    }

    /// How long a request that is tried once waits: as a fetch that nothing limits does, but
    /// `silence` for a server that sends nothing, where there is a limit to that.
    pub(crate) fn silent_for(silence: Option<Duration>) -> Waits {
        Limits { silence: Some(silence.unwrap_or_default()), ..Limits::default() }.waits(Instant::now())
    }

    /// How long the try that starts now waits, in a fetch that `began` then.
    pub(crate) fn waits(&self, began: Instant) -> Waits {
        let started = if self.tries.is_none() { began } else { Instant::now() };
        let limit = |given: Option<Duration>, otherwise| Some(given.unwrap_or(otherwise)).filter(|limit| !limit.is_zero());
        Waits {
            connect: limit(self.connect, CONNECT),
            silence: limit(self.silence, SILENCE),
            until: self.time.and_then(|time| started.checked_add(time)),
        }
    }
}

/// How long one try at a fetch waits: for a connection, for a server that sends nothing
/// and until when in all, each where there is a limit.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Waits {
    pub(crate) connect: Option<Duration>,
    pub(crate) silence: Option<Duration>,
    until: Option<Instant>,
}

impl Waits {
    /// What is left of the try's time. It is never nothing, which a socket takes for no
    /// limit.
    pub(crate) fn left(&self) -> Option<Duration> {
        self.until.map(|until| until.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)))
    }

    /// `limit`, or what is left of the try's time where that is less.
    pub(crate) fn within(&self, limit: Option<Duration>) -> Option<Duration> {
        [limit, self.left()].into_iter().flatten().min()
    }

    /// Whether the try's time is over.
    pub(crate) fn over(&self) -> bool {
        self.until.is_some_and(|until| Instant::now() >= until)
    }
}

/// What `from` gives, read at `rate` bytes a second at the most.
pub(crate) struct Paced<R> {
    from: R,
    rate: Option<u64>,
    began: Instant,
    read: u64,
}

impl<R: Read> Paced<R> {
    pub(crate) fn new(from: R, rate: Option<u64>) -> Paced<R> {
        Paced { from, rate, began: Instant::now(), read: 0 }
    }
}

impl<R: Read> Read for Paced<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Some(rate) = self.rate else { return self.from.read(buf) };
        // An eighth of a second's worth at a time, so no wait is long.
        let most = usize::try_from(rate / 8).unwrap_or(usize::MAX).max(1).min(buf.len());
        let n = self.from.read(&mut buf[..most])?;
        self.read += n as u64;
        let due = Duration::from_secs_f64(self.read as f64 / rate as f64);
        std::thread::sleep(due.saturating_sub(self.began.elapsed()));
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fetch is tried as often as its recipe says, waits as long as it says ahead of each
    /// further try, and goes on without end only where the server is there.
    #[test]
    fn a_fetch_is_tried_again_as_its_limits_say() {
        let waits = |limits: Limits, failed: Failed| -> Vec<u64> {
            let (mut gone, mut waits) = (Duration::ZERO, Vec::new());
            while let Some(wait) = limits.wait_after(waits.len() as u32 + 1, gone, failed) {
                gone += wait;
                waits.push(wait.as_secs());
                if waits.len() == 12 {
                    break;
                }
            }
            waits
        };
        let secs = |n| Some(Duration::from_secs(n));
        let tries = |n| Limits { tries: Some(n), ..Limits::default() };
        for failed in [Failed::Lost, Failed::Busy, Failed::Unreached] {
            assert_eq!(waits(Limits::default(), failed), [1, 2, 4, 8], "{failed:?}");
            assert_eq!(waits(tries(1), failed), [0u64; 0], "{failed:?}");
            assert_eq!(waits(tries(3), failed), [1, 2], "{failed:?}");
            assert_eq!(waits(Limits { delay: secs(3), ..tries(3) }, failed), [3, 3], "{failed:?}");
            assert_eq!(waits(Limits { longest_delay: secs(2), ..tries(5) }, failed), [1, 2, 2, 2], "{failed:?}");
            assert_eq!(waits(Limits { retry_time: secs(3), ..Limits::default() }, failed), [1, 2], "{failed:?}");
            // With no number of tries the time is that of all of them.
            assert_eq!(waits(Limits { time: secs(5), ..Limits::default() }, failed), [1, 2], "{failed:?}");
            assert_eq!(waits(Limits { time: secs(1), ..tries(3) }, failed), [1, 2], "{failed:?}");
        }
        let ten = Limits { longest_delay: secs(1), ..tries(10) };
        for (limits, failed, more) in [
            (ten, Failed::Lost, 9),
            (ten, Failed::Busy, 9),
            (ten, Failed::Unreached, 4),
            (Limits { refused: true, ..ten }, Failed::Unreached, 9),
            (Limits { tries: Some(0), ..ten }, Failed::Lost, 12),
            (Limits { tries: Some(0), ..ten }, Failed::Busy, 4),
            (Limits { tries: Some(0), ..ten }, Failed::Unreached, 4),
            (Limits { tries: Some(0), refused: true, ..ten }, Failed::Unreached, 12),
        ] {
            assert_eq!(waits(limits, failed).len(), more, "{limits:?} {failed:?}");
        }
    }

    /// The limits a file states are read, and refused where nothing would keep to one of them.
    #[test]
    fn a_file_states_limits_that_are_kept() {
        let read = |text: &str| Limits::stated(serde_yaml::Deserializer::from_str(text)).map_err(|e| e.to_string());
        let limits = Limits { tries: Some(0), silence: Some(Duration::from_millis(500)), ..Limits::default() };
        assert_eq!(read("{tries: 0, silence: 0.5}"), Ok(limits));
        for (refused, says) in [
            ("{time: 9, silence: 1}", "state one of them"),
            ("{time: -1}", "-1 is no number of seconds"),
            ("{time: soon}", "expected f64"),
            ("{retries: 3}", "unknown field `retries`"),
        ] {
            let said = read(refused).expect_err(refused);
            assert!(said.contains(says), "{refused}: {said}");
        }
    }

    /// What is read at a rate takes as long as the rate says, and holds the same bytes.
    #[test]
    fn a_rate_is_kept() {
        let bytes: Vec<u8> = (0..=255).cycle().take(1000).collect();
        let (began, mut read) = (Instant::now(), Vec::new());
        Paced::new(bytes.as_slice(), Some(5000)).read_to_end(&mut read).unwrap();
        assert!(read == bytes && began.elapsed() >= Duration::from_millis(190), "{:?}", began.elapsed());
    }
}
