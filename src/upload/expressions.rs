use super::{Dialog, Profile, Reply, RequestValues, extract, json_path::select as field, xml};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Format {
    Plain,
    RequestUrl,
    Json,
    Xml,
    Link,
    Error,
}

struct Reader<'a> {
    values: &'a RequestValues<'a>,
    response: Option<(&'a Profile, &'a Reply<'a>)>,
    format: Format,
    calls: usize,
    remaining: usize,
    parsed: std::cell::OnceCell<Value>,
}

fn invalid() -> &'static str {
    tr!("Check the ShareX expression", "Проверьте выражение ShareX")
}
fn large() -> &'static str {
    tr!(
        "Expanded template exceeds its limit",
        "Шаблон после подстановки превышает лимит"
    )
}
const MAX_CALLS: usize = 64;

pub(super) fn expand(
    values: &RequestValues<'_>,
    response: Option<(&Profile, &Reply<'_>)>,
    template: &str,
    format: Format,
) -> Result<String> {
    let mut reader = Reader {
        values,
        response,
        format,
        calls: 0,
        remaining: if response.is_some() {
            4 << 20
        } else {
            values.remaining.saturating_mul(2)
        },
        parsed: Default::default(),
    };
    let mut rest = template;
    let result = reader.read(&mut rest, 0)?;
    ensure!(rest.is_empty(), invalid());
    Ok(result)
}

// Only the template is parsed. Clipboard strings, HTTP data and decoded JSON
// are values, even when they contain braces, pipes or dollar signs.
impl Reader<'_> {
    fn read(&mut self, rest: &mut &str, depth: usize) -> Result<String> {
        ensure!(
            depth <= 8,
            tr!(
                "ShareX expressions are nested too deeply",
                "Слишком большая вложенность выражений ShareX"
            )
        );
        let mut out = String::new();
        let limit = if depth == 0 {
            if self.response.is_some() {
                8192
            } else {
                self.values.remaining
            }
        } else {
            self.remaining
        };
        while !rest.is_empty() {
            let bytes = rest.as_bytes();
            match bytes[0] {
                b'|' | b'}' if depth > 0 => break,
                b'\\'
                    if matches!(bytes.get(1), Some(b'{' | b'}' | b'|' | b'\\' | b'$'))
                        && !(self.format == Format::Json && depth == 0 && bytes[1] == b'\\') =>
                {
                    out.push(bytes[1] as char);
                    *rest = &rest[2..];
                }
                b'{' if let Some((kind, has_args)) = prefix(rest) => {
                    self.calls += 1;
                    ensure!(self.calls <= MAX_CALLS, invalid());
                    *rest = &rest[kind.len() + 1..];
                    let mut args = vec![];
                    if has_args {
                        loop {
                            *rest = &rest[1..];
                            ensure!(args.len() < 64, invalid());
                            args.push(self.read(rest, depth + 1)?);
                            if !rest.starts_with('|') {
                                break;
                            }
                        }
                    }
                    *rest = rest.strip_prefix('}').context(invalid())?;
                    let value = self.call(kind, args)?;
                    self.append(&mut out, &value, depth, limit)?;
                }
                b'$' if let Some((kind, args, len)) = legacy(rest) => {
                    self.calls += 1;
                    ensure!(self.calls <= MAX_CALLS, invalid());
                    let value = self.call(kind, args)?;
                    self.append(&mut out, &value, depth, limit)?;
                    *rest = &rest[len..];
                }
                b'%' if let Some((token, pattern)) = date(rest) => {
                    out.push_str(&self.values.now.format(pattern).to_string());
                    *rest = &rest[token.len()..];
                }
                _ => {
                    let end = bytes[1..]
                        .iter()
                        .position(|b| {
                            matches!(*b, b'{' | b'\\' | b'$' | b'%')
                                || depth > 0 && matches!(*b, b'}' | b'|')
                        })
                        .map_or(rest.len(), |i| i + 1);
                    ensure!(out.len() + end <= limit, large());
                    out.push_str(&rest[..end]);
                    *rest = &rest[end..];
                }
            }
            ensure!(out.len() <= limit, large());
        }
        self.remaining = self.remaining.checked_sub(out.len()).context(large())?;
        Ok(out)
    }
    fn append(&self, out: &mut String, value: &str, depth: usize, limit: usize) -> Result<()> {
        ensure!(out.len() + value.len() <= limit, large());
        match (depth, self.format) {
            (0, Format::Json) => {
                let escaped = serde_json::to_string(value)?;
                out.push_str(&escaped[1..escaped.len() - 1]);
            }
            (0, Format::Xml) => out.push_str(&xml::encode(value)?),
            _ => out.push_str(value),
        }
        Ok(())
    }
    fn variable(&self, s: &str) -> Result<String> {
        if !matches!(self.format, Format::RequestUrl | Format::Link) {
            return Ok(s.to_owned());
        }
        let literal = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
        let escaped = s.bytes().filter(|&b| !literal(b)).count();
        let len = s.len() + escaped * 2;
        ensure!(len <= self.remaining.min(self.values.remaining), large());
        let mut result = String::with_capacity(len);
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        for b in s.bytes() {
            if literal(b) {
                result.push(char::from(b));
            } else {
                result.push('%');
                result.push(char::from(HEX[usize::from(b >> 4)]));
                result.push(char::from(HEX[usize::from(b & 15)]));
            }
        }
        Ok(result)
    }
    fn call(&self, kind: &str, mut args: Vec<String>) -> Result<String> {
        let kind = kind.to_ascii_lowercase();
        let kind = kind.as_str();
        match (kind, args.as_slice()) {
            ("input", []) if self.format != Format::Error => {
                return self.variable(self.values.input);
            }
            ("filename", []) if self.format != Format::Error => {
                return self.variable(self.values.name);
            }
            ("base64", [value]) => {
                ensure!(value.len().div_ceil(3) * 4 <= self.remaining, large());
                return Ok(STANDARD.encode(value));
            }
            ("random", [_, ..]) => {
                let i = uuid::Uuid::new_v4().as_u128() % args.len() as u128;
                return Ok(args.swap_remove(i as usize));
            }
            ("select", [_, ..]) | ("inputbox" | "prompt", [] | [_] | [_, _])
                if self.format != Format::Error =>
            {
                return self.values.session.ask(
                    if kind == "select" {
                        Dialog::Select
                    } else {
                        Dialog::Input
                    },
                    args,
                    self.response.is_some(),
                );
            }
            ("outputbox", [text] | [_, text]) if self.format != Format::Error => {
                if text.is_empty() {
                    return Ok(String::new());
                }
                return self
                    .values
                    .session
                    .ask(Dialog::Output, args, self.response.is_some());
            }
            _ => {}
        }
        let (p, r) = self.response.context(invalid())?;
        match (kind, args.as_slice()) {
            ("response", []) => Ok(r.text.trim().to_owned()),
            ("responseurl", []) if self.format != Format::Error => Ok(r.url.to_owned()),
            ("header", [name]) => Ok(r
                .headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .context(tr!(
                    "Missing response header",
                    "В ответе нет нужного заголовка"
                ))?
                .to_owned()),
            ("xml", [path]) => xml::select(r.text, path),
            ("xml", [input, path]) => xml::select(input, path),
            ("json", [path]) => {
                if self.parsed.get().is_none() {
                    let _ = self.parsed.set(parse_json(r.text)?);
                }
                field(self.parsed.get().unwrap(), path)
            }
            ("json", [input, path]) => field(&parse_json(input)?, path),
            ("regex", [input, pattern, group]) => extract(pattern, group, input),
            ("regex", [pattern] | [pattern, _]) => {
                let (pattern, old_group) = pattern
                    .split_once(',')
                    .filter(|(index, _)| index.parse::<usize>().is_ok())
                    .unwrap_or((pattern.as_str(), "0"));
                let group = args.get(1).map_or(old_group, String::as_str);
                let pattern = if let Ok(index) = pattern.parse::<usize>()
                    && p.0["RegexList"].is_array()
                {
                    p.0["RegexList"][index.checked_sub(1).context(invalid())?]
                        .as_str()
                        .context(tr!("Missing regex pattern", "Нет правила Regex"))?
                } else {
                    pattern
                };
                // Named groups in .NET and Rust both support (?<name>...).
                if group != "0"
                    && group.parse::<usize>().is_err()
                    && !pattern.contains(&format!("<{group}>"))
                {
                    return extract(&format!("{pattern}|{group}"), "0", r.text);
                }
                extract(pattern, group, r.text)
            }
            _ => bail!(invalid()),
        }
    }
}

fn prefix(s: &str) -> Option<(&str, bool)> {
    let tail = &s[1..];
    let len = tail
        .bytes()
        .take(32)
        .take_while(u8::is_ascii_alphanumeric)
        .count();
    let kind = &tail[..len];
    match tail.as_bytes().get(len)? {
        b':' if len > 0 => Some((kind, true)),
        b'}' if ["filename", "input", "response", "responseurl", "inputbox"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k)) =>
        {
            Some((kind, false))
        }
        _ => None,
    }
}

fn legacy(s: &str) -> Option<(&str, Vec<String>, usize)> {
    let mut slash = false;
    let end = s.as_bytes()[1..].iter().take(8192).position(|&b| {
        let closes = b == b'$' && !slash;
        slash = b == b'\\' && !slash;
        closes
    })? + 1;
    let key = &s[1..end];
    if key.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && key.bytes().all(|b| b.is_ascii_digit() || b == b',')
    {
        return Some(("regex", vec![key.to_string()], end + 1));
    }
    let Some((kind, raw)) = key.split_once(':') else {
        return [
            "input",
            "filename",
            "response",
            "responseurl",
            "prompt",
            "inputbox",
        ]
        .iter()
        .find(|k| key.eq_ignore_ascii_case(k))
        .map(|&kind| (kind, vec![], end + 1));
    };
    let kind = *[
        "xml",
        "json",
        "header",
        "regex",
        "prompt",
        "inputbox",
        "base64",
        "random",
        "select",
        "outputbox",
    ]
    .iter()
    .find(|k| kind.eq_ignore_ascii_case(k))?;
    let mut args = vec![];
    let mut value = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some('$' | '\\' | '|')) => {
                value.push(chars.next().unwrap())
            }
            '|' if kind != "base64" => {
                if args.len() >= 63 {
                    return None;
                }
                args.push(std::mem::take(&mut value))
            }
            _ => value.push(c),
        }
    }
    args.push(value);
    Some((kind, args, end + 1))
}

fn date(s: &str) -> Option<(&'static str, &'static str)> {
    // Do not turn URL escapes such as %da into calendar fields.
    if s.as_bytes()
        .get(1..3)
        .is_some_and(|b| b.iter().all(u8::is_ascii_hexdigit))
    {
        return None;
    }
    [
        ("%mo", "%m"),
        ("%mi", "%M"),
        ("%ms", "%3f"),
        ("%y", "%Y"),
        ("%d", "%d"),
        ("%h", "%H"),
        ("%s", "%S"),
    ]
    .into_iter()
    .find(|(k, _)| s.starts_with(k))
}

fn parse_json(text: &str) -> Result<Value> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .context(tr!("Expected JSON", "Ожидался JSON"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upload::{LIMIT, Source, preview, send};
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    fn values(input: &str) -> RequestValues<'_> {
        static OFFLINE: crate::upload::Session = crate::upload::Session { questions: None };
        RequestValues {
            session: &OFFLINE,
            name: "sample.png",
            input,
            now: chrono::Local::now(),
            remaining: LIMIT,
        }
    }
    fn parse(t: &str, response: &str) -> Result<String> {
        let p = Profile(json!({"RequestURL":"https://upload.example.org/s","URL":t}));
        Ok(preview(&p, response)?.url)
    }
    #[test]
    fn nested_and_quoted_response_paths() {
        let text = r#"{"message":"{\"asset.url\":\"https://demo.invalid/1\"}","items":[{"x.y":"https://demo.invalid/1"}],"xml":"<f href=\"https://demo.invalid/1\"/>","name":"item=1.png"}"#;
        for template in [
            "{json:{json:message}|$['asset.url']}",
            r#"{json:$.items[0]["x.y"]}"#,
            "{xml:{json:xml}|/f/@href}",
            r"https://demo.invalid/{regex:{json:name}|item=(?<id>\\d\{1,2\})\\.png|id}",
            r"https://demo.invalid/{regex:{json:name}|(?:file\|item)=(\\d+)|1}",
        ] {
            assert_eq!(
                parse(template, text).unwrap(),
                "https://demo.invalid/1",
                "{template}"
            );
        }
        assert_eq!(
            parse("{json:$[0]}", "[\"https://demo.invalid/1\"]").unwrap(),
            "https://demo.invalid/1"
        );
        assert!(parse("{json:a[0]extra}", text).is_err());
        assert!(parse("{json:message", text).is_err());
        assert!(parse("{json:message}", r#"{"message":"{header:location}"}"#).is_err());
    }
    #[test]
    fn escaped_delimiters_and_date_tokens_are_only_expanded_in_templates() {
        let mut v = values("a|b}c{filename} %y");
        assert_eq!(
            v.substitute(r"\{input\}\|\\{input}").unwrap(),
            r"{input}|\a|b}c{filename} %y"
        );
        assert_eq!(
            v.substitute("%y/%mo/%d/%h%mi%s/%ms/%da").unwrap(),
            v.now.format("%Y/%m/%d/%H%M%S/%3f/%%da").to_string()
        );
        assert_eq!(
            v.substitute("{base64:{base64:{filename}}}").unwrap(),
            STANDARD.encode(STANDARD.encode(v.name))
        );
        let selected = v.substitute(r"{random:one\|two|three}").unwrap();
        assert!(matches!(selected.as_str(), "one|two" | "three"));
        assert!(v.substitute(&"{input}".repeat(65)).is_err());
        assert!(
            v.substitute(&format!("{}x{}", "{base64:".repeat(12), "}".repeat(12)))
                .is_err()
        );
        assert!(v.substitute("{inputbox:Title}").is_err());
    }
    #[test]
    fn url_substitutions_match_sharex_utf8_escaping() {
        let mut vars = values("a&admin=true#привет +~");
        vars.name = "photo + #1.png";
        let target = expand(
            &vars,
            None,
            "https://demo.invalid/{filename}?text={input}",
            Format::RequestUrl,
        )
        .unwrap();
        assert_eq!(
            target,
            "https://demo.invalid/photo%20%2B%20%231.png?text=a%26admin%3Dtrue%23%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82%20%2B~"
        );
        assert_eq!(
            reqwest::Url::parse(&target).unwrap().query_pairs().count(),
            1
        );
        assert_eq!(vars.substitute("{input}").unwrap(), vars.input);
        let headers = Default::default();
        let reply = Reply {
            text: "",
            headers: &headers,
            url: "https://demo.invalid/",
        };
        let profile = Profile(json!({}));
        assert_eq!(
            expand(
                &vars,
                Some((&profile, &reply)),
                "https://demo.invalid/$filename$",
                Format::Link
            )
            .unwrap(),
            "https://demo.invalid/photo%20%2B%20%231.png"
        );
    }
    #[test]
    fn output_is_displayed_once_and_never_substituted() {
        let (sender, rx) = async_channel::bounded(1);
        let session = crate::upload::Session {
            questions: Some(sender),
        };
        let worker = std::thread::spawn(move || {
            let vars = RequestValues {
                session: &session,
                ..values("example")
            };
            let headers = Default::default();
            let reply = Reply {
                text: r#"{"message":"{inputbox}","files":[{"type":"full","url":"https://demo.invalid/1"}]}"#,
                headers: &headers,
                url: "https://demo.invalid/",
            };
            let profile = Profile(json!({}));
            expand(
                &vars,
                Some((&profile, &reply)),
                "{outputbox:Status|{json:message}}{json:files[?(@.type=='full')].url}",
                Format::Link,
            )
        });
        let q = rx.recv_blocking().unwrap();
        assert!(q.dialog == Dialog::Output && q.after_send);
        assert_eq!(q.args, ["Status", "{inputbox}"]);
        q.reply.send("ignored".into()).unwrap();
        assert_eq!(worker.join().unwrap().unwrap(), "https://demo.invalid/1");
        assert!(rx.try_recv().is_err());
        let mut vars = values("hello");
        assert!(vars.substitute("{outputbox:review}").is_err());
        assert_eq!(vars.substitute("{outputbox:}safe").unwrap(), "safe");
    }
    #[test]
    fn classic_uploader_templates() {
        let mut v = values("a");
        assert_eq!(
            v.substitute(r"Basic $base64:user:pa\$s$").unwrap(),
            format!("Basic {}", STANDARD.encode("user:pa$s"))
        );
        assert_eq!(
            v.substitute(r"\$filename\$ $filename$").unwrap(),
            "$filename$ sample.png"
        );
        let p = Profile(
            json!({"RequestURL":"https://demo.invalid","RegexList":["src=(.*)"],"URL":"$regex:1|1$"}),
        );
        assert_eq!(
            preview(&p, "src=https://demo.invalid/u").unwrap().url,
            "https://demo.invalid/u"
        );
        assert_eq!(legacy("$select:a|b$").unwrap().1, ["a", "b"]);
        assert_eq!(legacy("$prompt:t|value$").unwrap().1, ["t", "value"]);
    }

    #[test]
    fn request_escapes_only_the_final_value() {
        let v = values("\"a\\b\n<&{input}");
        let json = expand(
            &v,
            None,
            r#"{"data":"{input}","b64":"{base64:{input}}","file":"$filename$"}"#,
            Format::Json,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            json!({"data":v.input,"b64":STANDARD.encode(v.input),"file":"sample.png"})
        );
        let xml = expand(&v, None, "<body>{input}</body>", Format::Xml).unwrap();
        assert_eq!(xml, "<body>&quot;a\\b\n&lt;&amp;{input}</body>");
    }
    #[test]
    fn offline_response_accepts_headers_and_rejects_bad_links() {
        let p = Profile(
            json!({"RequestURL":"https://demo.invalid/upload?token=hidden","URL":"{header:location}","ThumbnailURL":"{json:thumb}","DeletionURL":"{json:delete}","ErrorMessage":"{json:detail}"}),
        );
        let output=preview(&p,"HTTP/1.1 201 Created\r\nLocation: https://demo.invalid/a\r\n\r\n{\"thumb\":\"https://demo.invalid/t\",\"delete\":\"file:///never\"}").unwrap();
        assert_eq!(output.url, "https://demo.invalid/a");
        assert_eq!(
            output.related.thumbnail.as_deref(),
            Some("https://demo.invalid/t")
        );
        assert!(output.related.deletion.is_none());
        let err = preview(
            &p,
            "HTTP/2 403\nContent-Type: application/json\n\n{\"detail\":\"Quota\\n reached\"}",
        )
        .err()
        .unwrap()
        .to_string();
        assert!(err.contains("Quota reached"));
        assert!(!err.contains("hidden"));
        assert!(preview(&p, &"x".repeat(1_048_577)).is_err());
        assert!(preview(&p, "HTTP/2 200\nbad header\n\n").is_err());
    }
    #[test]
    fn json_request_and_response_use_same_interpreter() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Profile(
            json!({"RequestURL":format!("http://{}/v1",socket.local_addr().unwrap()),"RequestMethod":"PATCH","Body":"JSON","Data":r#"{"text":"{input}","encoded":"{base64:{input}}"}"#,"Headers":{"Authorization":"Basic {base64:test:pass}"},"URL":"{json:{json:result}|url}"}),
        );
        let payload = "тест \" %mo {filename}";
        let server = std::thread::spawn(move || {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut headers = vec![];
            while !headers.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                client.read_exact(&mut byte).unwrap();
                headers.push(byte[0]);
                assert!(headers.len() < 8192);
            }
            let headers = String::from_utf8(headers).unwrap();
            assert!(headers.starts_with("PATCH /v1 "));
            assert!(headers.contains("Basic dGVzdDpwYXNz"));
            assert_eq!(headers.matches("content-type:").count(), 1);
            assert!(headers.contains("application/json"));
            let count = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut body = vec![0; count];
            client.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"text":payload,"encoded":STANDARD.encode(payload)})
            );
            let out = r#"{"result":"{\"url\":\"https://demo.invalid/p\"}"}"#;
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                out.len(),
                out
            )
            .unwrap()
        });
        let result = send(&p, Source::Text(payload, None)).unwrap();
        assert_eq!(result.url, "https://demo.invalid/p");
        server.join().unwrap();
    }
}
