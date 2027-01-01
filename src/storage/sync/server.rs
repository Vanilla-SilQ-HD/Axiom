//! Удалённый транспорт. Токен личного сервера идёт через stdin в curl,
//! локальный ключ шифрования этот модуль вообще не получает.
use super::{Error, MAX_FILE, Result, Secret};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    process::Stdio,
};
use url::{Host, Url};
use zeroize::Zeroizing;

pub(super) struct Server {
    base: String,
    token: Secret,
    local: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u8,
    devices: Vec<String>,
}

impl Server {
    pub(super) fn connect(base: String, token: Secret) -> Result<Self> {
        let raw = base.trim();
        if raw.len() > 1024
            || raw.contains(['\\', '?', '#', '@'])
            || raw.chars().any(|c| c.is_control() || c.is_whitespace())
            || !raw
                .split_once("://")
                .is_some_and(|(_, s)| !s.starts_with('/'))
        {
            return Err(Error::Address);
        }
        let mut url = Url::parse(raw).map_err(|_| Error::Address)?;
        let local = match url.host() {
            Some(Host::Domain("localhost")) => true,
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if !(url.scheme() == "https" || url.scheme() == "http" && local)
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || !url
                .path()
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
        {
            return Err(Error::Address);
        }
        if url.scheme() == "http" && url.host_str() == Some("localhost") {
            url.set_host(Some("127.0.0.1"))
                .map_err(|_| Error::Address)?;
        }
        let base = url.as_str().trim_end_matches('/').to_owned();
        if !(32..=128).contains(&token.expose().len())
            || !token
                .expose()
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        {
            return Err(Error::Auth);
        }
        Ok(Self { base, token, local })
    }

    pub(super) fn list(&self, version: u8) -> Result<Vec<String>> {
        let (code, body) = self.request(version, "", None, None, 8192)?;
        if version >= 2 && code == 404 {
            return Err(Error::Upgrade);
        }
        if code != 200 {
            return Err(Error::Format);
        }
        let index: Index = serde_json::from_slice(&body).map_err(|_| Error::Format)?;
        if index.version != version {
            return Err(Error::Format);
        }
        Ok(index.devices)
    }

    pub(super) fn get(
        &self,
        version: u8,
        id: &str,
        old: Option<&String>,
    ) -> Result<Option<Vec<u8>>> {
        let header = old.map(|t| format!("If-None-Match: \"{t}\""));
        let (code, body) = self.request(version, &format!("/{id}"), header, None, MAX_FILE)?;
        match code {
            200 => Ok(Some(body)),
            304 if old.is_some() => Ok(None),
            404 => Err(Error::Changed),
            _ => Err(Error::Format),
        }
    }

    pub(super) fn put(
        &self,
        version: u8,
        id: &str,
        bytes: &[u8],
        prior: Option<&String>,
    ) -> Result<()> {
        let header = prior.map_or_else(
            || "If-None-Match: *".to_owned(),
            |t| format!("If-Match: \"{t}\""),
        );
        let (code, _) =
            self.request(version, &format!("/{id}"), Some(header), Some(bytes), 8192)?;
        if code != 204 {
            return Err(Error::Format);
        }
        Ok(())
    }

    fn request(
        &self,
        version: u8,
        suffix: &str,
        header: Option<String>,
        upload: Option<&[u8]>,
        limit: usize,
    ) -> Result<(u16, Vec<u8>)> {
        let mut cmd = crate::stats::curl();
        if self.local {
            cmd.args(["--noproxy", "*"]);
            if self.base.starts_with("http://") {
                cmd.args(["--proto", "=http"]);
            }
        } else {
            crate::net::route_curl(&mut cmd);
        }
        if let Some(header) = header {
            cmd.arg("--header").arg(header);
        }
        // На диске и в списке параметров процесса нет расшифрованного снимка.
        let mut file;
        if let Some(bytes) = upload {
            file = tempfile::NamedTempFile::new().map_err(|_| Error::Storage)?;
            file.write_all(bytes)
                .and_then(|_| file.flush())
                .map_err(|_| Error::Storage)?;
            cmd.args([
                "--header",
                "Content-Type: application/octet-stream",
                "--header",
                "Expect:",
                "--upload-file",
            ])
            .arg(file.path());
        }
        let mut child = cmd
            .args([
                "--globoff",
                "--connect-timeout",
                "8",
                "--max-time",
                "40",
                "--max-redirs",
                "0",
                "--max-filesize",
                &limit.to_string(),
                "--write-out",
                "\n%{http_code}",
                "--config",
                "-",
                "--url",
            ])
            .arg(format!("{}/v{version}{suffix}", self.base))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Error::Network)?;
        let mut input = Zeroizing::new(String::from("header = \"Authorization: Bearer "));
        input.push_str(self.token.expose());
        input.push_str("\"\n");
        let wrote = child
            .stdin
            .take()
            .is_some_and(|mut w| w.write_all(input.as_bytes()).is_ok());
        drop(input);
        let mut data = Vec::new();
        let read = child
            .stdout
            .take()
            .is_some_and(|r| r.take(limit as u64 + 5).read_to_end(&mut data).is_ok());
        let status = child.wait().map_err(|_| Error::Network)?;
        if data.len() > limit + 4 || status.code() == Some(63) {
            return Err(Error::Limit);
        }
        if !read || !wrote || !status.success() {
            return Err(Error::Network);
        }
        let offset = data.len().checked_sub(4).ok_or(Error::Network)?;
        if data[offset] != b'\n' {
            return Err(Error::Network);
        }
        let status = std::str::from_utf8(&data[offset + 1..])
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(Error::Network)?;
        data.truncate(offset);
        match status {
            401 | 403 => Err(Error::Auth),
            409 | 412 => Err(Error::Changed),
            413 | 507 => Err(Error::Limit),
            500..=599 => Err(Error::Network),
            _ => Ok((status, data)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_transport_and_bearer() {
        let token = "test-123456789012345678901234567890";
        for base in [
            "https://sync.example.org",
            "https://home.test:8080/silqo",
            "http://[::1]:8877",
            "http://127.0.0.1",
            "http://localhost:81",
        ] {
            assert!(Server::connect(base.into(), token.into()).is_ok());
        }
        for base in [
            "http://home.test",
            "https://a:b@sync.test/",
            "https://a.test/?x",
            "ftp://server",
            "file:///tmp/file",
            "https://a.test\nx",
            "http://localhost.other",
            "http://192.168.1.1",
            "https://a.test/%2f",
        ] {
            assert!(matches!(
                Server::connect(base.into(), token.into()),
                Err(Error::Address)
            ));
        }
        for token in [
            "",
            "short",
            "01234567890123456789012345678901\nbad",
            "01234567890123456789012345678901\"",
        ] {
            assert!(matches!(
                Server::connect("https://a.test".into(), token.into()),
                Err(Error::Auth)
            ));
        }
    }
}
