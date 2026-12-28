use crate::{batch::Queue, config::Config, upload};
use anyhow::{Context, Result, ensure};
use reqwest::{Client, Url, header, redirect};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;

const MAX_COUNT: usize = 16;
const MAX_FILE: u64 = 128 << 20;
const MAX_TOTAL: u64 = 256 << 20;

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum ClipboardUrl {
    #[default]
    Text,
    Contents,
    Shorten,
    Share,
}
impl ClipboardUrl {
    pub const ALL: [Self; 4] = [Self::Text, Self::Contents, Self::Shorten, Self::Share];
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => tr!("As text", "Как текст"),
            Self::Contents => tr!("Download", "Скачать"),
            Self::Shorten => tr!("Shorten", "Сократить"),
            Self::Share => tr!("Format", "Оформить"),
        }
    }
    pub fn import(v: &serde_json::Value) -> Option<Self> {
        let flags = [
            ("ClipboardUploadURLContents", Self::Contents),
            ("ClipboardUploadShortenURL", Self::Shorten),
            ("ClipboardUploadShareURL", Self::Share),
        ];
        let mut mode = None;
        for (key, action) in flags {
            if let Some(on) = v[key].as_bool() {
                if on {
                    return Some(action);
                }
                mode = Some(Self::Text)
            }
        }
        mode
    }
}

pub fn parse(value: &str) -> Result<Vec<Url>> {
    ensure!(
        value.len() <= MAX_COUNT * 8194,
        tr!("URL list is too large", "Список ссылок слишком большой")
    );
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for (i, line) in value.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let number = i + 1;
        let bad = tr_format!(
            "Line {number} · enter an HTTP or HTTPS address without credentials",
            "Строка {number} · нужен адрес HTTP или HTTPS без логина и пароля"
        );
        ensure!(
            !line.contains('\\')
                && line.split_once("://").is_some_and(|(scheme, tail)| {
                    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
                        && !tail.starts_with('/')
                        && !tail
                            .split(['/', '?', '#'])
                            .next()
                            .unwrap_or("")
                            .contains('@')
                }),
            bad.clone()
        );
        upload::check_url(line).context(bad.clone())?;
        ensure!(
            !crate::hosted::PasteHost::private_link(line),
            tr_format!(
                "Line {number} · downloading can consume a one-time link",
                "Строка {number} · скачивание может погасить одноразовую ссылку"
            )
        );
        let mut url = Url::parse(line).map_err(|_| anyhow::Error::msg(bad))?;
        url.set_fragment(None);
        if seen.insert(url.clone()) {
            ensure!(
                list.len() < MAX_COUNT,
                tr!("Enter up to 16 URLs", "Укажите не больше 16 ссылок")
            );
            list.push(url);
        }
    }
    ensure!(
        !list.is_empty(),
        tr!(
            "Paste one URL per line",
            "Вставьте по одной ссылке на строку"
        )
    );
    Ok(list)
}

// Use an opaque local name. Signed paths and server-supplied filenames can contain secrets.
fn suffix(content_type: &str, url: &Url) -> &'static str {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "image/avif" => ".avif",
        "image/bmp" => ".bmp",
        "image/tiff" => ".tiff",
        "text/plain" => ".txt",
        "text/markdown" => ".md",
        "text/csv" => ".csv",
        "application/pdf" => ".pdf",
        "application/json" => ".json",
        "application/zip" => ".zip",
        "video/mp4" => ".mp4",
        "video/webm" => ".webm",
        "audio/mpeg" => ".mp3",
        "" | "application/octet-stream" => {
            let last = url
                .path()
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            [
                ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".tiff", ".avif", ".mp4", ".mp3",
                ".webm", ".txt", ".md", ".csv", ".zip", ".pdf", ".json",
            ]
            .into_iter()
            .find(|s| last.ends_with(s))
            .unwrap_or(".bin")
        }
        _ => ".bin",
    }
}
pub struct Download {
    pub file: tempfile::TempPath,
    pub origin: String,
}
#[derive(Clone, Default)]
pub struct Progress {
    pub index: usize,
    pub count: usize,
    pub origin: String,
    pub bytes: u64,
    pub total: Option<u64>,
}
pub type Cancel = Arc<AtomicBool>;

fn client() -> Result<Client> {
    Client::builder()
        .redirect(redirect::Policy::none())
        .referer(false)
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120))
        .user_agent("RustX")
        .build()
        .context(tr!(
            "Cannot start HTTP client",
            "Не удалось запустить HTTP-клиент"
        ))
}

async fn fetch(
    client: &Client,
    mut url: Url,
    limit: u64,
    progress: &mut Progress,
    tx: &watch::Sender<Progress>,
    stop: &AtomicBool,
) -> Result<Download> {
    let mut hops = 0;
    let mut resp = loop {
        ensure!(!stop.load(Ordering::Relaxed), "cancelled");
        let res = client.get(url.clone()).send().await.map_err(|_| {
            anyhow::anyhow!(tr!(
                "Connection failed or timed out",
                "Ошибка подключения или таймаут"
            ))
        })?;
        if !matches!(res.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            break res;
        }
        hops += 1;
        ensure!(
            hops <= 5,
            tr!("Too many redirects", "Слишком много перенаправлений")
        );
        let next = res
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| url.join(s).ok())
            .context(tr!("Invalid redirect", "Некорректное перенаправление"))?;
        ensure!(
            next.origin() == url.origin() && upload::check_url(next.as_str()).is_ok(),
            tr!(
                "Redirect to another origin · paste the final URL",
                "Другой адрес назначения · вставьте конечную ссылку"
            )
        );
        url = next;
    };
    let code = resp.status().as_u16();
    ensure!(code == 200, "HTTP {code}");
    let mime = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    ensure!(
        !mime.to_ascii_lowercase().starts_with("text/html"),
        tr!(
            "Web page returned · use a direct file URL",
            "Получена веб-страница · нужна прямая ссылка на файл"
        )
    );
    let too_large = tr!(
        "Download limit exceeded · 128 MiB per file, 256 MiB total",
        "Превышен лимит · 128 МиБ на файл, 256 МиБ всего"
    );
    progress.total = resp.content_length();
    ensure!(progress.total.is_none_or(|n| n <= limit), too_large);
    let mut file = tempfile::Builder::new()
        .prefix("RustX-")
        .suffix(suffix(mime, &url))
        .rand_bytes(12)
        .tempfile()?;
    let mut tick = Instant::now();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!(tr!("Download interrupted", "Скачивание прервано")))?
    {
        ensure!(!stop.load(Ordering::Relaxed), "cancelled");
        let first_chunk = progress.bytes == 0;
        let size = progress.bytes + chunk.len() as u64;
        ensure!(size <= limit, too_large);
        file.write_all(&chunk)?;
        progress.bytes = size;
        if first_chunk || tick.elapsed() >= Duration::from_millis(125) {
            tx.send_replace(progress.clone());
            tick = Instant::now();
        }
    }
    ensure!(
        progress.bytes > 0 && progress.total.is_none_or(|n| n == progress.bytes),
        tr!("Empty or incomplete file", "Пустой или неполный файл")
    );
    Ok(Download {
        file: file.into_temp_path(),
        origin: progress.origin.clone(),
    })
}

async fn collect(
    urls: Vec<Url>,
    tx: watch::Sender<Progress>,
    stop: &AtomicBool,
) -> Result<Vec<Download>> {
    let client = client()?;
    let mut files = Vec::new();
    let mut remaining = MAX_TOTAL;
    let count = urls.len();
    for (i, url) in urls.into_iter().enumerate() {
        let index = i + 1;
        let mut progress = Progress {
            index,
            count,
            origin: url.origin().ascii_serialization(),
            ..Default::default()
        };
        tx.send_replace(progress.clone());
        let origin = progress.origin.clone();
        let file = {
            let download = fetch(
                &client,
                url,
                remaining.min(MAX_FILE),
                &mut progress,
                &tx,
                stop,
            );
            let mut download = std::pin::pin!(download);
            loop {
                ensure!(!stop.load(Ordering::Relaxed), "cancelled");
                if let Ok(result) =
                    tokio::time::timeout(Duration::from_millis(125), download.as_mut()).await
                {
                    ensure!(!stop.load(Ordering::Relaxed), "cancelled");
                    break result.map_err(|e| anyhow::anyhow!("{index} · {origin} · {e}"))?;
                }
            }
        };
        remaining -= progress.bytes;
        files.push(file);
    }
    Ok(files)
}

pub fn run(
    plan: Arc<Config>,
    urls: Vec<Url>,
    tx: watch::Sender<Progress>,
    stop: Cancel,
) -> Result<Queue> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = rt.block_on(collect(urls, tx, &stop));
    rt.shutdown_background();
    Queue::downloaded(plan, result?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    fn mock(responses: Vec<(&'static str, &'static str)>) -> (String, thread::JoinHandle<()>) {
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        let task = thread::spawn(move || {
            for (path, response) in responses {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut lines = BufReader::new(&stream).lines();
                assert_eq!(
                    lines.next().unwrap().unwrap(),
                    format!("GET {path} HTTP/1.1")
                );
                for line in lines
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                {
                    let name = line.to_ascii_lowercase();
                    assert!(
                        !name.starts_with("authorization:")
                            && !name.starts_with("cookie:")
                            && !name.starts_with("referer:")
                    );
                }
                write!(stream, "HTTP/1.1 {response}").unwrap();
            }
        });
        (origin, task)
    }

    #[test]
    fn http_links_only_and_ordered_deduplication() {
        let urls = parse(
            "https://a.invalid/x?q=yes#secret\r\nhttps://a.invalid/x?q=yes\n\nhttp://b.invalid/p",
        )
        .unwrap();
        assert_eq!(urls.len(), 2);
        assert_eq!(urls[0].as_str(), "https://a.invalid/x?q=yes");
        for s in [
            "",
            "file:///D:/test",
            "https:/example.org",
            "https:///example.org",
            "https://u:p@example.org",
            "https://user@example.org/a",
            "http://x/a b",
            "https://a/\\x",
            "http://example.org/\0",
            "https://ok.test\nbad",
            "https://ok.test\r\nhttps://eu.onetimesecret.com/secret/sample",
        ] {
            assert!(parse(s).is_err());
        }
        let many = (0..17)
            .map(|i| format!("https://example.org/{i}\n"))
            .collect::<String>();
        assert!(parse(&many).is_err());
        let url = Url::parse("https://a.invalid/private.exe").unwrap();
        assert_eq!(suffix("application/octet-stream", &url), ".bin");
    }

    #[test]
    fn downloads_use_distinct_routes_without_leaking_paths_and_clean_up() {
        let (origin, task) = mock(vec![
            (
                "/first?k=secret",
                "302 Found\r\nLocation: /private-name\r\nSet-Cookie: test=private\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            ),
            (
                "/private-name",
                "200 OK\r\nContent-Type: image/png\r\nContent-Disposition: attachment; filename=private.exe\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nab\r\n3\r\ncde\r\n0\r\n\r\n",
            ),
            (
                "/second",
                "200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbody",
            ),
        ]);
        let cfg = Config {
            file: None,
            image: Some(0),
            text: Some(1),
            profiles: vec![
                Profile(
                    json!({"RequestURL":"https://image.invalid","DestinationType":"ImageUploader"}),
                )
                .into(),
                Profile(
                    json!({"RequestURL":"https://text.invalid","DestinationType":"TextUploader"}),
                )
                .into(),
            ],
            ..Default::default()
        };
        let urls = parse(&format!(
            "{origin}/first?k=secret#fragment\n{origin}/second"
        ))
        .unwrap();
        let q = run(
            Arc::new(cfg),
            urls,
            watch::channel(Progress::default()).0,
            Cancel::default(),
        )
        .unwrap();
        task.join().unwrap();
        assert_eq!(q.items.len(), 2);
        let path = q.items[0].path.clone();
        assert_eq!(path.extension().unwrap(), "png");
        assert!(
            !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains("private")
        );
        assert_eq!(q.items[0].download.as_ref().unwrap().origin, origin);
        assert_eq!(q.items[0].server, Some(0));
        assert_eq!(q.items[1].server, Some(1));
        assert!(q.items[1].as_text(&q.plan));
        assert_eq!(std::fs::read(&path).unwrap(), b"abcde");
        assert!(!q.active);
        drop(q);
        assert!(!path.exists())
    }
    #[test]
    fn reject_unreviewed_redirect_html_and_excess_bytes() {
        let (origin, task) = mock(vec![
            (
                "/jump",
                "302 Found\r\nLocation: http://127.0.0.1:1/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ),
            (
                "/login",
                "200 OK\r\nContent-Type: text/html\r\nContent-Length: 4\r\nConnection: close\r\n\r\noops",
            ),
            (
                "/size",
                "200 OK\r\nContent-Length: 5000000000\r\nConnection: close\r\n\r\n",
            ),
            (
                "/chunked",
                "200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nabcde\r\n0\r\n\r\n",
            ),
        ]);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let c = client().unwrap();
            for path in ["jump", "login", "size", "chunked"] {
                let url = Url::parse(&format!("{origin}/{path}")).unwrap();
                let mut progress = Progress::default();
                let result = fetch(
                    &c,
                    url,
                    4,
                    &mut progress,
                    &watch::channel(Progress::default()).0,
                    &AtomicBool::new(false),
                )
                .await;
                assert!(result.is_err());
                assert!(!result.err().unwrap().to_string().contains("secret"));
                assert_eq!(progress.bytes, 0);
            }
        });
        task.join().unwrap()
    }
    #[test]
    fn cancel_while_waiting_on_a_stalled_body() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = Url::parse(&format!("http://{}/wait", listener.local_addr().unwrap())).unwrap();
        let stop = Cancel::default();
        let marker = stop.clone();
        let (tx, rx) = watch::channel(Progress::default());
        let task = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut input = BufReader::new(&stream).lines();
            assert_eq!(input.next().unwrap().unwrap(), "GET /wait HTTP/1.1");
            while !input.next().unwrap().unwrap().is_empty() {}
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9999\r\n\r\npartial")
                .unwrap();
            // A TCP accept alone does not mean the downloader has started reading the body.
            let deadline = Instant::now() + Duration::from_secs(6);
            while rx.borrow().bytes == 0 && Instant::now() < deadline {
                if rx.has_changed().is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            let received = rx.borrow().bytes;
            marker.store(true, Ordering::Relaxed);
            (stream, received)
        });
        let result = run(Arc::new(Config::default()), vec![url], tx, stop);
        let (_stream, received) = task.join().unwrap();
        assert!((1..=b"partial".len() as u64).contains(&received));
        assert_eq!(result.err().unwrap().to_string(), "cancelled");
    }
}
