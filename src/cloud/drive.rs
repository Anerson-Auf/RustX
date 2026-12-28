use super::*;
use reqwest::{
    StatusCode,
    header::{CONTENT_LENGTH, CONTENT_RANGE, HeaderMap, LOCATION, RANGE},
};
use std::time::{Duration, Instant};

pub(super) const MULTIPART_LIMIT: u64 = 5_000_000;
const CHUNK: usize = 1024 * 1024;
const MAX_STALLS: u32 = 3;

pub(super) fn metadata(p: &Profile, name: &str) -> Result<Value> {
    let mut meta = json!({"name":name});
    let folder = p.field("FolderID");
    if !folder.is_empty() {
        meta["parents"] = json!([id(folder)?]);
    }
    Ok(meta)
}

fn protocol_error() -> &'static str {
    tr!(
        "Invalid Google Drive upload response",
        "Недопустимый ответ Google Drive"
    )
}

fn initiate(client: &Client, p: &Profile, file: &Content) -> Result<RequestBuilder> {
    ensure!(
        !Service::GoogleDrive.missing_access(p),
        tr!("Enter the Google Drive token", "Введите токен Google Drive")
    );
    let url = Service::GoogleDrive
        .endpoint()
        .replace("uploadType=multipart", "uploadType=resumable");
    Ok(client
        .post(url)
        .bearer_auth(p.field("AccessToken"))
        .header("X-Upload-Content-Type", file.mime)
        .header("X-Upload-Content-Length", file.len)
        .header(CONTENT_TYPE, "application/json; charset=UTF-8")
        .json(&metadata(p, &file.name)?))
}

fn session(headers: &HeaderMap) -> Result<Url> {
    let location = headers
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .filter(|s| s.len() <= 8192)
        .context(protocol_error())?;
    let url = Url::parse(location).context(protocol_error())?;
    ensure!(
        url.scheme() == "https"
            && url.host_str() == Some("www.googleapis.com")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.path() == "/upload/drive/v3/files"
            && url
                .query_pairs()
                .any(|(k, v)| k == "upload_id" && !v.is_empty()),
        protocol_error()
    );
    Ok(url)
}

fn confirmed(headers: &HeaderMap) -> Result<u64> {
    let Some(range) = headers.get(RANGE) else {
        return Ok(0);
    };
    range
        .to_str()
        .ok()
        .and_then(|s| s.strip_prefix("bytes=0-"))
        .and_then(|s| s.parse::<u64>().ok())
        .and_then(|last| last.checked_add(1))
        .context(protocol_error())
}

// Keep the unacknowledged suffix in memory. An interrupted chunk can resume
// at any byte boundary even when the input is not seekable.
struct Window {
    offset: u64,
    total: u64,
    data: Vec<u8>,
}
impl Window {
    fn new(total: u64) -> Self {
        Self {
            offset: 0,
            total,
            data: Vec::with_capacity(CHUNK),
        }
    }
    fn end(&self) -> u64 {
        self.offset + self.data.len() as u64
    }
    fn fill(&mut self, reader: &mut dyn Read) -> Result<()> {
        let old = self.data.len();
        let size = (self.total - self.offset).min(CHUNK as u64) as usize;
        self.data.resize(size, 0);
        reader.read_exact(&mut self.data[old..])?;
        Ok(())
    }
    fn advance(&mut self, next: u64) -> Result<bool> {
        ensure!((self.offset..=self.end()).contains(&next), protocol_error());
        let delta = (next - self.offset) as usize;
        self.data.drain(..delta);
        self.offset = next;
        Ok(delta != 0)
    }
    fn put(&self, client: &Client, url: &Url, mime: &str, probe: bool) -> RequestBuilder {
        let req = client.put(url.clone());
        if probe {
            req.header(CONTENT_LENGTH, 0)
                .header(CONTENT_RANGE, format!("bytes */{}", self.total))
        } else {
            req.header(CONTENT_LENGTH, self.data.len())
                .header(CONTENT_TYPE, mime)
                .header(
                    CONTENT_RANGE,
                    format!("bytes {}-{}/{}", self.offset, self.end() - 1, self.total),
                )
                .body(self.data.clone())
        }
    }
}

fn timeout(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .map(|d| d.min(Duration::from_secs(180)))
        .context(tr!(
            "Google Drive upload timed out",
            "Истекло время загрузки в Google Drive"
        ))
}

pub(super) fn send(client: &Client, p: &Profile, mut file: Content) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(1800);
    let response = initiate(client, p, &file)?
        .timeout(timeout(deadline)?)
        .send()
        .map_err(|e| e.without_url())?;
    ensure!(
        response.status() == StatusCode::OK,
        tr_format!(
            "Google Drive upload could not start (HTTP {})",
            "Не удалось начать загрузку Google Drive (HTTP {})",
            response.status()
        )
    );
    let url = session(response.headers())?;
    drop(response);
    let mut window = Window::new(file.len);
    let mut probe = false;
    let mut stalls = 0;
    loop {
        if stalls > 0 {
            ensure!(
                stalls <= MAX_STALLS,
                tr!(
                    "Drive upload interrupted. Check the connection.",
                    "Загрузка прервалась. Проверьте подключение."
                )
            );
            std::thread::sleep(Duration::from_secs(1 << (stalls - 1)));
        }
        if !probe {
            window.fill(file.reader.as_mut())?;
        }
        // The session URL is itself a credential. Never log it or send the
        // account bearer token on PUT. The upload client disables redirects.
        let result = window
            .put(client, &url, file.mime, probe)
            .timeout(timeout(deadline)?)
            .send();
        let response = match result {
            Ok(r) if !r.status().is_server_error() => r,
            _ => {
                probe = true;
                stalls += 1;
                continue;
            }
        };
        match response.status() {
            StatusCode::OK | StatusCode::CREATED => {
                ensure!(window.end() == window.total, protocol_error());
                return json_response(response);
            }
            StatusCode::PERMANENT_REDIRECT => {
                let progress = window.advance(confirmed(response.headers())?)?;
                probe = window.offset == window.total;
                stalls = if progress { 0 } else { stalls + 1 };
            }
            status => anyhow::bail!(tr_format!(
                "Drive upload stopped (HTTP {status}). Check access and retry.",
                "Загрузка остановлена (HTTP {status}). Проверьте доступ и повторите."
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::AUTHORIZATION;

    fn location(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(LOCATION, value.parse().unwrap());
        headers
    }
    const SESSION: &str =
        "https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&upload_id=opaque";

    #[test]
    fn only_fixed_initiation_url_receives_token() {
        let client = Client::new();
        let p = Profile(
            json!({"AccessToken":"demo","FolderID":"abc-123","Endpoint":"https://other.invalid"}),
        );
        let mut file = Content::new(Source::Text("sample", Some("тест.txt"))).unwrap();
        file.len = MULTIPART_LIMIT + 1;
        let req = initiate(&client, &p, &file).unwrap().build().unwrap();
        assert_eq!(req.url().host_str(), Some("www.googleapis.com"));
        assert!(
            req.url()
                .query_pairs()
                .any(|(k, v)| k == "uploadType" && v == "resumable")
        );
        assert_eq!(req.headers()[AUTHORIZATION], "Bearer demo");
        assert_eq!(req.headers()["x-upload-content-length"], "5000001");
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body, json!({"name":"тест.txt","parents":["abc-123"]}));
        let url = session(&location(SESSION)).unwrap();
        let mut window = Window::new(6);
        window.fill(file.reader.as_mut()).unwrap();
        for probe in [true, false] {
            let put = window.put(&client, &url, file.mime, probe).build().unwrap();
            assert!(!put.headers().contains_key(AUTHORIZATION));
            assert_eq!(
                put.headers()[CONTENT_RANGE],
                if probe { "bytes */6" } else { "bytes 0-5/6" }
            );
            assert_eq!(put.headers()[CONTENT_LENGTH], if probe { "0" } else { "6" });
            if !probe {
                assert_eq!(put.body().unwrap().as_bytes().unwrap(), b"sample");
            }
        }
    }

    #[test]
    fn refuses_unsafe_or_incomplete_sessions() {
        for bad in [
            SESSION.replace("https:", "http:"),
            SESSION.replace("www.", "user@www."),
            SESSION.replace(".com/", ".com.other.invalid/"),
            SESSION.replace(".com/", ".com:8443/"),
            SESSION.replace("/drive/", "/other/"),
            SESSION.replace("upload_id", "token"),
            format!("{SESSION}#fragment"),
        ] {
            assert!(session(&location(&bad)).is_err());
        }
        assert!(session(&HeaderMap::new()).is_err());
    }

    #[test]
    fn reconstructs_nonseekable_source_after_partial_acceptance() {
        let data: Vec<u8> = (0..251u8).cycle().take(CHUNK * 2 + 37).collect();
        let mut reader = &data[..];
        let mut window = Window::new(data.len() as u64);
        window.fill(&mut reader).unwrap();
        assert_eq!(window.data.len(), CHUNK);
        let mut headers = HeaderMap::new();
        assert_eq!(confirmed(&headers).unwrap(), 0);
        headers.insert(RANGE, "bytes=0-42".parse().unwrap());
        assert!(window.advance(confirmed(&headers).unwrap()).unwrap());
        window.fill(&mut reader).unwrap();
        assert_eq!(window.data, &data[43..43 + CHUNK]);
        assert!(window.advance(window.end()).unwrap());
        window.fill(&mut reader).unwrap();
        assert_eq!(window.data, &data[43 + CHUNK..]);
        assert_eq!(window.end(), window.total);
        assert!(reader.is_empty());
    }
    #[test]
    fn never_skips_unsent_bytes_or_rewinds() {
        let mut w = Window::new(9);
        assert!(w.fill(&mut &b"short"[..]).is_err());
        let mut w = Window::new(9);
        w.fill(&mut &b"123456789"[..]).unwrap();
        assert!(w.advance(10).is_err());
        assert!(w.advance(3).unwrap());
        assert!(!w.advance(3).unwrap());
        assert!(w.advance(2).is_err());
        for v in ["bytes=1-2", "bytes=0-18446744073709551615", "broken"] {
            let mut headers = HeaderMap::new();
            headers.insert(RANGE, v.parse().unwrap());
            assert!(confirmed(&headers).is_err());
        }
    }
}
