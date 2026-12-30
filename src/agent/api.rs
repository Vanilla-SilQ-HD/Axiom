//! OpenAI-совместимый API. curl получает ключ и тело через stdin.
//! Адрес передаётся отдельно, переходы по редиректам не разрешены.

use std::{
    io::{Read, Write},
    process::Stdio,
};

use serde_json::Value;
use url::{Host, Url};
use zeroize::Zeroizing;

use super::Result;

fn local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

pub(super) fn normalize(raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.len() > 1024
        || raw.contains(['\\', '?', '#', '@'])
        || !raw.split_once("://").is_some_and(|(scheme, rest)| {
            (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
                && !rest.starts_with('/')
        })
        || raw.chars().any(char::is_whitespace)
    {
        return Err("url");
    }
    let url = Url::parse(raw).map_err(|_| "url")?;
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || !(url.scheme() == "https" || url.scheme() == "http" && local(&url))
    {
        return Err("url");
    }
    let base = url.as_str().trim_end_matches('/');
    let base = base
        .strip_suffix("/chat/completions")
        .unwrap_or(base)
        .trim_end_matches('/');
    let base = if base == &url[..url::Position::BeforePath] {
        format!("{base}/v1")
    } else {
        base.to_owned()
    };
    (base.len() <= 1024).then_some(base).ok_or("url")
}

pub(super) fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 256
        && !model.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub(super) fn validate_key(key: &str) -> Result<()> {
    if key.len() > 2048
        || !key
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\'))
    {
        return Err("key");
    }
    Ok(())
}

pub(super) fn request(base: &str, key: &str, body: Option<&str>) -> Result<Value> {
    validate_key(key)?;
    let url = Url::parse(base).map_err(|_| "url")?;
    let (path, limit) = if body.is_some() {
        ("chat/completions", 128 * 1024)
    } else {
        ("models", 2 * 1024 * 1024)
    };
    let mut cmd = crate::stats::curl();
    if local(&url) {
        cmd.args(["--noproxy", "*"]);
        if url.scheme() == "http" {
            cmd.args(["--proto", "=http"]);
        }
    } else {
        crate::net::route_curl(&mut cmd);
    }
    let mut input = Zeroizing::new(String::new());
    if !key.is_empty() {
        input.push_str("header = \"Authorization: Bearer ");
        input.push_str(key);
        input.push_str("\"\n");
    }
    if let Some(json) = body {
        // JSON уже не содержит необработанных переводов строк. Экранируем
        // второй раз для формата curl, включая кавычки и обратные слеши.
        input.push_str("header = \"Content-Type: application/json\"\ndata-binary = ");
        input.push_str(&serde_json::to_string(json).map_err(|_| "bad")?);
        input.push('\n');
    }
    let mut child = cmd
        .args([
            "--globoff",
            "--connect-timeout",
            "8",
            "--max-time",
            if body.is_some() { "45" } else { "15" },
            "--max-redirs",
            "0",
            "--max-filesize",
            &limit.to_string(),
            "--header",
            "Accept: application/json",
            "--write-out",
            "\n%{http_code}",
            "--config",
            "-",
            "--url",
        ])
        .arg(format!("{base}/{path}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "net")?;
    let written = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(input.as_bytes()).is_ok());
    drop(input);
    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .is_some_and(|pipe| pipe.take(limit + 5).read_to_end(&mut output).is_ok());
    let status = child.wait().map_err(|_| "net")?;
    if output.len() as u64 > limit + 4 || status.code() == Some(63) {
        return Err("too_big");
    }
    if !written || !read || !status.success() {
        return Err("net");
    }
    parse(&output)
}

fn parse(output: &[u8]) -> Result<Value> {
    let split = output.iter().rposition(|b| *b == b'\n').ok_or("net")?;
    match &output[split + 1..] {
        b"200" => serde_json::from_slice(&output[..split]).map_err(|_| "upstream"),
        b"401" | b"403" => Err("auth"),
        b"404" => Err("not_found"),
        b"429" => Err("slow"),
        b"400" | b"422" => Err("bad"),
        b"000" => Err("net"),
        _ => Err("upstream"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread, time::Duration};

    #[test]
    fn only_https_and_local_http() {
        for url in [
            "http://localhost.example/v1",
            "http://192.168.1.1",
            "file:///test",
            "https:host",
            "https:///host",
            "https://name:pw@host",
            "https://host?q=token",
            "https://host/#abc",
            "http://127.0.0.1:8080@host",
            "http://[::2]",
            "https://host/a\nb",
        ] {
            assert_eq!(normalize(url), Err("url"), "{url}");
        }
        assert_eq!(
            normalize("https://example.org").unwrap(),
            "https://example.org/v1"
        );
        assert_eq!(
            normalize("https://a.org/api/v1/chat/completions/").unwrap(),
            "https://a.org/api/v1"
        );
        assert_eq!(
            normalize("http://[::1]:8000/v1").unwrap(),
            "http://[::1]:8000/v1"
        );
        assert_eq!(
            normalize("http://localhost:11434/v1/").unwrap(),
            "http://localhost:11434/v1"
        );
        let root = normalize("https://example.org/chat/completions/").unwrap();
        assert_eq!(normalize(&root).unwrap(), root);
        for bad in ["bad\r\nInjected: a", "key\"x", "key\\"] {
            assert!(validate_key(bad).is_err());
        }
    }

    #[test]
    fn errors_do_not_echo_the_response() {
        for (code, error) in [
            ("401", "auth"),
            ("403", "auth"),
            ("429", "slow"),
            ("404", "not_found"),
            ("307", "upstream"),
            ("500", "upstream"),
            ("000", "net"),
        ] {
            assert_eq!(
                parse(format!("private server error\n{code}").as_bytes()),
                Err(error)
            );
        }
    }

    #[test]
    fn sends_exact_json_and_bearer_only_to_local_fixture() {
        use std::io::{BufRead, BufReader};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let client = thread::spawn(move || {
            let input = serde_json::json!({"q": "Привет\n\"quote\" \\folder"}).to_string();
            let response = request(&base, "sample-key", Some(&input));
            let models = request(&base, "", None);
            (response, models)
        });
        listener.set_nonblocking(true).unwrap();
        for chat in [true, false] {
            let start = std::time::Instant::now();
            let mut socket = loop {
                if let Ok((socket, _)) = listener.accept() {
                    break socket;
                }
                assert!(start.elapsed() < Duration::from_secs(8));
                thread::sleep(Duration::from_millis(10));
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut request = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(request.read_line(&mut headers).unwrap() > 0);
            }
            if chat {
                assert!(headers.starts_with("POST /v1/chat/completions "));
                assert!(headers.contains("Authorization: Bearer sample-key\r\n"));
                let len = headers
                    .lines()
                    .find_map(|s| s.strip_prefix("Content-Length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut bytes = vec![0; len];
                request.read_exact(&mut bytes).unwrap();
                let sent: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(sent["q"], "Привет\n\"quote\" \\folder");
            } else {
                assert!(headers.starts_with("GET /v1/models "));
                assert!(!headers.contains("Authorization:"));
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .unwrap();
        }
        let (response, models) = client.join().unwrap();
        assert!(response.is_ok() && models.is_ok());
    }
}
