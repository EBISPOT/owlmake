//! The route a download takes out of this machine: straight to the server, or
//! through a proxy.
//!
//! The environment names the proxies: `http_proxy`, `https_proxy` and
//! `ftp_proxy` for the addresses of each scheme, `all_proxy` for a scheme with
//! none of its own, and `no_proxy` for the hosts reached without one. Every HTTP
//! request owlmake makes is sent by [`send`], so a `curl` line, a `wget` line, an
//! ontology read from its IRI and a release upload all leave by the same route;
//! a file on an FTP server is retrieved by [`super::ftp`], which looks its proxy
//! up here.
//!
//! Whoever runs a build keeps the logins of servers in `~/.netrc`. A step that
//! logs in with them says so, and never with what: the file is read when the
//! step fetches ([`netrc_login`]).
//!
//! A route is an input of the run. It decides how a server is reached and never
//! what the server is asked for, so no plan holds one and writing a plan reads
//! none: the variables are read when a request is made. A process a step starts
//! would find the run's `NAME=value` assignments in its environment, ahead of
//! what owlmake's own holds, and a download made in this process finds them the
//! same way ([`set_run_assignments`]).

// wasm has no network, and sends nothing.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

#[cfg(not(target_arch = "wasm32"))]
use super::limits::Waits;
use super::Netrc;
use anyhow::{bail, Context, Result};
use std::env::VarError;
use std::net::IpAddr;

/// What this run gives the variables of a step's environment, `None` for one no
/// step has ([`crate::plan::Exported::Withheld`]). Held for the run and not passed to
/// each of the loaders that may fetch, as [`super::RunOptions`] is: a loader
/// that was not handed them would take another route and not say so.
static ASSIGNED: std::sync::Mutex<Vec<(String, Option<String>)>> = std::sync::Mutex::new(Vec::new());

/// Take the assignments of the run that starts, in place of the last one's.
pub(crate) fn set_run_assignments(given: &[(String, Option<String>)]) {
    *ASSIGNED.lock().unwrap_or_else(|e| e.into_inner()) = given.to_vec();
}

/// The variable `name` and its value in this run: the one the run assigns it,
/// else the one `inherited` from the environment. An empty value is none.
fn variable(name: &'static str, inherited: Result<String, VarError>) -> Option<(&'static str, String)> {
    let assigned = ASSIGNED.lock().unwrap_or_else(|e| e.into_inner());
    let given = assigned.iter().rev().find(|(n, _)| n == name).map(|(_, value)| value.clone());
    given.unwrap_or_else(|| inherited.ok()).filter(|value| !value.is_empty()).map(|value| (name, value))
}

/// The proxy the address of `host` under `scheme` is reached through; `None`
/// where it is reached directly.
///
/// A name is read in lower case first. `HTTP_PROXY` is not read at all: a web
/// server that runs a program for a request sets it from the request's own
/// `Proxy` header.
pub(crate) fn proxy_for(scheme: &str, host: &str) -> Result<Option<Proxy>> {
    let own = match scheme {
        "http" => variable("http_proxy", std::env::var("http_proxy")),
        "https" => variable("https_proxy", std::env::var("https_proxy"))
            .or_else(|| variable("HTTPS_PROXY", std::env::var("HTTPS_PROXY"))),
        "ftp" => variable("ftp_proxy", std::env::var("ftp_proxy"))
            .or_else(|| variable("FTP_PROXY", std::env::var("FTP_PROXY"))),
        _ => None,
    };
    let named = own
        .or_else(|| variable("all_proxy", std::env::var("all_proxy")))
        .or_else(|| variable("ALL_PROXY", std::env::var("ALL_PROXY")));
    let Some((name, value)) = named else { return Ok(None) };
    let direct = variable("no_proxy", std::env::var("no_proxy"))
        .or_else(|| variable("NO_PROXY", std::env::var("NO_PROXY")));
    if direct.is_some_and(|(_, hosts)| is_listed(host, &hosts)) {
        return Ok(None);
    }
    Proxy::read(&value).with_context(|| format!("reaching {host} through the proxy `{name}` names")).map(Some)
}

/// Whether `no_proxy`'s value `hosts` — names and addresses separated by commas
/// or blanks, or `*` for every host — lists `host`. A name lists itself and
/// every host under it, with or without a leading dot; an address lists itself,
/// and with a number of bits (`10.0.0.0/8`) its network.
fn is_listed(host: &str, hosts: &str) -> bool {
    if hosts == "*" {
        return true;
    }
    let host = host.trim_start_matches('[').trim_end_matches([']', '.']);
    let address: Option<IpAddr> = host.parse().ok();
    hosts.split([',', ' ', '\t']).filter(|entry| !entry.is_empty()).any(|entry| match address {
        Some(address) => is_in_network(address, entry),
        None => {
            let entry = entry.strip_suffix('.').unwrap_or(entry);
            let entry = entry.strip_prefix('.').unwrap_or(entry);
            let Some(at) = host.len().checked_sub(entry.len()).filter(|_| !entry.is_empty()) else { return false };
            host.is_char_boundary(at)
                && host[at..].eq_ignore_ascii_case(entry)
                && (at == 0 || host[..at].ends_with('.'))
        }
    })
}

/// Whether `network`, an address with or without a number of bits, holds
/// `address`.
fn is_in_network(address: IpAddr, network: &str) -> bool {
    let (network, bits) = match network.split_once('/') {
        Some((network, bits)) => match bits.parse::<u32>() {
            Ok(bits) => (network, bits),
            Err(_) => return false,
        },
        None => (network, 0),
    };
    let (differs, width) = match (address, network.parse()) {
        (IpAddr::V4(a), Ok(IpAddr::V4(n))) => (u128::from(u32::from(a) ^ u32::from(n)), 32),
        (IpAddr::V6(a), Ok(IpAddr::V6(n))) => (u128::from(a) ^ u128::from(n), 128),
        _ => return false,
    };
    // No bits, or none given, compares the whole address.
    match bits {
        0 => differs == 0,
        bits => bits <= width && differs >> (width - bits) == 0,
    }
}

/// An HTTP proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proxy {
    pub(crate) host: String,
    pub(crate) port: u16,
    /// The `USER:PASSWORD` it is given.
    login: Option<String>,
}

impl Proxy {
    /// Read a proxy's address, `[http://][USER[:PASSWORD]@]HOST[:PORT][/]`. A
    /// proxy of any other kind is refused: the servers behind it may be
    /// reachable no other way, and a request sent straight to them is not what
    /// was asked for.
    fn read(address: &str) -> Result<Proxy> {
        let (scheme, rest) = address.split_once("://").unwrap_or(("http", address));
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let (login, server) = match authority.rsplit_once('@') {
            Some((login, server)) => (Some(login), server),
            None => (None, authority),
        };
        // A login is not shown.
        if !scheme.eq_ignore_ascii_case("http") {
            bail!(
                "`{scheme}://{server}` is not an HTTP proxy, which is the kind owlmake goes through; \
                 name an HTTP proxy, or list the host in `no_proxy` to reach it directly"
            );
        }
        let malformed = || format!("`{scheme}://{server}` is not the address of a proxy");
        let (host, port) = match server.strip_prefix('[') {
            Some(v6) => v6.split_once(']').with_context(malformed)?,
            None => server.split_at(server.find(':').unwrap_or(server.len())),
        };
        let port = match port.strip_prefix(':').unwrap_or(port) {
            "" => 1080,
            port => port.parse().with_context(malformed)?,
        };
        if host.is_empty() {
            bail!(malformed());
        }
        let login = login.map(|login| {
            let (user, password) = login.split_once(':').unwrap_or((login, ""));
            format!("{}:{}", crate::build::percent_decode(user), crate::build::percent_decode(password))
        });
        Ok(Proxy { host: host.to_string(), port, login })
    }

    /// The value of the `Proxy-Authorization` header a request to it carries.
    pub(crate) fn authorization(&self) -> Option<String> {
        self.login.as_ref().map(|login| basic_authorization(login.as_bytes()))
    }
}

/// The login `~/.netrc` gives `host`, as `USER:PASSWORD`; `None` where it gives
/// none, or where there is no such file.
pub(crate) fn netrc_login(host: &str) -> Result<Option<String>> {
    Ok(netrc_text(host)?.and_then(|text| login_in(&text, host)))
}

/// What `~/.netrc` holds, to read the login of `host` in it; `None` where there is no
/// such file.
fn netrc_text(host: &str) -> Result<Option<String>> {
    let Some((_, home)) = variable("HOME", std::env::var("HOME")) else { return Ok(None) };
    let path = std::path::Path::new(&home).join(".netrc");
    match std::fs::read(&path) {
        Ok(text) => Ok(Some(String::from_utf8_lossy(&text).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading the login of {host} from {}", path.display())),
    }
}

/// The login the first entry of `netrc` for `host` gives: one that names it
/// (`machine HOST`), or one for any host (`default`). An entry that names no
/// user gives none, and one that names a user alone gives an empty password.
fn login_in(netrc: &str, host: &str) -> Option<String> {
    let (user, password) = entry_in(netrc, host, true);
    user.map(|user| format!("{user}:{}", password.unwrap_or_default()))
}

/// The login `netrc` has for an HTTP server that asks for one ([`Netrc::WhenAsked`]):
/// that of the first entry that names `host`, where it gives a user and a password, and
/// where the user is `user`, if the URL names one.
fn login_asked_for(netrc: &str, host: &str, user: &str) -> Option<String> {
    let (login, password) = entry_in(netrc, host, false);
    let login = login.filter(|login| user.is_empty() || login == user)?;
    Some(format!("{login}:{}", password?))
}

/// The user and the password of the first entry of `netrc` for `host`, `default` ones
/// among them where `any` says so.
fn entry_in(netrc: &str, host: &str, any: bool) -> (Option<String>, Option<String>) {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let mut words = Vec::new();
    let mut lines = netrc.lines();
    while let Some(line) = lines.next() {
        let from = words.len();
        read_words(line, &mut words);
        // The body of a macro is every line to a blank one.
        if let Some(at) = words[from..].iter().position(|word| word == "macdef") {
            words.truncate(from + at);
            lines.by_ref().find(|line| line.trim().is_empty());
        }
    }
    let mut words = words.into_iter();
    let (mut its_own, mut user, mut password) = (false, None, None);
    while let Some(word) = words.next() {
        match word.as_str() {
            "machine" | "default" if its_own => break,
            "machine" => its_own = words.next().is_some_and(|name| name.eq_ignore_ascii_case(host)),
            "default" => its_own = any,
            "login" => user = words.next().filter(|_| its_own),
            "password" => password = words.next().filter(|_| its_own),
            "account" => drop(words.next()),
            _ => {}
        }
    }
    (user, password)
}

/// One way a server that answers 401 offers to be given a login: its scheme, in lower case, and
/// its parameters.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, PartialEq)]
struct Challenge {
    scheme: String,
    parameters: Vec<(String, String)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Challenge {
    /// The ones a `WWW-Authenticate` header states, with commas between them as between the
    /// parameters of each.
    fn all(header: &str) -> Vec<Challenge> {
        let mut all: Vec<Challenge> = Vec::new();
        let mut rest = header;
        loop {
            rest = rest.trim_start_matches(|c: char| c == ',' || c.is_whitespace());
            if rest.is_empty() {
                return all;
            }
            let word = rest.find(|c: char| matches!(c, '=' | ',') || c.is_whitespace()).unwrap_or(rest.len());
            let (name, after) = rest.split_at(word);
            let Some(value) = after.trim_start().strip_prefix('=') else {
                // A word with no value of its own begins the next one.
                all.push(Challenge { scheme: name.to_ascii_lowercase(), parameters: Vec::new() });
                rest = after;
                continue;
            };
            let value = value.trim_start();
            let mut text = String::new();
            if let Some(quoted) = value.strip_prefix('"') {
                let mut chars = quoted.chars();
                while let Some(c) = chars.next().filter(|c| *c != '"') {
                    text.extend(if c == '\\' { chars.next() } else { Some(c) });
                }
                rest = chars.as_str();
            } else {
                let end = value.find(|c: char| c == ',' || c.is_whitespace()).unwrap_or(value.len());
                text.push_str(&value[..end]);
                rest = &value[end..];
            }
            if let Some(last) = all.last_mut() {
                last.parameters.push((name.to_ascii_lowercase(), text));
            }
        }
    }

    fn parameter(&self, name: &str) -> Option<&str> {
        self.parameters.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
    }
}

/// The value of the header that gives the login `USER:PASSWORD` to a server that answered a
/// `method` request of `path` with `asks`: by the digest of it where the server takes one, and
/// as basic authorization where it takes that alone.
#[cfg(not(target_arch = "wasm32"))]
fn login_as_asked(asks: &[Challenge], login: &str, method: &str, path: &str) -> Option<String> {
    let of = |scheme: &str| asks.iter().find(|ask| ask.scheme == scheme);
    match of("digest") {
        Some(ask) => digest_authorization(ask, login, method, path, &random_word()),
        None => of("basic").map(|_| basic_authorization(login.as_bytes())),
    }
}

/// Eight hexadecimal digits nobody else knows.
#[cfg(not(target_arch = "wasm32"))]
fn random_word() -> String {
    use std::hash::{BuildHasher, RandomState};
    format!("{:08x}", RandomState::new().hash_one(0u8) as u32)
}

/// The value of the header that gives a server the digest of a login, made with MD5 of what the
/// server states and `word`; `None` where it states no realm or no nonce.
#[cfg(not(target_arch = "wasm32"))]
fn digest_authorization(ask: &Challenge, login: &str, method: &str, path: &str, word: &str) -> Option<String> {
    let digest = |text: String| format!("{:x}", <md5::Md5 as md5::Digest>::digest(text.as_bytes()));
    let quoted = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
    let (user, password) = login.split_once(':')?;
    let (realm, nonce) = (ask.parameter("realm")?, ask.parameter("nonce")?);
    let algorithm = ask.parameter("algorithm").filter(|a| ["md5", "md5-sess"].contains(&a.to_ascii_lowercase().as_str()));
    let mut who = digest(format!("{user}:{realm}:{password}"));
    if algorithm.is_some_and(|a| a.eq_ignore_ascii_case("md5-sess")) {
        who = digest(format!("{who}:{nonce}:{word}"));
    }
    let what = digest(format!("{method}:{path}"));
    // A server that takes no digest of the request alone is given the older form.
    let of_request = ask.parameter("qop").is_some_and(|qop| qop.split(',').any(|q| q.trim() == "auth"));
    let response = match of_request {
        true => digest(format!("{who}:{nonce}:00000001:{word}:auth:{what}")),
        false => digest(format!("{who}:{nonce}:{what}")),
    };
    let mut out = format!(
        "Digest username=\"{}\", realm=\"{}\", nonce=\"{}\", uri=\"{path}\", response=\"{response}\"",
        quoted(user),
        quoted(realm),
        quoted(nonce)
    );
    if of_request {
        out.push_str(&format!(", qop=auth, nc=00000001, cnonce=\"{word}\""));
    }
    if let Some(opaque) = ask.parameter("opaque") {
        out.push_str(&format!(", opaque=\"{}\"", quoted(opaque)));
    }
    if let Some(algorithm) = algorithm {
        out.push_str(&format!(", algorithm=\"{algorithm}\""));
    }
    Some(out)
}

/// Add the words of one line of a `.netrc` to `words`: separated by blanks, or
/// in double quotes, where `\\` takes the next character as it is. A `#` that
/// opens a word opens a comment.
fn read_words(line: &str, words: &mut Vec<String>) {
    let mut rest = line.trim_start();
    while !rest.is_empty() && !rest.starts_with('#') {
        let mut word = String::new();
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut chars = quoted.chars();
            while let Some(c) = chars.next().filter(|c| *c != '"') {
                word.extend(if c == '\\' { chars.next() } else { Some(c) });
            }
            rest = chars.as_str();
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            word.push_str(&rest[..end]);
            rest = &rest[end..];
        }
        words.push(word);
        rest = rest.trim_start();
    }
}

/// The value of the header that gives a server the login `USER:PASSWORD`.
pub(crate) fn basic_authorization(login: &[u8]) -> String {
    format!("Basic {}", base64(login))
}

/// The bytes a part of a URL stands for: `%XX` is one of them.
fn percent_decoded(text: &str) -> Vec<u8> {
    let (bytes, mut out, mut i) = (text.as_bytes(), Vec::with_capacity(text.len()), 0);
    while let Some(&byte) = bytes.get(i) {
        let digits = text.get(i + 1..i + 3).filter(|_| byte == b'%');
        let coded = digits.and_then(|digits| u8::from_str_radix(digits, 16).ok());
        out.push(coded.unwrap_or(byte));
        i += if coded.is_some() { 3 } else { 1 };
    }
    out
}

/// `bytes` as one part of a URL: ASCII letters and digits and `-._~` as they are,
/// every other byte as `%XX`.
pub(crate) fn percent_encoded(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            byte => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// How many addresses one request goes to, the first and those its redirects
/// lead to, unless its caller says otherwise ([`send_through`]).
#[cfg(not(target_arch = "wasm32"))]
const MOST_ADDRESSES: usize = 5;

/// Send a `method` request of `url` and follow its redirects, each address by
/// its own route: an `http` address that redirects to an `https` one is reached
/// directly where only `https_proxy` is set, and the second through that proxy.
/// `wait` bounds how long the answer may send nothing.
///
/// A request that is no GET or HEAD goes on from a 301, 302 or 303 as a GET
/// without its body, and not at all from a 307 or 308, which is then the
/// answer. Credentials the headers give go to the server of the first address alone.
/// `netrc` says when an address that is given none is sent the login `~/.netrc` gives
/// its host: with its request, or in a second one where the first is answered 401. A
/// login the address itself gives waits for that answer as well there.
///
/// The outer error is a request that could not be sent: a proxy that cannot be
/// used, or a redirect that leads nowhere.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::result_large_err)]
pub(crate) fn send(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    waits: Waits,
    netrc: Netrc,
) -> Result<std::result::Result<ureq::Response, ureq::Error>> {
    send_through(MOST_ADDRESSES, method, url, headers, body, waits, netrc)
}

/// [`send`], to `most` addresses at the most.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::result_large_err)]
pub(crate) fn send_through(
    most: usize,
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    waits: Waits,
    netrc: Netrc,
) -> Result<std::result::Result<ureq::Response, ureq::Error>> {
    let (mut method, mut body, mut headers) = (method, body, headers.to_vec());
    let mut address = url.to_string();
    for _ in 0..most {
        let asked = match ureq::request(method, &address).request_url() {
            Ok(asked) => asked,
            Err(e) => return Ok(Err(e)),
        };
        let given = asked.as_url();
        let mut target = given.clone();
        if netrc == Netrc::WhenAsked {
            // Neither is refused for an address that has a host.
            let _ = (target.set_username(""), target.set_password(None));
        }
        let target = &target;
        let proxy = proxy_for(target.scheme(), target.host_str().unwrap_or_default())?;
        // The client has a limit of its own for a connection where it is given none.
        const NO_LIMIT: std::time::Duration = std::time::Duration::from_secs(365 * 24 * 3600);
        let mut agent = ureq::builder().timeout_connect(waits.within(waits.connect).unwrap_or(NO_LIMIT)).redirects(0);
        if let Some(silence) = waits.silence {
            agent = agent.timeout_read(silence);
        }
        if let Some(left) = waits.left() {
            agent = agent.timeout(left);
        }
        if let Some(Proxy { host, port, login }) = &proxy {
            let login = login.as_ref().map(|login| format!("{login}@")).unwrap_or_default();
            // The client reads no IPv6 address in a proxy's: it is given a name
            // in place of one, and its resolver the address.
            let name = if host.contains(':') { "proxy" } else { host };
            let through = ureq::Proxy::new(format!("http://{login}{name}:{port}"))
                .with_context(|| format!("going through the proxy {host}:{port}"))?;
            let at = (host.clone(), *port);
            agent = agent.proxy(through).resolver(move |_: &str| {
                std::net::ToSocketAddrs::to_socket_addrs(&(at.0.as_str(), at.1)).map(|found| found.collect())
            });
        }
        let agent = agent.build();
        let ask = |authorization: Option<String>| {
            let mut request = agent.request_url(method, target);
            for (name, value) in &headers {
                request = request.set(name, value);
            }
            if let Some(authorization) = authorization {
                request = request.set("Authorization", &authorization);
            }
            // Over https it goes with the request for a tunnel, which the client
            // makes itself.
            if let Some(given) = proxy.as_ref().filter(|_| target.scheme() == "http").and_then(Proxy::authorization) {
                request = request.set("Proxy-Authorization", &given);
            }
            match body {
                Some(body) => request.send_bytes(body),
                None => request.call(),
            }
        };
        let host = target.host_str().unwrap_or_default();
        let login_in_headers = headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("Authorization"));
        let sent = match netrc {
            Netrc::Sent if target.username().is_empty() && !login_in_headers => netrc_login(host)?,
            _ => None,
        };
        let mut answer = ask(sent.map(|login| basic_authorization(login.as_bytes())));
        if let (Netrc::WhenAsked, false, Err(ureq::Error::Status(401, asks))) = (netrc, login_in_headers, &answer) {
            let asks: Vec<Challenge> = asks.all("WWW-Authenticate").into_iter().flat_map(Challenge::all).collect();
            let decoded = |text: &str| String::from_utf8_lossy(&percent_decoded(text)).into_owned();
            let user = decoded(given.username());
            let login = match given.password() {
                Some(password) => Some(format!("{user}:{}", decoded(password))),
                None => netrc_text(host)?.and_then(|text| login_asked_for(&text, host, &user)),
            };
            let query = target.query().map(|query| format!("?{query}")).unwrap_or_default();
            let path = target.path().to_string() + &query;
            let authorization = login.and_then(|login| login_as_asked(&asks, &login, method, &path));
            if authorization.is_some() {
                answer = ask(authorization);
            }
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => return Ok(Err(e)),
        };
        let reads = matches!(method, "GET" | "HEAD");
        let next = match (answer.status(), answer.header("Location")) {
            (301..=303, Some(next)) => next,
            (307 | 308, Some(next)) if reads => next,
            _ => return Ok(Ok(answer)),
        };
        let next = target.join(next).with_context(|| format!("{address} redirects to `{next}`"))?;
        let elsewhere = next.origin() != target.origin();
        address = next.to_string();
        method = if reads { method } else { "GET" };
        body = None;
        let is = |name: &str, one: &str| name.eq_ignore_ascii_case(one);
        headers.retain(|(name, _)| {
            !is(name, "Content-Length") && !(elsewhere && (is(name, "Authorization") || is(name, "Cookie")))
        });
    }
    bail!("{url} was redirected more than {} times", most - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `no_proxy` is read as curl 8.5.0 reads it: a name with its subdomains
    /// and nothing that only ends in the same letters, an address or a network
    /// by its bits, and no ports.
    #[test]
    fn no_proxy_lists_hosts_their_subdomains_and_networks() {
        for (host, hosts, listed) in [
            ("example.org", "example.org", true),
            ("www.example.org", "example.org", true),
            ("www.EXAMPLE.org", "x, .example.ORG", true),
            ("example.org.", "a b example.org.", true),
            ("notexample.org", "example.org", false),
            ("org", "example.org", false),
            ("example.org", "*", true),
            ("www.example.org", "*.example.org", false),
            ("example.org", "example.org:80", false),
            ("example.org", ", ,.", false),
            ("127.0.0.1", "localhost,127.0.0.1", true),
            ("127.0.0.1", "127.0.0.0/8", true),
            ("128.0.0.1", "127.0.0.0/8", false),
            ("10.1.2.3", "10.1.2.3/32", true),
            ("10.1.2.3", "10.1.2.4/33", false),
            ("10.1.2.3", "2.3", false),
            ("[::1]", "::1", true),
            ("[fe80::1]", "fe80::/10", true),
            ("[::1]", "127.0.0.1", false),
        ] {
            assert_eq!(is_listed(host, hosts), listed, "{host} in `{hosts}`");
        }
    }

    #[test]
    fn a_proxys_address_is_read() {
        let proxy = |host: &str, port, login: Option<&str>| Proxy { host: host.into(), port, login: login.map(str::to_string) };
        for (address, read) in [
            ("http://proxy.example.org:3128", proxy("proxy.example.org", 3128, None)),
            ("HTTP://127.0.0.1:3128/", proxy("127.0.0.1", 3128, None)),
            ("127.0.0.1:3128", proxy("127.0.0.1", 3128, None)),
            ("proxy", proxy("proxy", 1080, None)),
            ("http://[::1]:3128", proxy("::1", 3128, None)),
            ("http://us%40er:p%3Aw@proxy:80", proxy("proxy", 80, Some("us@er:p:w"))),
            ("http://user@proxy:80", proxy("proxy", 80, Some("user:"))),
        ] {
            assert_eq!(Proxy::read(address).unwrap(), read, "{address}");
        }
        for (address, why) in [
            ("socks5h://me:secret@127.0.0.1:1080", "`socks5h://127.0.0.1:1080` is not an HTTP proxy"),
            ("https://proxy:443", "`https://proxy:443` is not an HTTP proxy"),
            ("http://proxy:port", "is not the address of a proxy"),
            ("http://", "is not the address of a proxy"),
        ] {
            let e = format!("{:#}", Proxy::read(address).unwrap_err());
            assert!(e.contains(why) && !e.contains("secret"), "{address}: {e}");
        }
    }

    /// A `.netrc` is read as curl 8.5.0 reads it: the first entry for the host,
    /// over as many lines as it takes, past comments and macros.
    #[test]
    fn a_netrc_gives_a_host_its_login() {
        let one = "machine other login no password no\nmachine ftp.example.org login someone password s3cret\n";
        let spread = "# machine ftp.example.org login no password no\n\
                      macdef init\nmachine ftp.example.org login no password no\n\n\
                      machine ftp.example.org\n\tlogin someone # who\n\taccount login\n\tpassword \"s3 \\\"c\\\\ret\"\n\
                      machine ftp.example.org login second password second\n";
        for (netrc, login) in [
            (one, Some("someone:s3cret")),
            (spread, Some("someone:s3 \"c\\ret")),
            ("machine FTP.Example.ORG login a password b", Some("a:b")),
            ("machine other login no password no default login anyone password p", Some("anyone:p")),
            ("machine ftp.example.org password p login a", Some("a:p")),
            ("machine ftp.example.org login a", Some("a:")),
            ("machine ftp.example.org password p", None),
            ("machine example.org login a password b", None),
            ("", None),
        ] {
            assert_eq!(login_in(netrc, "ftp.example.org").as_deref(), login, "{netrc}");
        }
    }

    /// An HTTP server that asks for a login is given what wget 1.21.4 gives it: the
    /// login of the first entry that names the host, with a password, and for the user
    /// the URL names if it names one. A `default` entry is for FTP alone.
    #[test]
    fn a_server_that_asks_is_given_a_login_of_its_own() {
        for (netrc, user, login) in [
            ("machine example.org login a password b", "", Some("a:b")),
            ("machine example.org login a password b", "a", Some("a:b")),
            ("machine example.org login a password b", "c", None),
            ("machine example.org login a password b machine example.org login c password d", "c", None),
            ("machine example.org login a", "", None),
            ("default login a password b", "", None),
            ("default login a password b machine example.org login c password d", "", Some("c:d")),
            ("machine other login a password b", "", None),
        ] {
            assert_eq!(login_asked_for(netrc, "example.org", user).as_deref(), login, "{netrc}, as `{user}`");
        }
    }

    /// The digest of a login is the one of RFC 2617's example, and in the older form that of
    /// what curl and wget 1.21.4 send where the server states no `qop` they know.
    #[test]
    fn a_login_is_sent_as_the_digest_a_server_asks_for() {
        let of = |header: &str, login: &str, path: &str, word: &str| {
            let asks = Challenge::all(header);
            digest_authorization(asks.iter().find(|ask| ask.scheme == "digest").unwrap(), login, "GET", path, word)
        };
        let example = "Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", \
                       nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"";
        assert_eq!(
            of(example, "Mufasa:Circle Of Life", "/dir/index.html", "0a4f113b").as_deref(),
            Some(
                "Digest username=\"Mufasa\", realm=\"testrealm@host.com\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", \
                 uri=\"/dir/index.html\", response=\"6629fae49393a05397450978507c4ef1\", qop=auth, nc=00000001, \
                 cnonce=\"0a4f113b\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""
            )
        );
        let older = of("Basic realm=x, digest realm=\"a \\\"r\\\"\", nonce=n, algorithm=MD5", "me:p:w", "/", "0").unwrap();
        assert!(older.contains("realm=\"a \\\"r\\\"\", nonce=\"n\"") && older.ends_with("algorithm=\"MD5\""), "{older}");
        assert!(!older.contains("cnonce"), "{older}");
        assert_eq!(of("Digest realm=\"r\"", "me:pw", "/", "0"), None);
    }

    /// A server that offers both is given the digest, whichever it states first, and one that
    /// takes neither is given nothing.
    #[test]
    fn a_digest_is_given_ahead_of_basic_authorization() {
        for (header, scheme) in [
            ("Basic realm=\"a, Digest b\"", Some("Basic")),
            ("Basic realm=\"r\", Digest realm=\"r\", nonce=\"n\"", Some("Digest")),
            ("Digest realm=\"r\", nonce=\"n\", Basic realm=\"r\"", Some("Digest")),
            ("Negotiate, BASIC realm=r", Some("Basic")),
            ("Bearer", None),
        ] {
            let given = login_as_asked(&Challenge::all(header), "me:pw", "GET", "/");
            assert_eq!(given.as_deref().and_then(|given| given.split(' ').next()), scheme, "{header}");
        }
    }

    #[test]
    fn a_login_is_sent_as_basic_authorization() {
        assert_eq!(basic_authorization(b"someone:pw"), "Basic c29tZW9uZTpwdw==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
    }
}
