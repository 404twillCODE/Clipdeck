//! Linux only: videos reach the player over a small web server on this PC's loopback address.
//!
//! WebKitGTK's GStreamer player refuses to stream from app-defined schemes such as `asset:`
//! and `clipdeck:` ("Requested protocol ... allowed: no"), so every video failed with a
//! FormatError and showed 0:00 / 0:00. It plays plain `http://127.0.0.1` addresses, with
//! Range requests. The address carries a random token, so no other web page or program can
//! guess it, and a file is served only when the app already allowed it for playback
//! (the same list the `asset:` protocol uses).
//!
//! Windows and Mac keep their schemes; there `base` answers with nothing.
use super::*;
use tauri::AppHandle;

/// The address the web view should use, or nothing where the schemes work.
#[tauri::command]
pub fn media_base(app: AppHandle) -> Result<String, String> {
    base(&app).map_err(|e| format!("{e:#}"))
}

#[cfg(target_os = "linux")]
pub use server::base;
#[cfg(not(target_os = "linux"))]
pub fn base(_app: &AppHandle) -> Result<String> {
    Ok(String::new())
}

#[cfg(target_os = "linux")]
mod server {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
        net::{TcpListener, TcpStream},
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tauri::http;

    static BASE: Mutex<Option<String>> = Mutex::new(None);

    type Allowed = Arc<dyn Fn(&Path) -> bool + Send + Sync>;
    type Remote = Arc<dyn Fn(http::Request<Vec<u8>>) -> http::Response<Vec<u8>> + Send + Sync>;

    /// Starts the server on first use. Answers `http://127.0.0.1:<port>/<token>`.
    pub fn base(app: &AppHandle) -> Result<String> {
        let mut base = BASE.lock().unwrap();
        if let Some(address) = base.as_ref() {
            return Ok(address.clone());
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).context("No local media port")?;
        let port = listener.local_addr()?.port();
        let token = token()?;
        let scope = app.clone();
        let remote = app.clone();
        spawn(
            listener,
            token.clone(),
            Arc::new(move |path| scope.asset_protocol_scope().is_allowed(path)),
            Arc::new(move |request| remote::media_response(&remote, request)),
        );
        let address = format!("http://127.0.0.1:{port}/{token}");
        *base = Some(address.clone());
        Ok(address)
    }

    fn token() -> Result<String> {
        let mut bytes = [0u8; 16];
        fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .context("No random numbers for the media address")?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn spawn(listener: TcpListener, token: String, allowed: Allowed, remote: Remote) {
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (token, allowed, remote) = (token.clone(), allowed.clone(), remote.clone());
                thread::spawn(move || {
                    let _ = handle(stream, &token, &*allowed, &*remote);
                });
            }
        });
    }

    fn handle(
        stream: TcpStream,
        token: &str,
        allowed: &(dyn Fn(&Path) -> bool + Send + Sync),
        remote: &(dyn Fn(http::Request<Vec<u8>>) -> http::Response<Vec<u8>> + Send + Sync),
    ) -> std::io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(15)))?;
        stream.set_write_timeout(Some(Duration::from_secs(60)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut parts = line.split_whitespace();
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let mut range = None;
        for _ in 0..100 {
            let mut header = String::new();
            reader.read_line(&mut header)?;
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("range") {
                    range = Some(value.trim().to_owned());
                }
            }
        }
        let mut out = stream;
        let head = method == "HEAD";
        if method != "GET" && !head {
            return reply(&mut out, 405, &[], &[], false);
        }
        let target = target.split('?').next().unwrap_or("");
        let Some(rest) = target
            .strip_prefix('/')
            .and_then(|t| t.strip_prefix(token))
            .and_then(|t| t.strip_prefix('/'))
        else {
            return reply(&mut out, 404, &[], &[], false);
        };
        if let Some(path) = rest.strip_prefix("file/") {
            let path = PathBuf::from(format!("/{}", decode(path)));
            let permitted = path.is_absolute()
                && path
                    .components()
                    .all(|c| c != std::path::Component::ParentDir)
                && allowed(&path);
            if !permitted {
                return reply(&mut out, 404, &[], &[], false);
            }
            return file(&mut out, &path, range.as_deref(), head);
        }
        // `clip/<id>.<ext>` and `track/<number>.m4a`: a clip on another computer.
        let mut request = http::Request::builder().uri(format!("/{rest}"));
        if let Some(range) = &range {
            request = request.header("range", range.as_str());
        }
        let Ok(request) = request.body(Vec::new()) else {
            return reply(&mut out, 400, &[], &[], false);
        };
        let response = remote(request);
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_owned())))
            .collect();
        reply(
            &mut out,
            response.status().as_u16(),
            &headers,
            response.body(),
            head,
        )
    }

    fn file(
        out: &mut TcpStream,
        path: &Path,
        range: Option<&str>,
        head: bool,
    ) -> std::io::Result<()> {
        let Ok(mut file) = fs::File::open(path) else {
            return reply(out, 404, &[], &[], false);
        };
        let total = file.metadata()?.len();
        let kind = ("Content-Type".to_owned(), content_type(path).to_owned());
        let ranges = ("Accept-Ranges".to_owned(), "bytes".to_owned());
        let (status, start, len, mut headers) = match range {
            None => (200, 0, total, vec![]),
            Some(text) => match byte_range(text, total) {
                Some((start, end)) => (
                    206,
                    start,
                    end - start + 1,
                    vec![(
                        "Content-Range".to_owned(),
                        format!("bytes {start}-{end}/{total}"),
                    )],
                ),
                None => {
                    let unsatisfied = ("Content-Range".to_owned(), format!("bytes */{total}"));
                    return reply(out, 416, &[unsatisfied], &[], false);
                }
            },
        };
        headers.extend([kind, ranges, ("Content-Length".to_owned(), len.to_string())]);
        write_head(out, status, &headers)?;
        if head {
            return Ok(());
        }
        file.seek(SeekFrom::Start(start))?;
        std::io::copy(&mut file.take(len), out)?;
        Ok(())
    }

    fn reply(
        out: &mut TcpStream,
        status: u16,
        headers: &[(String, String)],
        body: &[u8],
        head: bool,
    ) -> std::io::Result<()> {
        let mut all: Vec<(String, String)> = headers
            .iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case("content-length"))
            .cloned()
            .collect();
        all.push(("Content-Length".to_owned(), body.len().to_string()));
        write_head(out, status, &all)?;
        if !head {
            out.write_all(body)?;
        }
        Ok(())
    }

    fn write_head(
        out: &mut TcpStream,
        status: u16,
        headers: &[(String, String)],
    ) -> std::io::Result<()> {
        let reason = http::StatusCode::from_u16(status)
            .ok()
            .and_then(|s| s.canonical_reason())
            .unwrap_or("");
        let mut text = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str("\r\n");
        out.write_all(text.as_bytes())
    }

    /// `bytes=a-b`, `bytes=a-` and `bytes=-n` against a file of `total` bytes: the first and
    /// last byte, or nothing when the range lies outside the file.
    fn byte_range(text: &str, total: u64) -> Option<(u64, u64)> {
        let (start, end) = text.strip_prefix("bytes=")?.split_once('-')?;
        if total == 0 || end.contains(',') {
            return None;
        }
        let (start, end) = match (start.trim(), end.trim()) {
            ("", n) => (total.saturating_sub(n.parse().ok()?), total - 1),
            (a, "") => (a.parse().ok()?, total - 1),
            (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(total - 1)),
        };
        (start <= end && start < total).then_some((start, end))
    }

    /// Undoes `%XX` escapes; anything malformed stays as written.
    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            let escaped = (bytes[at] == b'%' && at + 2 < bytes.len())
                .then(|| u8::from_str_radix(text.get(at + 1..at + 3)?, 16).ok())
                .flatten();
            match escaped {
                Some(byte) => {
                    out.push(byte);
                    at += 3;
                }
                None => {
                    out.push(bytes[at]);
                    at += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn content_type(path: &Path) -> &'static str {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase()
            .as_str()
        {
            "mkv" => "video/x-matroska",
            "webm" => "video/webm",
            "mov" => "video/quicktime",
            "avi" => "video/x-msvideo",
            "ts" => "video/mp2t",
            "m4a" => "audio/mp4",
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "ogg" | "opus" => "audio/ogg",
            "flac" => "audio/flac",
            _ => "video/mp4",
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn get(port: u16, target: &str, range: Option<&str>) -> (String, Vec<u8>) {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let range = range.map_or(String::new(), |r| format!("Range: {r}\r\n"));
            write!(stream, "GET {target} HTTP/1.1\r\nHost: x\r\n{range}\r\n").unwrap();
            let mut raw = Vec::new();
            stream.read_to_end(&mut raw).unwrap();
            let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            (
                String::from_utf8_lossy(&raw[..split]).into_owned(),
                raw[split + 4..].to_vec(),
            )
        }

        #[test]
        fn ranges_and_escapes() {
            assert_eq!(byte_range("bytes=0-", 10), Some((0, 9)));
            assert_eq!(byte_range("bytes=2-4", 10), Some((2, 4)));
            assert_eq!(byte_range("bytes=5-99", 10), Some((5, 9)));
            assert_eq!(byte_range("bytes=-3", 10), Some((7, 9)));
            assert_eq!(byte_range("bytes=10-", 10), None);
            assert_eq!(byte_range("bytes=4-2", 10), None);
            assert_eq!(byte_range("bytes=0-1,4-5", 10), None);
            assert_eq!(byte_range("bytes=0-", 0), None);
            assert_eq!(decode("a%20b%2Fc%E2%9C%93"), "a b/c✓");
            assert_eq!(decode("100%"), "100%");
            assert_eq!(decode("%zz%4"), "%zz%4");
        }

        #[test]
        fn serves_only_allowed_files_with_ranges() {
            let dir = tempfile::tempdir().unwrap();
            let ok = dir.path().join("a clip.mp4");
            fs::write(&ok, b"0123456789").unwrap();
            let secret = dir.path().join("secret.txt");
            fs::write(&secret, b"no").unwrap();
            let allowed_path = ok.clone();
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            spawn(
                listener,
                "tok".into(),
                Arc::new(move |p| p == allowed_path),
                Arc::new(|request| {
                    let body = request.uri().path().as_bytes().to_vec();
                    http::Response::builder()
                        .status(206)
                        .header("Content-Range", "bytes 0-0/1")
                        .body(body)
                        .unwrap()
                }),
            );
            let base = format!("/tok/file{}", ok.to_str().unwrap().replace(' ', "%20"));
            let (head, body) = get(port, &base, None);
            assert!(head.starts_with("HTTP/1.1 200"), "{head}");
            assert!(head.contains("Accept-Ranges: bytes") && head.contains("video/mp4"));
            assert_eq!(body, b"0123456789");
            let (head, body) = get(port, &base, Some("bytes=3-5"));
            assert!(head.starts_with("HTTP/1.1 206"), "{head}");
            assert!(head.contains("Content-Range: bytes 3-5/10"));
            assert_eq!(body, b"345");
            let (head, _) = get(port, &base, Some("bytes=50-"));
            assert!(head.starts_with("HTTP/1.1 416"), "{head}");
            // A file that was never allowed, a wrong token and a way out of the folder.
            let other = format!("/tok/file{}", secret.to_str().unwrap());
            assert!(get(port, &other, None).0.starts_with("HTTP/1.1 404"));
            assert!(get(port, &base.replace("tok", "bad"), None)
                .0
                .starts_with("HTTP/1.1 404"));
            let up = format!("/tok/file{}/../secret.txt", ok.to_str().unwrap());
            assert!(get(port, &up, None).0.starts_with("HTTP/1.1 404"));
            // Clips on another computer go to the other handler.
            let (head, body) = get(port, "/tok/clip/7.mp4", Some("bytes=0-"));
            assert!(head.starts_with("HTTP/1.1 206"), "{head}");
            assert_eq!(body, b"/clip/7.mp4");
        }
    }
}
