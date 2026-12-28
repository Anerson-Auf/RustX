mod expressions;
mod json_path;
mod xml;
use crate::config::Profile;
use anyhow::{Context, Result, bail, ensure};
use expressions::Format;
use reqwest::{
    Method, Url,
    blocking::{Client, multipart},
    redirect::Policy,
};
use std::{io::Read, path::Path, time::Duration};

#[derive(Clone, Copy)]
pub enum Source<'a> {
    File(&'a Path, Option<&'a str>),
    Text(&'a str, Option<&'a str>),
}
impl<'a> Source<'a> {
    pub fn name(self) -> Result<&'a str> {
        match self {
            Self::File(path, alias) => alias
                .or_else(|| path.file_name()?.to_str())
                .context(tr!("Invalid file name", "Неверное имя файла")),
            Self::Text(_, name) => Ok(name.unwrap_or("text.txt")),
        }
    }
}

struct Reply<'a> {
    text: &'a str,
    headers: &'a reqwest::header::HeaderMap,
    url: &'a str,
}
fn extract(pattern: &str, group: &str, text: &str) -> Result<String> {
    ensure!(
        pattern.len() <= 4096,
        tr!("Regex pattern too long", "Слишком длинное правило Regex")
    );
    let re = regex::RegexBuilder::new(pattern)
        .size_limit(2 << 20)
        .build()
        .map_err(|_| anyhow::anyhow!(tr!("Check regex syntax", "Проверьте синтаксис Regex")))?;
    let caps = re
        .captures(text)
        .context(tr!("Regex found no match", "Regex не нашёл совпадений"))?;
    let capture = match group.parse() {
        Ok(n) => caps.get(n),
        Err(_) => caps.name(group),
    };
    Ok(capture
        .context(tr!("Missing regex group", "Нет такой группы Regex"))?
        .as_str()
        .to_owned())
}
fn link(
    p: &Profile,
    values: &RequestValues<'_>,
    template: &str,
    reply: &Reply<'_>,
) -> Result<String> {
    ensure!(
        template.len() <= 8192,
        tr!("Link template too long", "Слишком длинный шаблон ссылки")
    );
    let url = if template.is_empty() {
        reply.text.trim().to_owned()
    } else {
        expressions::expand(values, Some((p, reply)), template, Format::Link)?
    };
    ensure!(
        url.len() <= 8192 && !url.contains(['{', '}', '\n', '\r']),
        tr!("Server returned no link", "Сервер не вернул ссылку")
    );
    let parsed = Url::parse(&url).context(tr!(
        "Check the URL template in your profile",
        "Проверьте шаблон URL профиля"
    ))?;
    ensure!(
        matches!(parsed.scheme(), "http" | "https")
            && parsed.host().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none(),
        tr!("Expected a web link", "Ожидалась веб-ссылка")
    );
    Ok(url)
}

const LIMIT: usize = 8 << 20;
struct RequestValues<'a> {
    name: &'a str,
    input: &'a str,
    remaining: usize,
    now: chrono::DateTime<chrono::Local>,
    session: &'a Session,
}
impl RequestValues<'_> {
    fn substitute(&mut self, template: &str) -> Result<String> {
        let out = expressions::expand(self, None, template, Format::Plain)?;
        self.remaining -= out.len();
        Ok(out)
    }
    fn params(&mut self, p: &Profile, key: &str) -> Result<Vec<(String, String)>> {
        p.0[key]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| {
                Ok((
                    k.clone(),
                    self.substitute(
                        v.as_str()
                            .context(tr!("Expected text value", "Ожидалось текстовое значение"))?,
                    )?,
                ))
            })
            .collect()
    }
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Related {
    pub remote: Option<String>,
    pub short: Option<String>,
    pub thumbnail: Option<String>,
    pub deletion: Option<String>,
}
pub struct Uploaded {
    pub url: String,
    pub related: Related,
}
#[derive(Debug)]
pub struct MissingLink(String);
impl std::fmt::Display for MissingLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for MissingLink {}

/// Only wrap response processing once the provider has accepted the upload.
/// A missing link is not permission to send another copy on queue retry.
pub(crate) fn after_upload<T>(read: impl FnOnce() -> Result<T>) -> Result<T> {
    read().map_err(|_| {
        let message = tr!(
            "No usable link was returned. Check the destination before resending.",
            "Ссылка недоступна. Перед повторной отправкой проверьте результат на сервере."
        );
        MissingLink(message.to_owned()).into()
    })
}
fn links(p: &Profile, values: &RequestValues<'_>, reply: &Reply<'_>) -> Result<Uploaded> {
    let optional = |key: &str| {
        let template = p.field(key);
        if template.is_empty() {
            None
        } else {
            link(p, values, template, reply).ok()
        }
    };
    Ok(Uploaded {
        url: link(p, values, p.field("URL"), reply)?,
        related: Related {
            remote: None,
            short: None,
            thumbnail: optional("ThumbnailURL"),
            deletion: optional("DeletionURL"),
        },
    })
}
fn interpret(
    p: &Profile,
    values: &RequestValues<'_>,
    reply: &Reply<'_>,
    status: reqwest::StatusCode,
) -> Result<Uploaded> {
    let result = if status.is_success() {
        links(p, values, reply)
    } else {
        Err(anyhow::anyhow!(tr_format!(
            "Server returned {}",
            "Сервер ответил {}",
            status
        )))
    };
    result.map_err(|error| {
        let template = p.field("ErrorMessage");
        if !template.is_empty()
            && template.len() <= 8192
            && let Ok(message) =
                expressions::expand(values, Some((p, reply)), template, Format::Error)
        {
            let clean: String = message
                .trim()
                .chars()
                .filter(|c| {
                    !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
                .take(240)
                .collect();
            if !clean.is_empty() {
                return anyhow::anyhow!(tr_format!("Server · {clean}", "Сервер · {clean}"));
            }
        }
        error
    })
}

pub fn preview(p: &Profile, sample: &str) -> Result<Uploaded> {
    ensure!(
        p.0.get("RequestURL").is_some(),
        tr!(
            "Choose a custom HTTP uploader",
            "Выберите пользовательский HTTP-загрузчик"
        )
    );
    ensure!(
        sample.len() <= 1_048_576,
        tr!("Response exceeds 1 MB", "Ответ сервера больше 1 МБ")
    );
    let mut headers = reqwest::header::HeaderMap::new();
    let mut status = reqwest::StatusCode::OK;
    let mut text = sample;
    if sample.starts_with("HTTP/") {
        let invalid = tr!(
            "Check the HTTP status and headers",
            "Проверьте код HTTP и заголовки"
        );
        let (head, body) = sample
            .split_once("\r\n\r\n")
            .or_else(|| sample.split_once("\n\n"))
            .context(invalid)?;
        let mut lines = head.lines();
        status = lines
            .next()
            .and_then(|line| line.split_ascii_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .context(invalid)?;
        for (i, line) in lines.enumerate() {
            ensure!(i < 128, invalid);
            let (key, value) = line.split_once(':').context(invalid)?;
            let key =
                reqwest::header::HeaderName::from_bytes(key.trim().as_bytes()).context(invalid)?;
            headers.append(key, value.trim().parse().context(invalid)?);
        }
        text = body;
    }
    let values = RequestValues {
        name: "sample.png",
        input: "sample",
        remaining: LIMIT,
        now: chrono::Local::now(),
        session: &Session::default(),
    };
    let origin = p.endpoint()?.origin().ascii_serialization();
    interpret(
        p,
        &values,
        &Reply {
            text,
            headers: &headers,
            url: &origin,
        },
        status,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    Input,
    Select,
    Output,
}
pub struct Question {
    pub args: Vec<String>,
    pub dialog: Dialog,
    pub after_send: bool,
    pub reply: std::sync::mpsc::SyncSender<String>,
}

#[derive(Default)]
pub struct Session {
    pub questions: Option<async_channel::Sender<Question>>,
}

impl Session {
    fn ask(&self, dialog: Dialog, args: Vec<String>, after_send: bool) -> Result<String> {
        let output = dialog == Dialog::Output;
        ensure!(
            args.iter()
                .all(|arg| arg.len() <= if output { 65536 } else { 4096 }),
            tr!(
                "Uploader dialog text is too long",
                "Текст диалога загрузчика слишком длинный"
            )
        );
        let questions = self.questions.as_ref().context(tr!(
            "A value is needed during upload",
            "При отправке нужно ввести значение"
        ))?;
        let (reply, rx) = std::sync::mpsc::sync_channel(1);
        let cancelled = if after_send {
            tr!(
                "Sent, link selection cancelled",
                "Файл отправлен, выбор ссылки отменён"
            )
        } else {
            tr!("Upload cancelled", "Отправка отменена")
        };
        questions
            .try_send(Question {
                args,
                dialog,
                after_send,
                reply,
            })
            .map_err(|_| anyhow::anyhow!(cancelled))?;
        let answer = rx
            .recv_timeout(Duration::from_secs(300))
            .context(cancelled)?;
        ensure!(
            answer.len() <= 4096,
            tr!("Prompt value exceeds 4 KB", "Значение диалога больше 4 КБ")
        );
        if output {
            Ok(String::new())
        } else {
            Ok(answer)
        }
    }
    pub fn send(&self, p: &Profile, source: Source<'_>) -> Result<Uploaded> {
        ensure!(
            !p.links_only(),
            tr!("Choose an upload server", "Выберите сервер для загрузки")
        );
        if matches!(source, Source::Text(..)) {
            ensure!(
                p.supports("text"),
                tr!("Choose a text server", "Выберите сервер для текста")
            );
        }
        let mut uploaded = request(p, source, self, Purpose::Upload)?;
        let (Source::File(_, alias) | Source::Text(_, alias)) = source;
        uploaded.related.remote = alias.map(str::to_owned);
        Ok(uploaded)
    }
    pub fn shorten(&self, p: &Profile, input: &str) -> Result<String> {
        check_url(input)?;
        ensure!(
            !crate::hosted::PasteHost::private_link(input),
            tr!(
                "Copy this private link directly",
                "Скопируйте закрытую ссылку напрямую"
            )
        );
        ensure!(
            p.shortens_urls(),
            tr!(
                "Choose a URL shortener",
                "Выберите сервис сокращения ссылок"
            )
        );
        if let Some(service) = crate::shorteners::Shortener::of(p) {
            return service.send(p, input);
        }
        Ok(request(p, Source::Text(input, None), self, Purpose::Shorten)?.url)
    }
    pub fn share(&self, p: &Profile, input: &str) -> Result<()> {
        check_url(input)?;
        ensure!(
            !crate::hosted::PasteHost::private_link(input),
            tr!(
                "Copy this private link directly",
                "Скопируйте закрытую ссылку напрямую"
            )
        );
        ensure!(
            p.shares_urls(),
            tr!(
                "Choose a URL sharing profile",
                "Выберите профиль отправки URL"
            )
        );
        if crate::cloud::Service::of(p) == Some(crate::cloud::Service::Pushbullet) {
            return crate::cloud::pushbullet::share(p, input);
        }
        request(p, Source::Text(input, Some("")), self, Purpose::Share)?;
        Ok(())
    }
}
#[cfg(test)]
pub fn send(p: &Profile, source: Source<'_>) -> Result<Uploaded> {
    Session::default().send(p, source)
}
#[cfg(test)]
fn shorten(p: &Profile, input: &str) -> Result<String> {
    Session::default().shorten(p, input)
}
pub fn check_url(input: &str) -> Result<()> {
    let error = tr!(
        "Copy a single HTTP or HTTPS URL without credentials",
        "Скопируйте одну ссылку HTTP или HTTPS без логина и пароля"
    );
    ensure!(
        input.len() <= 8192
            && !input.contains(char::is_whitespace)
            && !input.contains(char::is_control),
        error
    );
    let url = Url::parse(input).context(error)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none(),
        error
    );
    Ok(())
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Upload,
    Shorten,
    Share,
}
fn request(
    p: &Profile,
    source: Source<'_>,
    session: &Session,
    purpose: Purpose,
) -> Result<Uploaded> {
    if let Some(kind) = crate::storage::Storage::from(p)? {
        return Ok(Uploaded {
            url: crate::storage::send(kind, p, source)?,
            related: Related::default(),
        });
    }
    let client = Client::builder()
        .user_agent("RustX")
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .build()?;
    if let Some(provider) = crate::hosted::Hosted::of(p) {
        return provider.send(&client, p, source);
    }
    if let Some(service) = crate::cloud::Service::of(p) {
        return service.send(&client, p, source);
    }
    let method = match p.field("RequestMethod").to_ascii_uppercase().as_str() {
        "POST" | "" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "GET" => Method::GET,
        _ => bail!(tr!(
            "Unsupported request method",
            "Метод профиля не поддерживается"
        )),
    };
    let (name, input) = match source {
        Source::File(..) => (source.name()?, ""),
        Source::Text(s, _) => (source.name()?, s),
    };
    ensure!(
        input.len() <= LIMIT,
        tr!("Text exceeds 8 MB", "Текст больше 8 МБ")
    );
    let attachment =
        purpose == Purpose::Upload && p.text_attachment() && matches!(source, Source::Text(..));
    let mut values = RequestValues {
        name,
        input: if attachment { "" } else { input },
        remaining: LIMIT,
        now: chrono::Local::now(),
        session,
    };
    let origin = p.endpoint()?.origin();
    let expanded = expressions::expand(&values, None, p.field("RequestURL"), Format::RequestUrl)?;
    values.remaining -= expanded.len();
    let mut url = Url::parse(&expanded)?;
    ensure!(
        url.origin() == origin && url.username().is_empty() && url.password().is_none(),
        tr!(
            "Substitution changes the server address",
            "Подстановка меняет адрес сервера"
        )
    );
    for (k, v) in values.params(p, "Parameters")? {
        url.query_pairs_mut().append_pair(&k, &v);
    }
    let mut req = client.request(method, url);
    let mut body = p.field("Body").to_ascii_lowercase();
    if purpose != Purpose::Upload && body.is_empty() && p.0.get("Arguments").is_none() {
        body = "none".into();
    }
    let multipart = matches!(body.as_str(), "multipartformdata" | "" | "formdata");
    let mut has_type = false;
    for (k, v) in values.params(p, "Headers")? {
        ensure!(
            !matches!(
                k.to_ascii_lowercase().as_str(),
                "host" | "content-length" | "transfer-encoding"
            ),
            tr!("Invalid profile header", "Недопустимый заголовок профиля")
        );
        if k.eq_ignore_ascii_case("content-type") {
            // The multipart encoder owns the boundary parameter.
            if multipart {
                continue;
            }
            has_type = true;
        }
        req = req.header(k, v);
    }
    if !has_type && matches!(body.as_str(), "json" | "xml") {
        req = req.header(reqwest::header::CONTENT_TYPE, format!("application/{body}"));
    }
    req = match (body.as_str(), source) {
        ("multipartformdata" | "" | "formdata", _) => {
            let mut form = multipart::Form::new();
            for (k, v) in values.params(p, "Arguments")? {
                form = form.text(k, v)
            }
            let part = match source {
                Source::File(path, _) => Some(multipart::Part::file(path)?),
                Source::Text(body, _) if attachment => Some(
                    multipart::Part::bytes(body.as_bytes().to_vec())
                        .mime_str("text/plain; charset=utf-8")?,
                ),
                _ => None,
            };
            if let Some(part) = part {
                let key = p.field("FileFormName");
                form = form.part(
                    if key.is_empty() { "file" } else { key }.to_owned(),
                    part.file_name(name.to_string()),
                );
            }
            req.multipart(form)
        }
        ("binary", Source::Text(text, _)) if attachment => req.body(text.to_owned()),
        ("binary", Source::File(path, _)) => req.body(std::fs::File::open(path)?),
        ("formurlencoded", Source::Text(..)) => req.form(&values.params(p, "Arguments")?),
        ("none", Source::Text(..)) => req,
        ("xml", Source::Text(..)) => {
            let raw = expressions::expand(&values, None, p.field("Data"), Format::Xml)?;
            req.body(raw)
        }
        ("json", Source::Text(..)) => {
            let raw = expressions::expand(&values, None, p.field("Data"), Format::Json)?;
            serde_json::from_str::<serde::de::IgnoredAny>(&raw)
                .context(tr!("Invalid JSON body", "Некорректный JSON запроса"))?;
            req.body(raw)
        }
        _ => bail!(tr!(
            "Profile does not support this content type",
            "Профиль не поддерживает этот тип данных"
        )),
    };
    let response = req.send().map_err(|e| e.without_url()).context(tr!(
        "Could not connect to server",
        "Не удалось подключиться к серверу"
    ))?;
    let status = response.status();
    if purpose == Purpose::Share && status.is_success() {
        // ShareX URL sharers can acknowledge a link with an empty 204 response.
        return Ok(Uploaded {
            url: input.to_owned(),
            related: Related::default(),
        });
    }
    read_result(p, &values, response).map_err(|e| {
        if status.is_success() {
            MissingLink(e.to_string()).into()
        } else {
            e
        }
    })
}
fn read_result(
    p: &Profile,
    values: &RequestValues<'_>,
    response: reqwest::blocking::Response,
) -> Result<Uploaded> {
    let status = response.status();
    let headers = response.headers().clone();
    let response_url = response.url().as_str().to_owned();
    let mut out = String::new();
    response.take(1_048_577).read_to_string(&mut out)?;
    ensure!(
        out.len() <= 1_048_576,
        tr!("Response exceeds 1 MB", "Ответ сервера больше 1 МБ")
    );
    interpret(
        p,
        values,
        &Reply {
            text: &out,
            headers: &headers,
            url: &response_url,
        },
        status,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::json;
    fn context() -> RequestValues<'static> {
        static OFFLINE: Session = Session { questions: None };
        RequestValues {
            name: "image.png",
            input: "sample",
            remaining: LIMIT,
            now: chrono::Local::now(),
            session: &OFFLINE,
        }
    }
    use std::{io::Write, net::TcpListener};
    fn link(p: &Profile, text: &str) -> Result<String> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("location", "https://example.org/i".parse().unwrap());
        super::link(
            p,
            &context(),
            p.field("URL"),
            &Reply {
                text,
                headers: &headers,
                url: "https://example.org/original",
            },
        )
    }
    #[test]
    fn bounded_substitutions_do_not_reinterpret_input() {
        let mut values = RequestValues {
            name: "image.png",
            input: "{filename}",
            remaining: 4096,
            now: chrono::Local::now(),
            session: &Session::default(),
        };
        assert_eq!(
            values.substitute("{input} {filename}").unwrap(),
            "{filename} image.png"
        );
        assert_eq!(
            values.substitute("Basic {base64:user:pw}").unwrap(),
            "Basic dXNlcjpwdw=="
        );
        assert_eq!(
            values.substitute("{base64:{filename}}").unwrap(),
            STANDARD.encode("image.png")
        );
        values.remaining = 10;
        assert!(values.substitute("{input}{input}").is_err());
    }
    #[test]
    fn xml_and_optional_links_are_separate() {
        let p = Profile(
            json!({"URL":"https://example.org/{xml:/files/file[1]/url}","ThumbnailURL":"{xml://file/@thumb}","DeletionURL":"{xml://file/@delete}"}),
        );
        let headers = Default::default();
        let out=links(&p,&context(),&Reply{text:r#"<files><file thumb="https://example.org/t" delete="file:///tmp"><url>main</url></file></files>"#,headers:&headers,url:"https://example.org/"}).unwrap();
        assert_eq!(out.url, "https://example.org/main");
        assert_eq!(
            out.related.thumbnail.as_deref(),
            Some("https://example.org/t")
        );
        assert!(out.related.deletion.is_none());
    }
    #[test]
    fn named_groups_headers_and_numeric_ids() {
        for (tpl, response) in [
            ("{header:location}", ""),
            (
                r"{regex:src=(?<link>\S+)|link}",
                "src=https://example.org/i",
            ),
            (r"{regex:src=(\S+)|1}", "src=https://example.org/i"),
            ("$1,1$", "src=https://example.org/i"),
        ] {
            let p = Profile(json!({"URL":tpl,"RegexList":[r"src=(\S+)"]}));
            assert_eq!(link(&p, response).unwrap(), "https://example.org/i")
        }
        let p = Profile(json!({"URL":"https://example.org/{json:id}"}));
        assert_eq!(
            link(&p, r#"{"id":123}"#).unwrap(),
            "https://example.org/123"
        );
    }
    #[test]
    fn response_templates() {
        for tpl in [
            "https://example.org/{json:data[0].id}",
            "https://example.org/$json:data.0.id$",
        ] {
            let p = Profile(json!({"URL":tpl}));
            assert_eq!(
                link(&p, r#"{"data":[{"id":"abc"}]}"#).unwrap(),
                "https://example.org/abc"
            );
        }
        assert!(link(&Profile::default(), "file:///C:/").is_err());
    }
    #[test]
    fn share_url_accepts_empty_responses_and_transmits_json_to_loopback_only() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let profile = Profile(
            json!({"RequestURL":format!("http://{}/notify",socket.local_addr().unwrap()),"DestinationType":16,"RequestMethod":1,"Body":3,"Data":r#"{"url":"{input}","name":"{filename}"}"#}),
        );
        let session = Session::default();
        let url = "https://images.invalid/test?a=1&b=2";
        assert!(session.share(&profile, "file:///C:/test").is_err());
        assert!(session.shorten(&profile, url).is_err());
        assert!(
            session
                .send(&profile, Source::Text("sample", None))
                .is_err()
        );
        let server = std::thread::spawn(move || {
            use std::io::BufRead;
            let (mut stream, _) = socket.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&stream);
            let mut lines = reader.by_ref().lines();
            assert!(lines.next().unwrap().unwrap().starts_with("POST /notify "));
            let mut len = None;
            for line in lines {
                let line = line.unwrap().to_ascii_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.strip_prefix("content-length: ") {
                    len = Some(n.parse::<usize>().unwrap());
                }
            }
            let mut body = vec![0; len.unwrap()];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                json!({"url":url,"name":""})
            );
            stream
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        session.share(&profile, url).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn shortener_sends_one_encoded_url_only() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Profile(
            json!({"RequestURL":format!("http://{}/short",socket.local_addr().unwrap()),"DestinationType":"URLShortener","RequestMethod":"GET","Body":"None","Parameters":{"target":"{input}"},"URL":"{json:short}"}),
        );
        for input in [
            "file:///C:/test",
            "https://key@demo.invalid",
            "https://test.invalid/ https://other.invalid",
            "hello",
        ] {
            assert!(shorten(&p, input).is_err());
        }
        assert!(send(&p, Source::Text("example", None)).is_err());
        let server =
            std::thread::spawn(move || {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut data = Vec::new();
                while !data.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    data.push(byte[0]);
                    assert!(data.len() < 8192);
                }
                let input = String::from_utf8(data).unwrap();
                assert!(input.starts_with(
                    "GET /short?target=https%3A%2F%2Fdemo.invalid%2F%3Fa%3D1%26b%3D2 "
                ));
                let body = r#"{"short":"https://example.org/a"}"#;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap()
            });
        assert_eq!(
            shorten(&p, "https://demo.invalid/?a=1&b=2").unwrap(),
            "https://example.org/a"
        );
        server.join().unwrap();
    }
    #[test]
    fn cancelled_prompt_stops_before_connecting() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let profile = Profile(
            json!({"RequestURL":format!("http://{}/upload",socket.local_addr().unwrap()),"Parameters":{"folder":"{inputbox:Folder|inbox}"},"Body":"FormURLEncoded","Arguments":{"text":"{input}"}}),
        );
        let (sender, rx) = async_channel::bounded(1);
        let session = Session {
            questions: Some(sender),
        };
        let worker =
            std::thread::spawn(move || session.send(&profile, Source::Text("sample", None)));
        let question = rx.recv_blocking().unwrap();
        assert_eq!(question.args, ["Folder", "inbox"]);
        assert!(!question.after_send && question.dialog == Dialog::Input);
        drop(question);
        assert!(worker.join().unwrap().is_err());
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn prompt_separates_request_values_and_returned_link() {
        let (sender, rx) = async_channel::bounded(1);
        let session = Session {
            questions: Some(sender),
        };
        let worker = std::thread::spawn(move || {
            let p = Profile(json!({"URL":"https://{select:one.invalid|two.invalid}/{json:id}"}));
            let mut vars = RequestValues {
                session: &session,
                ..context()
            };
            let value = vars.substitute("{inputbox}").unwrap();
            let headers = Default::default();
            let reply = Reply {
                text: r#"{"id":123}"#,
                headers: &headers,
                url: "https://upload.invalid/",
            };
            (value, links(&p, &vars, &reply).unwrap().url)
        });
        let first = rx.recv_blocking().unwrap();
        assert!(first.dialog == Dialog::Input && !first.after_send && first.args.is_empty());
        first.reply.send("{input}|{filename}".into()).unwrap();
        let second = rx.recv_blocking().unwrap();
        assert!(second.dialog == Dialog::Select && second.after_send);
        second.reply.send(second.args[1].clone()).unwrap();
        let (value, url) = worker.join().unwrap();
        assert_eq!(value, "{input}|{filename}");
        assert_eq!(url, "https://two.invalid/123");
    }

    #[test]
    fn sharex_profile_url_and_receipt_round_trip_on_loopback() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let profile = Profile(json!({
            "RequestURL":format!("http://{}/paste/{{filename}}?text={{input}}",socket.local_addr().unwrap()),
            "RequestMethod":"GET","Body":"None","DestinationType":"TextUploader",
            "URL":"{outputbox:Receipt|{json:receipt}}{json:files[?(@.kind=='public')].href}",
            "ThumbnailURL":"{json:$..thumbnail}"
        }));
        let (sender, rx) = async_channel::bounded(1);
        let session = Session {
            questions: Some(sender),
        };
        let server = std::thread::spawn(move || {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            while !data.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                client.read_exact(&mut byte).unwrap();
                data.push(byte[0]);
                assert!(data.len() < 8192);
            }
            assert!(
                data.starts_with(b"GET /paste/notes%20%231.txt?text=a%26b%3Dc%23d%20%2B%25 HTTP/")
            );
            let body = r#"{"receipt":"saved {inputbox}","files":[{"kind":"private","href":"https://demo.invalid/other"},{"kind":"public","href":"https://demo.invalid/u","thumbnail":"https://demo.invalid/t"}]}"#;
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let worker = std::thread::spawn(move || {
            session.send(&profile, Source::Text("a&b=c#d +%", Some("notes #1.txt")))
        });
        let q = rx.recv_blocking().unwrap();
        assert!(q.dialog == Dialog::Output && q.after_send);
        assert_eq!(q.args, ["Receipt", "saved {inputbox}"]);
        q.reply.send(String::new()).unwrap();
        let result = worker.join().unwrap().unwrap();
        assert_eq!(result.url, "https://demo.invalid/u");
        assert_eq!(
            result.related.thumbnail.as_deref(),
            Some("https://demo.invalid/t")
        );
        server.join().unwrap();
    }

    #[test]
    fn multipart_loopback() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Profile(
            json!({"RequestURL":format!("http://{}/upload",socket.local_addr().unwrap()),"Headers":{"Authorization":"demo"},"Parameters":{"q":"one","alias":"{filename}"},"Arguments":{"dir":"shots"},"FileFormName":"shot","URL":"{json:url}"}),
        );
        let handle = std::thread::spawn(move || {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut text = String::new();
            while !text.contains("pixels") {
                let mut chunk = [0; 1024];
                let n = client.read(&mut chunk).unwrap();
                assert!(n > 0);
                text.push_str(std::str::from_utf8(&chunk[..n]).unwrap());
            }
            for item in [
                "POST /upload?",
                "q=one",
                "alias=public.png",
                "filename=\"public.png\"",
                "authorization: demo",
                "name=\"shot\"",
                "shots",
            ] {
                assert!(text.contains(item))
            }
            client.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"url\":\"https://example.org/img\"}").unwrap();
        });
        let mut temp = tempfile::NamedTempFile::new().unwrap();
        temp.write_all(b"pixels").unwrap();
        assert_eq!(
            send(&p, Source::File(temp.path(), Some("public.png")))
                .unwrap()
                .url,
            "https://example.org/img"
        );
        handle.join().unwrap();
    }
}
