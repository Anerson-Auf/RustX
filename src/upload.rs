use crate::config::Profile;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use reqwest::{
    Method, Url,
    blocking::{Client, multipart},
    redirect::Policy,
};
use serde_json::Value;
use std::{io::Read, path::Path, time::Duration};

#[derive(Clone, Copy)]
pub enum Source<'a> {
    File(&'a Path),
    Text(&'a str),
}

fn field(json: &Value, path: &str) -> Result<String> {
    let mut node = json;
    for part in path
        .trim_start_matches("$.")
        .split(['.', '[', ']'])
        .filter(|p| !p.is_empty())
    {
        node = if node.is_array() {
            &node[part.parse::<usize>()?]
        } else {
            &node[part]
        };
    }
    match node {
        Value::String(s) => Ok(s.to_owned()),
        Value::Number(n) => Ok(n.to_string()),
        _ => bail!(tr!(
            "No link at that JSON path",
            "В ответе сервера нет ссылки по этому JSON-пути"
        )),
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
fn link(p: &Profile, reply: Reply<'_>) -> Result<String> {
    let template = p.field("URL");
    let mut url = String::new();
    if template.is_empty() {
        url = reply.text.trim().to_owned()
    } else {
        ensure!(
            template.len() <= 8192,
            tr!("Link template too long", "Слишком длинный шаблон ссылки")
        );
        let token = Regex::new(
            r"(?i)\{(json:[^}]+|responseurl|header:[^}]+|response|regex:[^}]+)\}|\$(json:[^$]+|response|[0-9]+(?:,[0-9]+)?)\$",
        )?;
        let mut last = 0;
        for (i, cap) in token.captures_iter(template).enumerate() {
            ensure!(
                i < 32,
                tr!(
                    "Too many substitutions in link",
                    "Слишком много подстановок в ссылке"
                )
            );
            let span = cap.get(0).unwrap();
            url.push_str(&template[last..span.start()]);
            let key = cap.get(1).or_else(|| cap.get(2)).unwrap().as_str();
            let (kind, arg) = key.split_once(':').unwrap_or((key, ""));
            match kind.to_ascii_lowercase().as_str() {
                "response" => url.push_str(reply.text.trim()),
                "responseurl" => url.push_str(reply.url),
                "header" => url.push_str(
                    reply
                        .headers
                        .get(arg)
                        .and_then(|v| v.to_str().ok())
                        .context(tr!(
                            "Missing response header",
                            "В ответе нет нужного заголовка"
                        ))?,
                ),
                "json" => url.push_str(&field(
                    &serde_json::from_str(reply.text)
                        .context(tr!("Expected JSON", "Ожидался JSON"))?,
                    arg,
                )?),
                "regex"
                    if !arg
                        .split(['|', ','])
                        .next()
                        .is_some_and(|s| s.parse::<usize>().is_ok()) =>
                {
                    let (pattern, group) = arg
                        .rsplit_once('|')
                        .filter(|(_, name)| {
                            name.parse::<usize>().is_ok() || arg.contains(&format!("<{name}>"))
                        })
                        .unwrap_or((arg, "0"));
                    url.push_str(&extract(pattern, group, reply.text)?);
                }
                _ => {
                    let mut parts = if arg.is_empty() { key } else { arg }.split([',', '|']);
                    let n = parts
                        .next()
                        .unwrap()
                        .parse::<usize>()?
                        .checked_sub(1)
                        .context(tr!(
                            "Regex numbering starts at 1",
                            "Номер Regex начинается с 1"
                        ))?;
                    let pattern = p.0["RegexList"][n]
                        .as_str()
                        .context(tr!("Missing regex pattern", "Нет правила Regex"))?;
                    url.push_str(&extract(pattern, parts.next().unwrap_or("0"), reply.text)?)
                }
            }
            ensure!(
                url.len() <= 8192,
                tr!("Link too long", "Слишком длинная ссылка")
            );
            last = span.end();
        }
        url.push_str(&template[last..]);
    }
    ensure!(
        url.len() <= 8192 && !url.contains(['{', '}', '\n', '\r']),
        tr!("Server returned no link", "Сервер не вернул ссылку")
    );
    let parsed = Url::parse(&url).context(tr!(
        "Check the URL template in your profile",
        "Проверьте шаблон URL профиля"
    ))?;
    ensure!(
        matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some(),
        tr!("Expected a web link", "Ожидалась веб-ссылка")
    );
    Ok(url)
}

pub fn send(p: &Profile, source: Source<'_>) -> Result<String> {
    if let Some(kind) = crate::storage::Storage::from(p)? {
        return crate::storage::send(kind, p, source);
    }
    let client = Client::builder()
        .user_agent("RustX")
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .build()?;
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
        Source::File(path) => (
            path.file_name()
                .and_then(|s| s.to_str())
                .context(tr!("Invalid file name", "Неверное имя файла"))?,
            "",
        ),
        Source::Text(s) => ("text.txt", s),
    };
    let expand = |s: &str| {
        s.replace("{filename}", name)
            .replace("$filename$", name)
            .replace("{input}", input)
            .replace("$input$", input)
    };
    let params = |key: &str| -> Vec<(String, String)> {
        p.0[key]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), expand(v.as_str()?))))
            .collect()
    };
    let origin = p.endpoint()?.origin();
    let mut url = Url::parse(&expand(p.field("RequestURL")))?;
    ensure!(
        url.origin() == origin,
        tr!(
            "Substitution changes the server address",
            "Подстановка меняет адрес сервера"
        )
    );
    for (k, v) in params("Parameters") {
        url.query_pairs_mut().append_pair(&k, &v);
    }
    let mut req = client.request(method, url);
    for (k, v) in params("Headers") {
        ensure!(
            !matches!(
                k.to_ascii_lowercase().as_str(),
                "host" | "content-length" | "transfer-encoding"
            ),
            tr!("Invalid profile header", "Недопустимый заголовок профиля")
        );
        let v = if let Some(token) = v
            .strip_prefix("Basic {base64:")
            .and_then(|s| s.strip_suffix('}'))
        {
            format!("Basic {}", STANDARD.encode(token))
        } else {
            v
        };
        req = req.header(k, v);
    }
    let args = params("Arguments");
    req = match (p.field("Body").to_ascii_lowercase().as_str(), source) {
        ("multipartformdata" | "" | "formdata", _) => {
            let mut form = multipart::Form::new();
            for (k, v) in args {
                form = form.text(k, v)
            }
            if let Source::File(path) = source {
                let key = p.field("FileFormName");
                form = form.file(
                    if key.is_empty() {
                        "file".to_owned()
                    } else {
                        key.to_owned()
                    },
                    path,
                )?;
            }
            req.multipart(form)
        }
        ("binary", Source::File(path)) => req.body(std::fs::File::open(path)?),
        ("formurlencoded", Source::Text(_)) => req.form(&args),
        ("none", Source::Text(_)) => req,
        ("json", Source::Text(s)) => {
            let escaped = serde_json::to_string(s)?;
            let raw = p
                .field("Data")
                .replace("{input}", &escaped[1..escaped.len() - 1]);
            req.json(&serde_json::from_str::<Value>(&raw)?)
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
    ensure!(
        response.status().is_success(),
        tr_format!("Server returned {}", "Сервер ответил {}", response.status())
    );
    let headers = response.headers().clone();
    let response_url = response.url().as_str().to_owned();
    let mut out = String::new();
    response.take(1_048_577).read_to_string(&mut out)?;
    ensure!(
        out.len() <= 1_048_576,
        tr!("Response exceeds 1 MB", "Ответ сервера больше 1 МБ")
    );
    link(
        p,
        Reply {
            text: &out,
            headers: &headers,
            url: &response_url,
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{io::Write, net::TcpListener};
    fn link(p: &Profile, text: &str) -> Result<String> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("location", "https://example.org/i".parse().unwrap());
        super::link(
            p,
            Reply {
                text,
                headers: &headers,
                url: "https://example.org/original",
            },
        )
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
    fn multipart_loopback() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Profile(
            json!({"RequestURL":format!("http://{}/upload",socket.local_addr().unwrap()),"Headers":{"Authorization":"demo"},"Parameters":{"q":"one"},"Arguments":{"dir":"shots"},"FileFormName":"shot","URL":"{json:url}"}),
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
                "POST /upload?q=one",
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
            send(&p, Source::File(temp.path())).unwrap(),
            "https://example.org/img"
        );
        handle.join().unwrap();
    }
}
