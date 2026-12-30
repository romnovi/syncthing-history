//! Settings, all from environment variables.

use crate::syncthing::Syncthing;
use jiff::tz::TimeZone;
use std::{net::SocketAddr, path::PathBuf, time::Duration};

pub struct Config {
    pub scan: Vec<ScanEntry>,
    pub scan_depth: usize,
    pub index_ttl: Duration,
    pub tz: TimeZone,
    pub tz_name: String,
    /// Largest file that is compared as text.
    pub max_diff_bytes: u64,
    /// Accepted `Host` names besides localhost and IP addresses, lower case.
    /// `*` accepts any.
    pub allowed_hosts: Vec<String>,
    /// Knows the names of the user's devices, if it may be asked.
    pub syncthing: Option<Syncthing>,
}

/// One entry of `SCAN_DIRS`: `[name=]directory[|versions directory]`.
#[derive(Debug, PartialEq, Eq)]
pub struct ScanEntry {
    pub name: Option<String>,
    pub dir: PathBuf,
    pub versions: Option<PathBuf>,
}

pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

pub fn listen_addr(env: Env<'_>) -> Result<SocketAddr, String> {
    let text = env("LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
    text.parse().map_err(|_| format!("LISTEN: expected ADDRESS:PORT, got {text:?}"))
}

impl Config {
    pub fn from_env(env: Env<'_>) -> Result<Config, String> {
        let dirs = env("SCAN_DIRS").unwrap_or_default();
        let scan = parse_scan_dirs(&dirs)?;
        if scan.is_empty() {
            return Err("SCAN_DIRS is required, for example SCAN_DIRS=/data".into());
        }
        let index_ttl = number(env, "INDEX_TTL", 60)?;
        if index_ttl == 0 {
            // An open page would find the index outdated each time it asks, and never stop asking.
            return Err("INDEX_TTL: must be at least 1".into());
        }
        let (tz, tz_name) = time_zone(env("TZ"))?;
        Ok(Config {
            scan,
            scan_depth: number(env, "SCAN_DEPTH", 3)?,
            index_ttl: Duration::from_secs(index_ttl),
            tz,
            tz_name,
            max_diff_bytes: number(env, "MAX_DIFF_BYTES", 2 * 1024 * 1024)?,
            allowed_hosts: env("ALLOWED_HOSTS")
                .unwrap_or_default()
                .split(',')
                .map(|h| h.trim().to_ascii_lowercase())
                .filter(|h| !h.is_empty())
                .collect(),
            syncthing: Syncthing::new(env("SYNCTHING_URL"), env("SYNCTHING_API_KEY"))?,
        })
    }
}

fn number<T: std::str::FromStr>(env: Env<'_>, key: &str, default: T) -> Result<T, String> {
    match env(key).filter(|v| !v.is_empty()) {
        Some(v) => v.trim().parse().map_err(|_| format!("{key}: expected a number, got {v:?}")),
        None => Ok(default),
    }
}

fn time_zone(value: Option<String>) -> Result<(TimeZone, String), String> {
    let Some(name) = value.filter(|v| !v.is_empty()) else {
        let tz = TimeZone::try_system().unwrap_or(TimeZone::UTC);
        let name = tz.iana_name().unwrap_or("UTC").to_owned();
        return Ok((tz, name));
    };
    TimeZone::get(&name)
        .or_else(|_| TimeZone::posix(&name))
        .map(|tz| (tz, name.clone()))
        .map_err(|_| format!("TZ: unknown time zone {name:?}, expected a name like Europe/Berlin"))
}

fn parse_scan_dirs(text: &str) -> Result<Vec<ScanEntry>, String> {
    text.split(',').map(str::trim).filter(|e| !e.is_empty()).map(parse_entry).collect()
}

fn parse_entry(entry: &str) -> Result<ScanEntry, String> {
    // A name never contains a slash, so `/data/a=b` is a plain path.
    let (name, paths) = match entry.split_once('=') {
        Some((name, rest)) if !name.contains('/') => (Some(name.trim()), rest),
        _ => (None, entry),
    };
    let (dir, versions) = match paths.split_once('|') {
        Some((dir, versions)) => (dir.trim(), Some(versions.trim())),
        None => (paths.trim(), None),
    };
    if name == Some("") || dir.is_empty() || versions == Some("") {
        return Err(format!("SCAN_DIRS: cannot read {entry:?}, expected [name=]/dir[|/versions]"));
    }
    Ok(ScanEntry { name: name.map(Into::into), dir: dir.into(), versions: versions.map(Into::into) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: Option<&str>, dir: &str, versions: Option<&str>) -> ScanEntry {
        ScanEntry { name: name.map(Into::into), dir: dir.into(), versions: versions.map(Into::into) }
    }

    fn load(vars: &[(&str, &str)]) -> Result<Config, String> {
        Config::from_env(&|key| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn reads_every_entry_form() {
        assert_eq!(
            parse_scan_dirs("/data, Notes=/data/notes ,Docs=/data/docs|/versions/docs,,/odd=name").unwrap(),
            [
                entry(None, "/data", None),
                entry(Some("Notes"), "/data/notes", None),
                entry(Some("Docs"), "/data/docs", Some("/versions/docs")),
                entry(None, "/odd=name", None),
            ]
        );
        for bad in ["=/data", "Notes=", "/data|"] {
            assert!(parse_scan_dirs(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_settings_with_the_variable_name() {
        for (vars, key) in [
            (vec![], "SCAN_DIRS"),
            (vec![("SCAN_DIRS", "/d"), ("TZ", "Mars/Olympus")], "TZ"),
            (vec![("SCAN_DIRS", "/d"), ("INDEX_TTL", "soon")], "INDEX_TTL"),
            (vec![("SCAN_DIRS", "/d"), ("INDEX_TTL", "0")], "INDEX_TTL"),
            (vec![("SCAN_DIRS", "/d"), ("SYNCTHING_API_KEY", "abc")], "SYNCTHING_URL"),
        ] {
            let error = load(&vars).err().unwrap();
            assert!(error.starts_with(key), "{error}");
        }
        assert!(listen_addr(&|_| Some("8080".into())).is_err());
    }

    #[test]
    fn applies_defaults() {
        let config = load(&[("SCAN_DIRS", "/d"), ("TZ", "Europe/Berlin"), ("ALLOWED_HOSTS", "NAS.local, ")]).unwrap();
        assert_eq!((config.scan_depth, config.index_ttl.as_secs()), (3, 60));
        assert_eq!(config.allowed_hosts, ["nas.local"]);
        assert!(config.syncthing.is_none());
    }
}
