use crate::{config::Profile, upload};
use anyhow::{Context, Result, ensure};
use reqwest::{
    Url,
    blocking::{Client, RequestBuilder},
    redirect::Policy,
};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shortener {
    Yourls,
    Kutt,
    Polr,
    Bitly,
    IsGd,
    Vgd,
    TinyUrl,
    ZeroWidth,
}
pub const ALL: [Shortener; 8] = [
    Shortener::ZeroWidth,
    Shortener::Yourls,
    Shortener::Kutt,
    Shortener::Polr,
    Shortener::Bitly,
    Shortener::IsGd,
    Shortener::Vgd,
    Shortener::TinyUrl,
];
fn secret(v: &Value) -> &str {
    v.as_str()
        .filter(|v| !v.starts_with("$DPAPIEncrypted$"))
        .unwrap_or_default()
}
fn present(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}
impl Shortener {
    pub fn key(self) -> &'static str {
        match self {
            Self::Yourls => "YOURLS",
            Self::Kutt => "Kutt",
            Self::Polr => "Polr",
            Self::Bitly => "BITLY",
            Self::IsGd => "ISGD",
            Self::Vgd => "VGD",
            Self::TinyUrl => "TINYURL",
            Self::ZeroWidth => "ZeroWidthShortener",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Bitly => "Bitly",
            Self::IsGd => "is.gd",
            Self::Vgd => "v.gd",
            Self::TinyUrl => "TinyURL",
            Self::ZeroWidth => "Zero Width Shortener",
            _ => self.key(),
        }
    }
    pub fn of(p: &Profile) -> Option<Self> {
        if p.0.get("RequestURL").is_some() {
            return None;
        }
        ALL.into_iter().find(|s| s.key() == p.field("RustXService"))
    }
    pub fn config(v: &Value) -> bool {
        [
            "YourlsAPIURL",
            "PolrAPIHostname",
            "KuttSettings",
            "BitlyOAuth2Info",
            "CustomURLShortenerSelected",
            "ZeroWidthShortenerURL",
            "ZeroWidthShortenerToken",
        ]
        .iter()
        .any(|k| v.get(k).is_some())
    }
    pub fn configured(self, v: &Value) -> bool {
        match self {
            Self::Yourls => {
                present(&v["YourlsAPIURL"])
                    && (present(&v["YourlsSignature"])
                        || present(&v["YourlsUsername"])
                        || present(&v["YourlsPassword"]))
            }
            Self::Kutt => present(&v["KuttSettings"]["APIKey"]),
            Self::Polr => present(&v["PolrAPIHostname"]),
            Self::Bitly => present(&v["BitlyOAuth2Info"]["Token"]["access_token"]),
            Self::ZeroWidth => {
                present(&v["ZeroWidthShortenerToken"])
                    || v["ZeroWidthShortenerURL"].as_str().is_some_and(|url| {
                        let base = url.trim().trim_end_matches('/');
                        !base.is_empty() && base != "https://api.zws.im"
                    })
            }
            _ => false,
        }
    }
    pub fn profile(self, v: &Value) -> Profile {
        let mut data = match self {
            Self::ZeroWidth => {
                let token = &v["ZeroWidthShortenerToken"];
                json!({"Server":v["ZeroWidthShortenerURL"].as_str().filter(|s|!s.trim().is_empty()).unwrap_or("https://api.zws.im"),
                    "AccessToken":secret(token),"RequiresKey":present(token)})
            }
            Self::Yourls => {
                json!({"Server":v["YourlsAPIURL"].as_str().unwrap_or("https://example.org/yourls-api.php"),
                "Signature":secret(&v["YourlsSignature"]),"Username":secret(&v["YourlsUsername"]),"Password":secret(&v["YourlsPassword"])})
            }
            Self::Polr => {
                json!({"Server":v["PolrAPIHostname"].as_str().unwrap_or("https://example.org/api/v2/action/shorten"),
                "APIKey":secret(&v["PolrAPIKey"]),"UseAPIv1":v["PolrUseAPIv1"]==true,"IsSecret":v["PolrIsSecret"]==true,
                "RequiresKey":present(&v["PolrAPIKey"])})
            }
            Self::Kutt => {
                let k = &v["KuttSettings"];
                json!({"Server":k["Host"].as_str().filter(|s|!s.is_empty()).unwrap_or("https://kutt.it"),
                    "APIKey":secret(&k["APIKey"]),"Reuse":k["Reuse"]==true,"Domain":secret(&k["Domain"]),
                    "Password":secret(&k["Password"]),"RequiresPassword":present(&k["Password"])})
            }
            Self::Bitly => {
                json!({"AccessToken":secret(&v["BitlyOAuth2Info"]["Token"]["access_token"]),"Domain":secret(&v["BitlyDomain"])})
            }
            _ => json!({}),
        };
        data["Name"] = self.title().into();
        data["RustXService"] = self.key().into();
        Profile(data)
    }
    pub fn endpoint(self, p: &Profile) -> Result<Url> {
        let server = match self {
            Self::Bitly => "https://api-ssl.bitly.com/v4/shorten",
            Self::IsGd => "https://is.gd/create.php",
            Self::Vgd => "https://v.gd/create.php",
            Self::TinyUrl => "https://tinyurl.com/api-create.php",
            _ => p.field("Server").trim(),
        };
        let prefixed;
        let raw = if server.contains("://") {
            server
        } else {
            prefixed = format!("https://{server}");
            &prefixed
        };
        let invalid = tr!(
            "Check the shortener's HTTPS address",
            "Проверьте адрес HTTPS сокращателя"
        );
        let mut url = Url::parse(raw).context(invalid)?;
        ensure!(
            url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
                && url.query().is_none()
                && (url.scheme() == "https"
                    || (url.scheme() == "http"
                        && matches!(url.host_str(), Some("127.0.0.1" | "[::1]")))),
            invalid
        );
        if self == Self::Kutt {
            url.path_segments_mut()
                .map_err(|_| anyhow::anyhow!(invalid))?
                .pop_if_empty()
                .extend(["api", "v2", "links"]);
        }
        Ok(url)
    }
    fn ready(self, p: &Profile) -> bool {
        let has = |k: &str| !secret(&p.0[k]).trim().is_empty();
        match self {
            Self::Yourls => has("Signature") || (has("Username") && has("Password")),
            Self::Kutt => has("APIKey") && (p.0["RequiresPassword"] != true || has("Password")),
            Self::Bitly => has("AccessToken"),
            Self::ZeroWidth => p.0["RequiresKey"] != true || has("AccessToken"),
            Self::Polr => p.0["RequiresKey"] != true || has("APIKey"),
            _ => true,
        }
    }
    pub fn label(self, p: &Profile) -> &'static str {
        if !self.ready(p) {
            tr!("Enter credentials", "Укажите ключи доступа")
        } else {
            tr!("URL shortener", "Сокращение ссылок")
        }
    }
    fn request(self, client: &Client, p: &Profile, input: &str) -> Result<RequestBuilder> {
        ensure!(self.ready(p), self.label(p));
        let url = self.endpoint(p)?;
        let json_post = |data: Value| {
            client
                .post(url.clone())
                .header("Content-Type", "application/json")
                .body(data.to_string())
        };
        let opt = |key: &str| secret(&p.0[key]);
        Ok(match self {
            Self::ZeroWidth => {
                ensure!(
                    input.encode_utf16().count() <= 500,
                    tr!(
                        "Use a URL up to 500 characters",
                        "Ссылка должна быть не длиннее 500 символов"
                    )
                );
                let req = json_post(json!({"url":input}));
                if opt("AccessToken").is_empty() {
                    req
                } else {
                    req.bearer_auth(opt("AccessToken"))
                }
            }
            Self::Yourls => {
                let mut form = vec![("url", input), ("action", "shorturl"), ("format", "simple")];
                if !opt("Signature").is_empty() {
                    form.push(("signature", opt("Signature")))
                } else {
                    form.extend([("username", opt("Username")), ("password", opt("Password"))]);
                }
                client.post(url).form(&form)
            }
            Self::Kutt => {
                let mut data = json!({"target":input,"reuse":p.0["Reuse"]==true});
                if !opt("Domain").is_empty() {
                    data["domain"] = opt("Domain").into();
                }
                if !opt("Password").is_empty() {
                    data["password"] = opt("Password").into();
                }
                json_post(data).header("X-API-Key", opt("APIKey"))
            }
            Self::Polr => {
                let legacy = p.0["UseAPIv1"] == true;
                let mut params = vec![("url", input)];
                if !opt("APIKey").is_empty() {
                    params.push((if legacy { "apikey" } else { "key" }, opt("APIKey")));
                }
                if legacy {
                    params.push(("action", "shorten"));
                } else if p.0["IsSecret"] == true {
                    params.push(("is_secret", "true"));
                }
                client.get(url).query(&params)
            }
            Self::Bitly => {
                let mut data = json!({"long_url":input});
                if !opt("Domain").is_empty() {
                    data["domain"] = opt("Domain").into();
                }
                json_post(data).bearer_auth(opt("AccessToken"))
            }
            Self::IsGd | Self::Vgd => client
                .get(url)
                .query(&[("format", "simple"), ("url", input)]),
            Self::TinyUrl => client.get(url).query(&[("url", input)]),
        })
    }
    pub fn send(self, p: &Profile, input: &str) -> Result<String> {
        upload::check_url(input)?;
        let client = Client::builder()
            .user_agent("RustX")
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()?;
        let res = self
            .request(&client, p, input)?
            .send()
            .map_err(|e| e.without_url())?;
        let status = res.status();
        ensure!(
            status.is_success(),
            tr_format!(
                "Shortener returned {status}",
                "Ошибка сокращателя · {status}"
            )
        );
        let mut body = String::new();
        res.take(65537).read_to_string(&mut body)?;
        let invalid = tr!(
            "Shortener returned no valid link",
            "Сокращатель не вернул ссылку"
        );
        ensure!(body.len() <= 65536, invalid);
        let data: Value;
        let link = if self == Self::ZeroWidth {
            return Self::zero_width_result(&body, &self.endpoint(p)?);
        } else if matches!(self, Self::Kutt | Self::Bitly) {
            data = serde_json::from_str(&body).context(invalid)?;
            data["link"].as_str().context(invalid)?
        } else {
            body.trim()
        };
        upload::check_url(link).context(invalid)?;
        Ok(link.to_owned())
    }

    fn zero_width_result(body: &str, endpoint: &Url) -> Result<String> {
        let invalid = tr!(
            "Invalid Zero Width Shortener result",
            "Некорректный ответ Zero Width Shortener"
        );
        let data: Value = serde_json::from_str(body).context(invalid)?;
        let public = endpoint.host_str() == Some("api.zws.im");
        let link = match data["url"].as_str().filter(|s| !s.is_empty()) {
            Some(url) => url.to_owned(),
            None if public => {
                let path = data["short"]
                    .as_str()
                    .filter(|s| !s.is_empty() && !s.contains(['/', '?', '#', '\\']))
                    .context(invalid)?;
                format!("https://zws.im/{path}")
            }
            None => anyhow::bail!(invalid),
        };
        upload::check_url(&link).context(invalid)?;
        let url = Url::parse(&link).context(invalid)?;
        ensure!(
            url.scheme() == "https"
                && url.path() != "/"
                && (!public || (url.host_str() == Some("zws.im") && url.port().is_none())),
            invalid
        );
        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upload::{Session, Source};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };
    const INPUT: &str = "https://host.invalid/data?a=1&b=2#part";
    #[test]
    fn shortener_accounts_and_templates() {
        let raw = json!({"YourlsSignature":"$DPAPIEncrypted$x","YourlsAPIURL":"https://links.invalid/yourls-api.php",
            "BitlyOAuth2Info":{"Token":{"access_token":"abc","refresh_token":"never-store"},"Client_Secret":"never-store"},
            "BitlyDomain":"s.invalid","KuttSettings":{"Host":"k.invalid/prefix/","APIKey":"test","Password":"$DPAPIEncrypted$x"}});
        for kind in ALL {
            let p = kind.profile(&raw);
            assert!(
                p.links_only()
                    && p.supports("shorten")
                    && !p.supports("text")
                    && !p.supports("img")
            );
            assert!(!p.json().contains("DPAPIEncrypted") && !p.json().contains("never-store"));
            assert!(
                Session::default()
                    .send(&p, Source::Text(INPUT, None))
                    .is_err()
            );
            let request = kind.request(&Client::new(), &p, INPUT);
            if matches!(kind, Shortener::Yourls | Shortener::Kutt) {
                assert!(request.is_err());
                continue;
            }
            let r = request.unwrap().build().unwrap();
            if kind == Shortener::ZeroWidth {
                assert_eq!(r.url().as_str(), "https://api.zws.im/");
                assert!(!r.headers().contains_key("Authorization"));
                let data: Value =
                    serde_json::from_slice(r.body().unwrap().as_bytes().unwrap()).unwrap();
                assert_eq!(data, json!({"url":INPUT}));
            } else if kind == Shortener::Bitly {
                assert_eq!(r.url().as_str(), "https://api-ssl.bitly.com/v4/shorten");
                assert_eq!(r.headers()["Authorization"], "Bearer abc");
                let data: Value =
                    serde_json::from_slice(r.body().unwrap().as_bytes().unwrap()).unwrap();
                assert_eq!(data, json!({"long_url":INPUT,"domain":"s.invalid"}));
            } else {
                assert!(r.url().query_pairs().any(|(k, v)| k == "url" && v == INPUT));
            }
        }
        for bad in [
            "http://public.invalid",
            "https://a:b@host.invalid",
            "https://bad.invalid/?token=x",
            "file:///etc",
        ] {
            let p = Profile(json!({"RustXService":"YOURLS","Server":bad}));
            assert!(p.endpoint().is_err());
        }
    }
    #[test]
    fn zero_width_accounts_preserve_selected_hosts_and_validate_the_recipient() {
        let kind = Shortener::ZeroWidth;
        let raw = json!({"ZeroWidthShortenerToken":"$DPAPIEncrypted$test","ZeroWidthShortenerURL":"https://short.example.org/go"});
        let mut p = kind.profile(&raw);
        assert_eq!(p.host(), "short.example.org");
        assert!(!kind.ready(&p));
        p.0["AccessToken"] = "sample".into();
        let req = kind
            .request(&Client::new(), &p, INPUT)
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.headers()["Authorization"], "Bearer sample");
        assert!(kind.request(&Client::new(), &p, &"x".repeat(501)).is_err());
        let example = r#"{"short":"example"}"#;
        assert!(Shortener::zero_width_result(example, req.url()).is_err());
        let public = kind.profile(&Value::Null).endpoint().unwrap();
        assert_eq!(
            Shortener::zero_width_result(example, &public).unwrap(),
            "https://zws.im/example"
        );
        for invalid in [
            r#"{"url":"https://zws.im.other.org/abc"}"#,
            r#"{"short":"//example.org"}"#,
            r#"{"url":"http://zws.im/a"}"#,
        ] {
            assert!(Shortener::zero_width_result(invalid, &public).is_err());
        }
    }
    #[test]
    fn loopback_shorteners_and_text_file_routes() {
        for case in 0..8 {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let data = match case {
                0 => {
                    json!({"RustXService":"YOURLS","Server":format!("{origin}/yourls-api.php"),"Signature":"sig&{input}"})
                }
                1 => {
                    json!({"RustXService":"Kutt","Server":format!("{origin}/sub"),"Password":"p{x}","Domain":"go.invalid","APIKey":"secret","Reuse":true})
                }
                2 | 3 => {
                    json!({"RustXService":"Polr","Server":format!("{origin}/api"),"UseAPIv1":case==3,"APIKey":"k#x","IsSecret":true})
                }
                4 => json!({"RequestURL":origin,"DestinationType":"FileUploader","Body":"Binary"}),
                5 => {
                    json!({"RequestURL":origin,"DestinationType":"FileUploader","Body":"MultipartFormData","FileFormName":"attachment"})
                }
                6 => {
                    json!({"RequestURL":origin,"DestinationType":"TextUploader","Body":"MultipartFormData","Arguments":{"note":"{input}"}})
                }
                _ => {
                    json!({"RustXService":"YOURLS","Server":origin,"Username":"alice","Password":"123"})
                }
            };
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut head).unwrap() > 0 && head.len() < 65536);
                }
                let n = head
                    .lines()
                    .filter_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok()
                    })
                    .next()
                    .unwrap_or(0);
                let mut body = vec![0; n];
                reader.read_exact(&mut body).unwrap();
                let output = if case == 1 {
                    r#"{"link":"https://s.invalid/a"}"#
                } else {
                    "https://s.invalid/a"
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    output.len(),
                    output
                )
                .unwrap();
                (head, String::from_utf8(body).unwrap())
            });
            let p = Profile(data);
            let text = "Привет {input}!\nline two";
            let result = if (4..=6).contains(&case) {
                assert!(p.supports("text"));
                Session::default()
                    .send(&p, Source::Text(text, Some("note.txt")))
                    .unwrap()
                    .url
            } else {
                Session::default().shorten(&p, INPUT).unwrap()
            };
            assert_eq!(result, "https://s.invalid/a");
            let (head, body) = server.join().unwrap();
            match case {
                0 => assert!(
                    body.contains("signature=sig%26%7Binput%7D")
                        && body.contains("%23part")
                        && !head.contains("sig&")
                ),
                1 => {
                    assert!(
                        head.starts_with("POST /sub/api/v2/links ")
                            && head.to_lowercase().contains("x-api-key: secret")
                    );
                    assert_eq!(
                        serde_json::from_str::<Value>(&body).unwrap(),
                        json!({"target":INPUT,"reuse":true,"domain":"go.invalid","password":"p{x}"})
                    );
                }
                2 => assert!(head.contains("key=k%23x") && head.contains("is_secret=true")),
                3 => assert!(
                    head.contains("apikey=k%23x")
                        && head.contains("action=shorten")
                        && !head.contains("is_secret")
                ),
                4 => assert_eq!(body, text),
                5 => assert!(
                    body.contains("name=\"attachment\"; filename=\"note.txt\"")
                        && body.contains(text)
                ),
                6 => assert!(
                    body.contains("name=\"note\"")
                        && body.contains(text)
                        && !body.contains("filename=")
                ),
                _ => assert!(body.contains("username=alice&password=123")),
            }
        }
    }
}
