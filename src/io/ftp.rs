//! Files retrieved over FTP, by owlmake's own client.
//!
//! A retrieval logs in, changes to the file's directory one level at a time
//! from the directory the login starts in, and retrieves the file in binary
//! mode over a passive data connection. Where the file is to be dated by the
//! server, it asks for the file's modification time (`MDTM`) as well.
//!
//! Where the environment names a proxy for FTP servers ([`super::net`]), the
//! proxy retrieves the file: it is asked for the URL over HTTP and answers with
//! the bytes.
//!
//! Only a URL that names one file is retrieved ([`FtpUrl::parse`]): one that
//! names a directory, or files by a pattern, is not read.

// wasm has no network: a retrieval there fails, and what it would use is
// unused.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use super::limits::Limits;
#[cfg(not(target_arch = "wasm32"))]
use super::limits::{Failed, Paced, Waits};
#[cfg(not(target_arch = "wasm32"))]
use super::net::{self, Proxy};
#[cfg(not(target_arch = "wasm32"))]
use super::spool::Stopped;
use super::spool::Store;
#[cfg(not(target_arch = "wasm32"))]
use anyhow::anyhow;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{BufRead as _, Read, Write as _};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

/// The password of an anonymous login.
#[cfg(not(target_arch = "wasm32"))]
const ANONYMOUS_PASSWORD: &[u8] = b"ftp@example.com";

/// An `ftp://` URL that names one file, with its escapes undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FtpUrl {
    /// The user and the password the URL logs in with.
    login: Option<(Vec<u8>, Vec<u8>)>,
    host: String,
    port: u16,
    /// The directories to change to, in order, from the one the login starts
    /// in: `/` first where the path is absolute (`ftp://host//pub/x`). An
    /// empty step between two others changes to nothing and is left out.
    dirs: Vec<Vec<u8>>,
    file: Vec<u8>,
    /// The path as the URL writes it, from its first `/`.
    path: String,
}

/// Whether `url` is an `ftp://` URL.
pub(crate) fn is_ftp(url: &str) -> bool {
    url.get(..6).is_some_and(|scheme| scheme.eq_ignore_ascii_case("ftp://"))
}

impl FtpUrl {
    /// Read an `ftp://` URL. `Err` says why it names no one file to retrieve,
    /// as a phrase that follows the URL.
    pub(crate) fn parse(url: &str) -> Result<FtpUrl, &'static str> {
        if !is_ftp(url) {
            return Err("is not an ftp URL");
        }
        // A fragment is no part of what is retrieved.
        let rest = url[6..].split('#').next().unwrap_or_default();
        let Some((authority, path)) = rest.split_once('/') else {
            return Err("names a directory, not a file");
        };
        // wget takes these characters for a pattern of file names, which it
        // lists the directory to expand.
        if path.contains(['*', '?', '[', ']', '{', '}']) {
            return Err("names files by a pattern");
        }
        let (login, host_port) = match authority.rsplit_once('@') {
            // wget and curl log in with different passwords for a user named
            // without one.
            Some((user_info, host_port)) => match user_info.split_once(':') {
                Some((user, password)) => (Some((unescaped(user)?, unescaped(password)?)), host_port),
                None => return Err("names a user with no password"),
            },
            None => (None, authority),
        };
        let (host, port) = match host_port.strip_prefix('[') {
            Some(v6) => match v6.split_once(']') {
                Some((host, "")) => (host, None),
                Some((host, port)) => (host, Some(port.strip_prefix(':').ok_or("has a malformed host")?)),
                None => return Err("has a malformed host"),
            },
            None => match host_port.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (host_port, None),
            },
        };
        if host.is_empty() {
            return Err("names no host");
        }
        let port = match port {
            None | Some("") => 21,
            Some(port) => port.parse().map_err(|_| "has a port that is not a number")?,
        };
        // `;type=a` asks for a conversion of the file's line ends, which wget
        // and curl make differently.
        if path.contains(';') {
            return Err("has a parameter (`;type=`)");
        }
        let mut steps: Vec<&str> = path.split('/').collect();
        let file = steps.pop().unwrap_or_default();
        if file.is_empty() {
            return Err("names a directory, not a file");
        }
        let mut dirs = Vec::new();
        for (i, step) in steps.iter().enumerate() {
            match *step {
                "" if i == 0 => dirs.push(b"/".to_vec()),
                "" => {}
                step => dirs.push(unescaped(step)?),
            }
        }
        Ok(FtpUrl { login, host: host.to_string(), port, dirs, file: unescaped(file)?, path: format!("/{path}") })
    }

    /// `HOST[:PORT]`, as a URL and a `Host` header write it.
    #[cfg(not(target_arch = "wasm32"))]
    fn server(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        match self.port {
            21 => host,
            port => format!("{host}:{port}"),
        }
    }
}

/// `text` with its percent escapes undone. A `/` or a control character it
/// escapes is refused: the one would be read as a step of the path, the other
/// as the end of a command.
fn unescaped(text: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi << 4 | lo) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    if out.iter().any(|b| matches!(b, b'/' | 0..=31 | 127)) {
        return Err("has an escaped `/` or control character");
    }
    Ok(out)
}

/// Why one attempt at a retrieval failed: for a reason another attempt may not
/// meet — a broken connection, or a reply that says to try again later (`4xx`)
/// — or with the server's answer (`5xx`: no such file, a login refused).
#[cfg(not(target_arch = "wasm32"))]
enum Failure {
    Again(Failed, anyhow::Error),
    Answer(anyhow::Error),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Failure {
        Failure::Again(Failed::Lost, e.into())
    }
}

/// What becomes of the file's bytes that `from` gives: they go into `into`, all but the
/// first `but`. How many there were.
#[cfg(not(target_arch = "wasm32"))]
fn take(from: impl Read, but: u64, into: &mut dyn Store) -> Result<u64, Failure> {
    super::spool::pour(from, but, into).map_err(|stopped| match stopped {
        Stopped::Reading(e) => e.into(),
        Stopped::Writing(e) => Failure::Answer(anyhow!("holding the file: {e}")),
    })
}

/// The failure a negative reply to `what` is.
#[cfg(not(target_arch = "wasm32"))]
fn refused(what: &str, code: u16, text: &str) -> Failure {
    let e = anyhow!("{what}: the server answered {code} {text}");
    if (400..500).contains(&code) {
        Failure::Again(Failed::Busy, e)
    } else {
        Failure::Answer(e)
    }
}

/// A login's user and password.
#[cfg(not(target_arch = "wasm32"))]
type Login = (Vec<u8>, Vec<u8>);

/// Retrieve the file `url` names and put it into `into`, all but its first `but`
/// bytes, logged in as the `USER:PASSWORD` given (`curl -u`), else as the URL's user,
/// else, with `netrc`, as the user `~/.netrc` gives the host, else as `anonymous`.
///
/// With `dated`, the server is asked when the file was last modified: what it says, in
/// seconds since 1970-01-01 UTC, is given where it does.
///
/// Retried as an HTTP fetch is: an attempt that fails for a reason another
/// may not meet is followed by another, as often as `limits` say; the server's
/// answer — no such file, a login refused — is the outcome.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn retrieve(
    url: &FtpUrl,
    login: Option<&str>,
    netrc: super::Netrc,
    dated: bool,
    limits: &Limits,
    but: u64,
    into: &mut dyn Store,
) -> anyhow::Result<Option<i64>> {
    let given = match (login, &url.login) {
        (Some(login), _) => Some(login.to_string()),
        (None, None) if !netrc.is_never() => net::netrc_login(&url.host)?,
        _ => None,
    };
    let login: Option<Login> = match given {
        Some(given) => {
            let (user, password) = given.split_once(':').unwrap_or((&given, ""));
            if given.bytes().any(|b| matches!(b, 0..=31 | 127)) {
                anyhow::bail!("the login `{user}` has a control character");
            }
            Some((user.into(), password.into()))
        }
        None => url.login.clone(),
    };
    let proxy = net::proxy_for("ftp", &url.host)?;
    let before = into.held();
    let (began, mut tried) = (std::time::Instant::now(), 0);
    loop {
        tried += 1;
        let waits = limits.waits(began);
        let attempted = match &proxy {
            Some(proxy) => attempt_through(proxy, url, login.as_ref(), dated, waits, limits.rate, but, into),
            None => attempt_retrieval(url, login.as_ref(), dated, waits, limits.rate, but, into),
        };
        match attempted {
            Ok(modified) => return Ok(modified),
            Err(Failure::Answer(e)) => return Err(e),
            Err(Failure::Again(failed, e)) if !limits.again(tried, began, failed) => return Err(e),
            Err(Failure::Again(..)) => into.cut(before)?,
        }
    }
}

/// wasm has no network — see [`crate::io::http_get`].
#[cfg(target_arch = "wasm32")]
pub(crate) fn retrieve(
    url: &FtpUrl,
    _login: Option<&str>,
    _netrc: super::Netrc,
    _dated: bool,
    _limits: &Limits,
    _but: u64,
    _into: &mut dyn Store,
) -> anyhow::Result<Option<i64>> {
    anyhow::bail!("retrieving a file from {} over the network is not supported in the wasm build", url.host)
}

/// Ask `proxy` for the file: a GET of the FTP URL. The login goes in the URL and
/// as basic authorization, since a proxy may read either.
///
/// The request is HTTP/1.0, so the answer's body is sent whole and ends where
/// its `Content-Length` says, or without one where the connection does.
#[cfg(not(target_arch = "wasm32"))]
fn attempt_through(
    proxy: &Proxy,
    url: &FtpUrl,
    login: Option<&Login>,
    dated: bool,
    waits: Waits,
    rate: Option<u64>,
    but: u64,
    into: &mut dyn Store,
) -> Result<Option<i64>, Failure> {
    let through = format!("the proxy {}:{}", proxy.host, proxy.port);
    let server = url.server();
    let mut user_info = String::new();
    let mut headers = format!("Host: {server}\r\nUser-Agent: owlmake/{}\r\nAccept: */*\r\n", env!("CARGO_PKG_VERSION"));
    if let Some((user, password)) = login {
        user_info = format!("{}:{}@", net::percent_encoded(user), net::percent_encoded(password));
        let login = [user.as_slice(), password].join(&b':');
        headers.push_str(&format!("Authorization: {}\r\n", net::basic_authorization(&login)));
    }
    if let Some(given) = proxy.authorization() {
        headers.push_str(&format!("Proxy-Authorization: {given}\r\n"));
    }
    // What a URL may not hold as it is, a blank among it, ends the request line.
    let path: String = url.path.chars().map(|c| match c {
        '!'..='~' => c.to_string(),
        c => net::percent_encoded(c.to_string().as_bytes()),
    }).collect();
    let mut stream = dial(&proxy.host, proxy.port, waits)?;
    stream.write_all(format!("GET ftp://{user_info}{server}{path} HTTP/1.0\r\n{headers}\r\n").as_bytes())?;

    let mut answer = std::io::BufReader::new(Timed { stream, waits });
    let mut line = || -> std::io::Result<String> {
        let mut line = Vec::new();
        if answer.read_until(b'\n', &mut line)? == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the proxy closed the connection"));
        }
        Ok(String::from_utf8_lossy(&line).trim_end().to_string())
    };
    let status = line()?;
    let code = status.split_once(' ').filter(|(version, _)| version.starts_with("HTTP/"));
    let Some(code) = code.and_then(|(_, rest)| rest.get(..3)?.parse::<u16>().ok()) else {
        let e = anyhow!("{through} sent `{status}`, which is no answer to an HTTP request");
        return Err(Failure::Again(Failed::Lost, e));
    };
    let (mut length, mut modified) = (None, None);
    loop {
        let header = line()?;
        let Some((name, value)) = header.split_once(':') else { break };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse::<u64>().ok(),
            "last-modified" => modified = crate::build::recipe::http_date_secs(value.trim()),
            "transfer-encoding" => {
                return Err(Failure::Answer(anyhow!("{through} sent the file coded as `{}`, unasked", value.trim())));
            }
            _ => {}
        }
    }
    if !(200..300).contains(&code) {
        let e = anyhow!("{through} answered {}", status.split_once(' ').map_or("", |(_, rest)| rest));
        let busy = matches!(code, 408 | 429 | 500..=599);
        return Err(if busy { Failure::Again(Failed::Busy, e) } else { Failure::Answer(e) });
    }
    let sent = take(Paced::new(answer, rate), but, into)?;
    match length {
        Some(length) if length != sent => {
            let e = anyhow!("{through} sent {sent} of the file's {length} bytes");
            Err(Failure::Again(Failed::Lost, e))
        }
        _ => Ok(modified.filter(|_| dated)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn attempt_retrieval(
    url: &FtpUrl,
    login: Option<&Login>,
    dated: bool,
    waits: Waits,
    rate: Option<u64>,
    but: u64,
    into: &mut dyn Store,
) -> Result<Option<i64>, Failure> {
    let (user, password) = match login {
        Some((user, password)) => (user.as_slice(), password.as_slice()),
        None => (&b"anonymous"[..], ANONYMOUS_PASSWORD),
    };
    let mut control = Control::connect(&url.host, url.port, waits)?;
    let shown = String::from_utf8_lossy(user).into_owned();
    // The greeting; `120` says when the service will be ready, and is followed
    // by the greeting itself.
    let (mut code, mut text) = control.reply()?;
    if code == 120 {
        (code, text) = control.reply()?;
    }
    if code != 220 {
        return Err(refused("connecting", code, &text));
    }
    let (code, text) = control.command(b"USER ", user)?;
    match code {
        230 => {}
        331 => {
            let (code, text) = control.command(b"PASS ", password)?;
            if !(200..300).contains(&code) {
                return Err(refused(&format!("logging in as {shown}"), code, &text));
            }
        }
        _ => return Err(refused(&format!("logging in as {shown}"), code, &text)),
    }
    control.expect(b"TYPE I", b"", "asking for a binary transfer")?;
    for dir in &url.dirs {
        let what = format!("changing to the directory {}", String::from_utf8_lossy(dir));
        control.expect(b"CWD ", dir, &what)?;
    }
    let shown_file = String::from_utf8_lossy(&url.file).into_owned();
    // A server that cannot date the file leaves it to be dated when it is
    // written.
    let modified = match dated {
        true => match control.command(b"MDTM ", &url.file)? {
            (213, text) => mdtm_secs(&text),
            _ => None,
        },
        false => None,
    };
    let data = control.passive()?;
    let (code, text) = control.command(b"RETR ", &url.file)?;
    if !(100..300).contains(&code) {
        return Err(refused(&format!("retrieving {shown_file}"), code, &text));
    }
    take(Paced::new(data, rate), but, into)?;
    // A preliminary reply is followed by the one that says how it ended.
    if code < 200 {
        let (code, text) = control.reply()?;
        if !(200..300).contains(&code) {
            return Err(refused(&format!("retrieving {shown_file}"), code, &text));
        }
    }
    // The file is in hand: the session is closed without waiting to be told.
    let _ = control.writer.write_all(b"QUIT\r\n");
    Ok(modified)
}

/// The connection commands are sent and replies read on.
#[cfg(not(target_arch = "wasm32"))]
struct Control {
    reader: std::io::BufReader<Timed>,
    writer: std::net::TcpStream,
    /// The server's address: data connections are made to it, at the port a
    /// passive reply names.
    server: std::net::IpAddr,
    /// How long it is waited for, on either connection.
    waits: Waits,
}

#[cfg(not(target_arch = "wasm32"))]
impl Control {
    fn connect(host: &str, port: u16, waits: Waits) -> Result<Control, Failure> {
        let writer = dial(host, port, waits)?;
        let server = writer.peer_addr()?.ip();
        let reader = std::io::BufReader::new(Timed { stream: writer.try_clone()?, waits });
        Ok(Control { reader, writer, server, waits })
    }

    /// The next reply: its code and the text of its last line. A reply of
    /// several lines opens with `CODE-` and closes with a line that opens with
    /// `CODE `.
    fn reply(&mut self) -> std::io::Result<(u16, String)> {
        let first = self.line()?;
        let code: u16 = match first.get(..3).filter(|c| c.bytes().all(|b| b.is_ascii_digit())) {
            Some(code) => code.parse().expect("three digits"),
            None => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("the server sent `{first}`, which is not a reply"),
                ))
            }
        };
        let mut last = first;
        if last.as_bytes().get(3) == Some(&b'-') {
            let end = format!("{code} ");
            loop {
                last = self.line()?;
                if last.starts_with(&end) {
                    break;
                }
            }
        }
        Ok((code, last.get(4..).unwrap_or_default().to_string()))
    }

    fn line(&mut self) -> std::io::Result<String> {
        let mut line = Vec::new();
        if self.reader.read_until(b'\n', &mut line)? == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the server closed the connection"));
        }
        while line.last().is_some_and(|b| matches!(b, b'\r' | b'\n')) {
            line.pop();
        }
        Ok(String::from_utf8_lossy(&line).into_owned())
    }

    /// Send `verb` followed by `argument`, and read the reply.
    fn command(&mut self, verb: &[u8], argument: &[u8]) -> std::io::Result<(u16, String)> {
        let mut line = Vec::with_capacity(verb.len() + argument.len() + 2);
        line.extend_from_slice(verb);
        line.extend_from_slice(argument);
        line.extend_from_slice(b"\r\n");
        self.writer.write_all(&line)?;
        self.writer.flush()?;
        self.reply()
    }

    /// Send a command that must be answered with a completion (`2xx`).
    fn expect(&mut self, verb: &[u8], argument: &[u8], what: &str) -> Result<(), Failure> {
        match self.command(verb, argument)? {
            (code, _) if (200..300).contains(&code) => Ok(()),
            (code, text) => Err(refused(what, code, &text)),
        }
    }

    /// Open a passive data connection: `PASV` to a server reached over IPv4,
    /// or `EPSV` where that is refused or the server is reached over IPv6.
    /// The connection is made to the server this one is open to, at the port
    /// the reply names.
    fn passive(&mut self) -> Result<Timed, Failure> {
        let mut port = None;
        if self.server.is_ipv4() {
            match self.command(b"PASV", b"")? {
                (227, text) => {
                    port = Some(pasv_port(&text).ok_or_else(|| {
                        Failure::Answer(anyhow!("the server answered PASV with 227 {text}, which names no port"))
                    })?)
                }
                (code, text) if (400..500).contains(&code) => {
                    return Err(refused("opening a data connection", code, &text));
                }
                _ => {}
            }
        }
        let port = match port {
            Some(port) => port,
            None => match self.command(b"EPSV", b"")? {
                (229, text) => epsv_port(&text).ok_or_else(|| {
                    Failure::Answer(anyhow!("the server answered EPSV with 229 {text}, which names no port"))
                })?,
                (code, text) => return Err(refused("opening a data connection", code, &text)),
            },
        };
        let address = std::net::SocketAddr::new(self.server, port);
        let stream = connect(&[address], self.waits)
            .map_err(|e| Failure::Again(Failed::connecting(e.kind()), anyhow!("opening a data connection to {address}: {e}")))?;
        Ok(Timed { stream, waits: self.waits })
    }
}

/// A connection to `host`.
#[cfg(not(target_arch = "wasm32"))]
fn dial(host: &str, port: u16, waits: Waits) -> Result<std::net::TcpStream, Failure> {
    use std::net::ToSocketAddrs as _;
    let addresses: Vec<std::net::SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| Failure::Again(Failed::Unreached, anyhow!("resolving {host}: {e}")))?
        .collect();
    connect(&addresses, waits)
        .map_err(|e| Failure::Again(Failed::connecting(e.kind()), anyhow!("connecting to {host}:{port}: {e}")))
}

/// What a connection sends, waited for as `waits` says at each read of it.
#[cfg(not(target_arch = "wasm32"))]
struct Timed {
    stream: std::net::TcpStream,
    waits: Waits,
}

#[cfg(not(target_arch = "wasm32"))]
impl std::io::Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.waits.over() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the time the fetch may take is over"));
        }
        self.stream.set_read_timeout(self.waits.within(self.waits.silence))?;
        self.stream.read(buf)
    }
}

/// A connection to the first of `addresses` that takes one, waited for as `waits`
/// says.
#[cfg(not(target_arch = "wasm32"))]
fn connect(addresses: &[std::net::SocketAddr], waits: Waits) -> std::io::Result<std::net::TcpStream> {
    let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "no address");
    for address in addresses {
        let connected = match waits.within(waits.connect) {
            Some(limit) => std::net::TcpStream::connect_timeout(address, limit),
            None => std::net::TcpStream::connect(address),
        };
        match connected {
            Ok(stream) => {
                stream.set_write_timeout(waits.within(Some(Duration::from_secs(300))))?;
                return Ok(stream);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The port a `PASV` reply names: the last two of its six numbers,
/// `h1,h2,h3,h4,p1,p2`.
fn pasv_port(text: &str) -> Option<u16> {
    let numbers = text
        .split(|c: char| !c.is_ascii_digit() && c != ',')
        .find(|run| run.matches(',').count() == 5)?;
    let n: Vec<u16> = numbers.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    if n.iter().any(|&b| b > 255) {
        return None;
    }
    Some(n[4] << 8 | n[5])
}

/// The port an `EPSV` reply names: `(|||PORT|)`, `|` being whichever character
/// the server delimits with.
fn epsv_port(text: &str) -> Option<u16> {
    let inner = text.split_once('(')?.1.split_once(')')?.0;
    let delimiter = inner.chars().next()?;
    let fields: Vec<&str> = inner.split(delimiter).collect();
    match fields.as_slice() {
        ["", "", "", port, ""] => port.parse().ok(),
        _ => None,
    }
}

/// The time an `MDTM` reply gives, `YYYYMMDDHHMMSS` in UTC, as seconds since
/// 1970-01-01. A fraction of a second after it is dropped.
fn mdtm_secs(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits = text.get(..14).filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    if !matches!(text.as_bytes().get(14), None | Some(b'.')) {
        return None;
    }
    let n = |from: usize, to: usize| digits[from..to].parse::<i64>().expect("digits");
    let (year, month, day) = (n(0, 4), n(4, 6), n(6, 8));
    let (hour, minute, second) = (n(8, 10), n(10, 12), n(12, 14));
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = crate::io::obo::days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(url: &str) -> FtpUrl {
        FtpUrl::parse(url).unwrap_or_else(|why| panic!("{url} {why}"))
    }

    fn text(bytes: &[Vec<u8>]) -> Vec<String> {
        bytes.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect()
    }

    /// The URL's path is the directories to change to, one at a time from the
    /// login directory, and the file; its escapes are undone, and a fragment is
    /// no part of it.
    #[test]
    fn a_url_is_the_steps_to_its_file() {
        let url = parsed("ftp://ftp.ncbi.nih.gov/gene/DATA/mim2gene_medgen");
        assert_eq!((url.host.as_str(), url.port, url.login.is_none()), ("ftp.ncbi.nih.gov", 21, true));
        assert_eq!((text(&url.dirs), String::from_utf8_lossy(&url.file).as_ref()), (vec!["gene".into(), "DATA".into()], "mim2gene_medgen"));
        let url = parsed("FTP://someone:p%40ss@127.0.0.1:2121//pub/with%20space.txt#part");
        assert_eq!((url.host.as_str(), url.port), ("127.0.0.1", 2121));
        assert_eq!(url.login, Some((b"someone".to_vec(), b"p@ss".to_vec())));
        assert_eq!(text(&url.dirs), ["/", "pub"]);
        assert_eq!(url.file, b"with space.txt");
        let url = parsed("ftp://[::1]:2121/a//b/x.obo");
        assert_eq!((url.host.as_str(), url.port, text(&url.dirs)), ("::1", 2121, vec!["a".into(), "b".into()]));
        assert!(parsed("ftp://host/x.obo").dirs.is_empty());
    }

    /// A URL that names no one file is refused, with the reason.
    #[test]
    fn a_url_that_names_no_one_file_is_refused() {
        for (url, why) in [
            ("ftp://host/pub/", "names a directory, not a file"),
            ("ftp://host", "names a directory, not a file"),
            ("ftp://host/pub/*.obo", "names files by a pattern"),
            ("ftp://host/pub/x?.obo", "names files by a pattern"),
            ("ftp://host/pub/x.obo;type=a", "has a parameter (`;type=`)"),
            ("ftp://someone@host/x.obo", "names a user with no password"),
            ("ftp://host/a%2Fb/x.obo", "has an escaped `/` or control character"),
            ("ftp://host/x.obo%0D%0ADELE%20y", "has an escaped `/` or control character"),
            ("ftp://:21/x.obo", "names no host"),
            ("ftp://host:ftp/x.obo", "has a port that is not a number"),
            ("http://host/x.obo", "is not an ftp URL"),
        ] {
            assert_eq!(FtpUrl::parse(url), Err(why), "{url}");
        }
    }

    #[test]
    fn a_passive_reply_names_the_port() {
        assert_eq!(pasv_port("Entering Passive Mode (127,0,0,1,117,121)."), Some(117 * 256 + 121));
        assert_eq!(pasv_port("=10,0,0,7,4,1"), Some(1025));
        assert_eq!(pasv_port("Entering Passive Mode"), None);
        assert_eq!(epsv_port("Entering extended passive mode (|||30013|)."), Some(30013));
        assert_eq!(epsv_port("Entering Extended Passive Mode (!!!6446!)"), Some(6446));
        assert_eq!(epsv_port("Entering Extended Passive Mode (|1|::1|6446|)"), None);
    }

    #[test]
    fn a_modification_time_is_read_as_utc() {
        assert_eq!(mdtm_secs("20240305060708"), Some(1_709_618_828));
        assert_eq!(mdtm_secs("20150101000000.123"), Some(1_420_070_400));
        assert_eq!(mdtm_secs("191240305060708"), None);
        assert_eq!(mdtm_secs("2024030506070"), None);
        assert_eq!(mdtm_secs("20241305060708"), None);
    }
}
