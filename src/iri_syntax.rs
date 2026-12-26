//! The IRIs an OWL/XML document may hold: those of RFC 3987, and what
//! `java.net.URI` reads beside them (a `[` in a query, a registry's name with a
//! `:` in it).
//!
//! A text neither reads, as one with a space or a `{` in it, makes the document
//! no OWL/XML.

use std::fmt;

/// Why a text is no IRI, and the index, in UTF-16 units, of the character at
/// fault.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    reason: String,
    index: usize,
    text: String,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} at index {}: {}", self.reason, self.index, self.text)
    }
}

impl std::error::Error for Refused {}

/// The characters that stand for themselves in each part, letters and digits
/// aside. `%` and two hexadecimal digits may stand in every part but a scheme.
const URIC: &str = "-_.!~*'();/?:@&=+$,[]";
const PATH: &str = "-_.!~*'():@&=+$,;/";
const REGISTRY: &str = "-_.!~*'()$,;:@&=+";
const USER: &str = "-_.!~*'();:&=+$,";
/// What a server's name and an IPv6 address in brackets hold.
const SERVER: &str = "-_.!~*'();:&=+$,.:@[]";

struct Parser<'a> {
    text: &'a str,
    chars: Vec<char>,
}

type Part = Result<(), Refused>;

/// Check that `text` is an IRI, absolute or relative.
pub(crate) fn check(text: &str) -> Part {
    let p = Parser { text, chars: text.chars().collect() };
    let end = p.chars.len();
    let colon = p.first_of(0, end, ":/?#");
    let mut at = 0;
    if p.is(colon, end, ':') {
        if colon == 0 {
            return Err(p.refuse("Expected scheme name", 0));
        }
        for (i, c) in p.chars[..colon].iter().enumerate() {
            let first = c.is_ascii_alphabetic();
            if !(first || i > 0 && (c.is_ascii_digit() || "+-.".contains(*c))) {
                return Err(p.refuse("Illegal character in scheme name", i));
            }
        }
        at = colon + 1;
        if !p.is(at, end, '/') {
            let fragment = p.first_of(at, end, "#");
            p.all_of(at, fragment, URIC, "opaque part")?;
            return p.fragment(fragment);
        }
    }
    if p.is(at, end, '/') && p.is(at + 1, end, '/') {
        at += 2;
        let path = p.first_of(at, end, "/?#");
        if path > at {
            p.authority(at, path)?;
        }
        at = path;
    }
    let mut next = p.first_of(at, end, "?#");
    p.all_of(at, next, PATH, "path")?;
    if p.is(next, end, '?') {
        let fragment = p.first_of(next + 1, end, "#");
        p.all_of(next + 1, fragment, URIC, "query")?;
        next = fragment;
    }
    p.fragment(next)
}

impl Parser<'_> {
    fn refuse(&self, reason: &str, at: usize) -> Refused {
        let index = self.chars[..at].iter().map(|c| c.len_utf16()).sum();
        Refused { reason: reason.to_string(), index, text: self.text.to_string() }
    }

    fn is(&self, at: usize, end: usize, c: char) -> bool {
        at < end && self.chars[at] == c
    }

    /// Where the first character of `any` stands from `from`, or `end`.
    fn first_of(&self, from: usize, end: usize, any: &str) -> usize {
        (from..end).find(|&i| any.contains(self.chars[i])).unwrap_or(end)
    }

    /// Where the characters of a part end: at the first that is no letter, digit,
    /// one of `own` or an escape.
    fn run(&self, from: usize, end: usize, own: &str) -> Result<usize, Refused> {
        let mut at = from;
        while at < end {
            let c = self.chars[at];
            if c.is_ascii_alphanumeric() || own.contains(c) {
                at += 1;
            } else if c == '%' {
                let hex = |i: usize| i < end && self.chars[i].is_ascii_hexdigit();
                if !hex(at + 1) || !hex(at + 2) {
                    return Err(self.refuse("Malformed escape pair", at));
                }
                at += 3;
            } else if !c.is_ascii() && !c.is_control() {
                at += 1;
            } else {
                break;
            }
        }
        Ok(at)
    }

    fn all_of(&self, from: usize, end: usize, own: &str, part: &str) -> Part {
        match self.run(from, end, own)? {
            at if at < end => Err(self.refuse(&format!("Illegal character in {part}"), at)),
            _ => Ok(()),
        }
    }

    /// The fragment, where the text goes on at `at`.
    fn fragment(&self, at: usize) -> Part {
        let end = self.chars.len();
        if at < end {
            self.all_of(at + 1, end, URIC, "fragment")?;
        }
        Ok(())
    }

    /// An authority: a registry's name, or a server, which alone may be an IPv6
    /// address in brackets.
    fn authority(&self, from: usize, end: usize) -> Part {
        let bracketed = self.first_of(from, end, "]") < end;
        if !bracketed || !self.chars[from..end].contains(&'%') {
            let registry = self.run(from, end, REGISTRY)?;
            if registry == end {
                return Ok(());
            }
            let server = self.run(from, end, SERVER)?;
            if server < end {
                return Err(self.refuse("Illegal character in authority", registry));
            }
        }
        if self.is_ipv6_server(from, end) {
            return Ok(());
        }
        Err(self.refuse("Illegal character in authority", from))
    }

    /// Whether an authority is a server whose host is an IPv6 address:
    /// `user@[address%scope]:port`.
    fn is_ipv6_server(&self, from: usize, end: usize) -> bool {
        let user = self.first_of(from, end, "@");
        let host = if user < end { user + 1 } else { from };
        if !self.is(host, end, '[') || user < end && !self.run(from, user, USER).is_ok_and(|at| at == user) {
            return false;
        }
        let close = self.first_of(host, end, "]");
        let scope = self.first_of(host, close, "%");
        let address: String = self.chars[host + 1..scope].iter().collect();
        let scoped = self.chars[scope..close].get(1..).is_none_or(|id| {
            !id.is_empty() && id.iter().all(|c| c.is_ascii_alphanumeric() || "_.".contains(*c))
        });
        let port = self.is(close + 1, end, ':') || close + 1 == end;
        close < end
            && address.parse::<std::net::Ipv6Addr>().is_ok()
            && scoped
            && port
            && self.chars[(close + 2).min(end)..end].iter().all(char::is_ascii_digit)
    }
}

#[cfg(test)]
mod tests {
    /// Each line of `uris.txt` is refused only where `java.net.URI` refuses it, for
    /// the same reason at the same character, but that every malformed address in
    /// brackets is refused for one reason here. What Java refuses and RFC 3987 has as
    /// an IRI is read: one with nothing after its scheme or its `//`, and one with a
    /// space character outside ASCII. `uris.java.txt` holds what Java 21 says of each,
    /// and a line spells some characters `\uXXXX`.
    #[test]
    fn a_text_is_refused_where_java_net_uri_and_rfc_3987_refuse_it() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/iri-syntax");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let (uris, java) = (read("uris.txt"), read("uris.java.txt"));
        assert_eq!(uris.lines().count(), java.lines().count());
        let wrong: Vec<String> = uris
            .lines()
            .zip(java.lines())
            .filter_map(|(uri, java)| {
                let mut units: Vec<u16> = Vec::new();
                let mut parts = uri.split("\\u");
                units.extend(parts.next().unwrap_or_default().encode_utf16());
                for part in parts {
                    units.push(u16::from_str_radix(&part[..4], 16).unwrap());
                    units.extend(part[4..].encode_utf16());
                }
                let ours = match super::check(&String::from_utf16(&units).unwrap()) {
                    Ok(()) => "ok".to_string(),
                    Err(e) => format!("{} at index {}", e.reason, e.index),
                };
                let of_java_alone = ["\\u00a0", "\\u2028", "\\u3000"].iter().any(|space| uri.contains(space))
                    || ["Expected scheme-specific part", "Expected authority"].iter().any(|r| java.starts_with(r));
                let differ = match (ours == "ok", java == "ok") {
                    (true, false) => !of_java_alone,
                    (false, false) => ours != java && !of_java_alone && !uri.contains(['[', ']']),
                    (ours, java) => ours != java,
                };
                differ.then(|| format!("{uri}: {ours}, not {java}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
    }
}
