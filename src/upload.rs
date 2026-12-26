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
    node.as_str()
        .map(str::to_owned)
        .context("В ответе сервера нет ссылки по этому JSON-пути")
}
fn link(p: &Profile, body: &str) -> Result<String> {
    let template = p.field("URL");
    let mut url = String::new();
    if template.is_empty() {
        url = body.trim().to_owned()
    } else {
        let token = Regex::new(
            r"(?i)\{(json:[^}]+|response|regex:[^}]+)\}|\$(json:[^$]+|response|[0-9]+(?:,[0-9]+)?)\$",
        )?;
        let mut last = 0;
        for cap in token.captures_iter(template) {
            let span = cap.get(0).unwrap();
            url.push_str(&template[last..span.start()]);
            let key = cap.get(1).or_else(|| cap.get(2)).unwrap().as_str();
            if key.eq_ignore_ascii_case("response") {
                url.push_str(body.trim())
            } else if key.to_ascii_lowercase().starts_with("json:") {
                url.push_str(&field(
                    &serde_json::from_str(body).context("Ожидался JSON")?,
                    &key[5..],
                )?)
            } else {
                let mut parts = key.trim_start_matches("regex:").split([',', '|']);
                let n = parts
                    .next()
                    .unwrap()
                    .parse::<usize>()?
                    .checked_sub(1)
                    .context("Номер Regex начинается с 1")?;
                let group = parts.next().unwrap_or("0").parse::<usize>()?;
                let re = Regex::new(p.0["RegexList"][n].as_str().context("Нет правила Regex")?)?;
                url.push_str(
                    re.captures(body)
                        .and_then(|c| c.get(group))
                        .context("Regex не нашёл ссылку")?
                        .as_str(),
                )
            }
            last = span.end();
        }
        url.push_str(&template[last..]);
    }
    ensure!(
        url.len() <= 8192 && !url.contains(['{', '}', '\n', '\r']),
        "Сервер не вернул ссылку"
    );
    let parsed = Url::parse(&url).context("Проверьте шаблон URL профиля")?;
    ensure!(
        matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some(),
        "Ожидалась веб-ссылка"
    );
    Ok(url)
}

pub fn send(p: &Profile, source: Source<'_>) -> Result<String> {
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
        _ => bail!("Метод профиля не поддерживается"),
    };
    let (name, input) = match source {
        Source::File(path) => (
            path.file_name()
                .and_then(|s| s.to_str())
                .context("Неверное имя файла")?,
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
    ensure!(url.origin() == origin, "Подстановка меняет адрес сервера");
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
            "Недопустимый заголовок профиля"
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
        _ => bail!("Профиль не поддерживает этот тип данных"),
    };
    let response = req
        .send()
        .map_err(|e| e.without_url())
        .context("Не удалось подключиться к серверу")?;
    ensure!(
        response.status().is_success(),
        "Сервер ответил {}",
        response.status()
    );
    let mut out = String::new();
    response.take(1_048_577).read_to_string(&mut out)?;
    ensure!(out.len() <= 1_048_576, "Ответ сервера больше 1 МБ");
    link(p, &out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{io::Write, net::TcpListener};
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
