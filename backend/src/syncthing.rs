//! Asks Syncthing what the user's devices are called.
//!
//! This is the only request that is ever sent to it. The key would allow far more.

use crate::conflicts::is_device;
use axum::http::Uri;
use serde::Deserialize;
use std::{
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(3);
/// Before asking again.
const PAUSE: Duration = Duration::from_millis(500);
/// Far more than the settings of thousands of devices.
const MAX_ANSWER: u64 = 4 * 1024 * 1024;

pub struct Syncthing {
    /// Host and port.
    address: String,
    /// Of the page, if a reverse proxy has it below a path. Has no slash at the end.
    path: String,
    key: String,
}

#[derive(Deserialize)]
struct Device {
    #[serde(rename = "deviceID")]
    id: String,
    name: String,
}

impl Syncthing {
    /// `None` without a key, as nothing can be asked then.
    pub fn new(url: Option<String>, key: Option<String>) -> Result<Option<Syncthing>, String> {
        let given = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let Some(key) = given(key) else { return Ok(None) };
        // It is sent in a header. The message must not show it.
        if !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("SYNCTHING_API_KEY: contains characters that a key cannot have".into());
        }
        let url = given(url).ok_or("SYNCTHING_URL: required with SYNCTHING_API_KEY")?;
        // It may contain a password, so the message must not show it either.
        let (address, path) =
            parse_url(&url).ok_or("SYNCTHING_URL: expected a URL like http://syncthing:8384, without a login")?;
        Ok(Some(Syncthing { address, path, key }))
    }

    /// The first seven characters of the IDs of all devices that have a name, and the
    /// names. Devices tell each other their names, so most have one. If there is no
    /// answer at all, it asks again until `patience` is over.
    pub fn device_names(&self, patience: Duration) -> Result<Vec<(String, String)>, String> {
        let end = Instant::now() + patience;
        let (head, body) = loop {
            match self.get("/rest/config/devices") {
                Ok(answer) => break answer,
                Err(_) if Instant::now() < end => thread::sleep(PAUSE),
                Err(e) => return Err(e.to_string()),
            }
        };
        let status = head.lines().next().and_then(|line| line.split_once(' ')).map_or("", |(_, status)| status);
        match status.get(..3) {
            Some("200") => {}
            Some("401" | "403") => return Err(format!("it answered {status:?}. Check SYNCTHING_API_KEY")),
            Some("301" | "302" | "307" | "308") => {
                return Err(format!("it answered {status:?}. It may want HTTPS, which is not supported here"));
            }
            _ => return Err(format!("it answered {status:?}")),
        }
        let devices: Vec<Device> = serde_json::from_slice(&body).map_err(|_| "the answer is not a list of devices")?;
        let short = |d: Device| {
            let id = d.id.split('-').next().filter(|id| is_device(id))?.to_owned();
            Some((id, d.name)).filter(|(_, name)| !name.is_empty())
        };
        Ok(devices.into_iter().filter_map(short).collect())
    }

    /// Returns the head and the body. With HTTP 1.0 the body is sent in one piece, and
    /// ends with the connection.
    fn get(&self, path: &str) -> io::Result<(String, Vec<u8>)> {
        let mut stream = self.connect()?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let Syncthing { address, path: base, key } = self;
        let request = format!("GET {base}{path} HTTP/1.0\r\nHost: {address}\r\nX-API-Key: {key}\r\n\r\n");
        stream.write_all(request.as_bytes())?;
        let mut answer = Vec::new();
        stream.take(MAX_ANSWER).read_to_end(&mut answer)?;
        let head_end = answer.windows(4).position(|w| w == b"\r\n\r\n");
        let head_end = head_end.ok_or_else(|| io::Error::other("the answer is not HTTP"))?;
        let body = answer.split_off(head_end + 4);
        Ok((String::from_utf8_lossy(&answer).into_owned(), body))
    }

    fn connect(&self) -> io::Result<TcpStream> {
        let mut result = Err(io::ErrorKind::NotFound.into());
        for address in self.address.to_socket_addrs()? {
            result = TcpStream::connect_timeout(&address, TIMEOUT);
            if result.is_ok() {
                break;
            }
        }
        result
    }
}

/// Returns the address with a port, and the path.
fn parse_url(url: &str) -> Option<(String, String)> {
    let uri: Uri = url.parse().ok()?;
    let authority = uri.authority()?;
    let plain = uri.scheme_str() == Some("http") && !authority.as_str().contains('@') && uri.query().is_none();
    // A port that is too large would count as none, and the key would be sent elsewhere.
    let port = match authority.port_u16() {
        None if authority.as_str() == authority.host() => 80,
        port => port?,
    };
    let address = format!("{}:{port}", authority.host());
    plain.then(|| (address, uri.path().trim_end_matches('/').to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_urls() {
        for (url, address, path) in [
            ("http://syncthing:8384", "syncthing:8384", ""),
            ("http://127.0.0.1:8384/", "127.0.0.1:8384", ""),
            ("http://nas.local/syncthing/", "nas.local:80", "/syncthing"),
            ("http://[::1]:8384", "[::1]:8384", ""),
        ] {
            assert_eq!(parse_url(url), Some((address.into(), path.into())), "{url}");
        }
        for url in [
            "syncthing:8384",
            "https://syncthing:8384",
            "http://a:b@syncthing",
            "http://a/?b",
            "http://a b",
            "/",
            "http://a:83840",
            "http://a:",
        ] {
            assert_eq!(parse_url(url), None, "{url}");
        }
    }

    #[test]
    fn needs_a_key_and_then_a_url() {
        let new = |url: &str, key: &str| Syncthing::new(Some(url.into()), Some(key.into()));
        assert!(new("http://syncthing:8384", " ").unwrap().is_none());
        assert!(new("http://syncthing:8384", "secret").unwrap().is_some());
        assert!(new("", "secret").err().unwrap().starts_with("SYNCTHING_URL"));
        let error = new("http://user:hunter2@syncthing", "secret").err().unwrap();
        assert!(error.starts_with("SYNCTHING_URL") && !error.contains("hunter2"), "{error}");
        let error = new("http://syncthing:8384", "secret\r\nX: y").err().unwrap();
        assert!(error.starts_with("SYNCTHING_API_KEY") && !error.contains("secret"), "{error}");
    }
}
