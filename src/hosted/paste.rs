use super::*;
use serde::Serialize;

mod onetime;
mod privatebin;
mod upaste;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PasteHost {
    Pastebin,
    PasteEe,
    OneTimeSecret,
    Paste2,
    PrivateBin,
    Upaste,
}

const EXPOSURE: [&str; 3] = ["Public", "Unlisted", "Private"];
const EXPIRES: [&str; 7] = ["N", "M10", "H1", "D1", "W1", "W2", "M1"];
const BIN_TTL: [&str; 7] = ["N", "10M", "1H", "1D", "1W", "2W", "1M"];
const EE_TTL: [&str; 7] = [
    "never", "600", "3600", "86400", "604800", "1209600", "2592000",
];

fn option<'a>(v: &Value, choices: &'a [&str], default: &'a str) -> &'a str {
    if v.is_null() {
        return default;
    }
    let index = v.as_u64().or_else(|| v.as_str()?.parse().ok());
    choices
        .iter()
        .enumerate()
        .find_map(|(i, &s)| (index == Some(i as u64) || v == s).then_some(s))
        .unwrap_or("")
}

fn present(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

impl PasteHost {
    pub const ALL: [Self; 6] = [
        Self::PrivateBin,
        Self::Pastebin,
        Self::PasteEe,
        Self::OneTimeSecret,
        Self::Paste2,
        Self::Upaste,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Pastebin => "Pastebin",
            Self::PasteEe => "Paste_ee",
            Self::Upaste => "Upaste",
            Self::OneTimeSecret => "OneTimeSecret",
            Self::Paste2 => "Paste2",
            Self::PrivateBin => "PrivateBin",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Pastebin => "Pastebin",
            Self::PasteEe => "Paste.ee",
            Self::Upaste => "uPaste",
            Self::OneTimeSecret => "Onetime Secret",
            Self::Paste2 => "Paste2",
            Self::PrivateBin => "PrivateBin",
        }
    }

    pub fn configured(self, raw: &Value) -> bool {
        match self {
            Self::Pastebin => {
                let v = &raw["PastebinSettings"];
                present(&v["UserKey"])
                    || present(&v["Title"])
                    || present(&v["Username"])
                    || present(&v["TextFormat"]) && v["TextFormat"] != "text"
                    || option(&v["Exposure"], &EXPOSURE, "Unlisted") != "Unlisted"
                    || option(&v["Expiration"], &EXPIRES, "N") != "N"
                    || v["RawURL"] == true
            }
            Self::PasteEe => {
                present(&raw["Paste_eeUserKey"]) || raw["Paste_eeEncryptPaste"] == true
            }
            Self::OneTimeSecret => {
                present(&raw["OneTimeSecretAPIUsername"]) || present(&raw["OneTimeSecretAPIKey"])
            }
            Self::Paste2 => false,
            Self::Upaste => present(&raw["UpasteUserKey"]) || raw["UpasteIsPublic"] == true,
            Self::PrivateBin => privatebin::configured(&raw["PrivateBinSettings"]),
        }
    }

    pub fn profile(self, raw: &Value) -> Profile {
        let v = &raw["PastebinSettings"];
        let mut profile = match self {
            Self::Pastebin => json!({
                "Exposure":option(&v["Exposure"],&EXPOSURE,"Unlisted"),
                "Expiration":option(&v["Expiration"],&EXPIRES, if v.is_object() {"N"} else {"D1"}),
                "Title":v["Title"].as_str().unwrap_or_default(),
                "Syntax":v["TextFormat"].as_str().unwrap_or("text"),
                "UserKey":credential(&v["UserKey"]).trim(),
                "RequireUser":present(&v["UserKey"]) || present(&v["Username"]) || present(&v["Password"]),
                "RawURL":v["RawURL"]==true,
                "APIKey":""
            }),
            Self::PasteEe => json!({
                "Encrypted":raw.get("Paste_eeEncryptPaste").map(Value::as_bool).unwrap_or(Some(false)),
                "Syntax":"autodetect","Title":"",
                "Expiration":if raw.get("Paste_eeUserKey").is_some() || raw.get("Paste_eeEncryptPaste").is_some() {"N"} else {"D1"},
                "APIKey":credential(&raw["Paste_eeUserKey"]).trim()
            }),
            Self::OneTimeSecret => json!({
                "Username":credential(&raw["OneTimeSecretAPIUsername"]).trim(),
                "APIKey":credential(&raw["OneTimeSecretAPIKey"]).trim(),
                "RequireUser":self.configured(raw),
                "Region":"auto",
                "Expiration":"H1"
            }),
            Self::Paste2 => json!({"Syntax":"text","Title":""}),
            Self::Upaste => upaste::settings(raw),
            Self::PrivateBin => privatebin::settings(&raw["PrivateBinSettings"]),
        };
        profile["Name"] = self.title().into();
        profile["RustXService"] = self.key().into();
        Profile(profile)
    }

    pub(super) fn template(self, p: &Profile) -> Profile {
        if self == Self::PrivateBin {
            return privatebin::template(p);
        }
        let mut template = self.profile(&Value::Null);
        for key in [
            "Name",
            "Syntax",
            "Exposure",
            "Expiration",
            "RawURL",
            "Encrypted",
            "Region",
        ] {
            if template.0.get(key).is_some()
                && let Some(v) = p.0.get(key)
                && (v.is_string() || v.is_boolean())
            {
                template.0[key] = v.clone();
            }
        }
        if self == Self::Upaste && template.field("Exposure") == "Public" {
            template.0["Exposure"] = "Unlisted".into();
        }
        if self == Self::Pastebin {
            template.0["RequireUser"] =
                (p.0["RequireUser"] == true || present(&p.0["UserKey"])).into();
        } else if self == Self::OneTimeSecret {
            template.0["RequireUser"] = onetime::authenticated(p).into();
        }
        template
    }

    pub(super) fn endpoint(self, p: &Profile) -> Result<Url> {
        ensure!(
            self == Self::PrivateBin || p.0.get("Server").is_none(),
            bad_url()
        );
        let target = match self {
            Self::PrivateBin => return privatebin::endpoint(p),
            Self::Pastebin => "https://pastebin.com/api/api_post.php",
            Self::PasteEe => "https://api.paste.ee/v1/pastes",
            Self::OneTimeSecret => return onetime::endpoint(p),
            Self::Paste2 => "https://paste2.org/",
            Self::Upaste => "https://upaste.me/api/v2/paste",
        };
        web(target)
    }

    pub(super) fn missing(self, p: &Profile) -> Option<&'static str> {
        match self {
            Self::Paste2 => return None,
            Self::PrivateBin => return privatebin::missing(p),
            Self::OneTimeSecret if !onetime::authenticated(p) => return None,
            Self::OneTimeSecret if credential(&p.0["Username"]).trim().is_empty() => {
                return Some(tr!("Enter account email", "Укажите почту аккаунта"));
            }
            _ => {}
        }
        if credential(&p.0["APIKey"]).trim().is_empty() {
            return Some(if self == Self::Pastebin {
                tr!("Enter developer key", "Нужен ключ разработчика")
            } else {
                tr!("Enter API key", "Нужен API-ключ")
            });
        }
        if self == Self::Pastebin
            && (p.field("Exposure") == "Private"
                || p.0["RequireUser"] == true
                || present(&p.0["UserKey"]))
            && credential(&p.0["UserKey"]).trim().is_empty()
        {
            return Some(tr!("Enter user key", "Нужен ключ пользователя"));
        }
        None
    }

    pub(super) fn label(self, p: &Profile) -> &'static str {
        match self {
            Self::Pastebin | Self::Upaste => match p.field("Exposure") {
                "Public" => tr!("Public paste", "Публичный текст"),
                "Unlisted" => tr!("Anyone with link", "Доступ по ссылке"),
                "Private" => tr!("Private", "Только владелец"),
                _ => tr!("Choose visibility", "Выберите доступ"),
            },
            Self::PasteEe if p.0["Encrypted"] == true => {
                tr!("Encrypted link", "Ссылка с шифрованием")
            }
            Self::PasteEe => tr!("Anyone with link", "Доступ по ссылке"),
            Self::OneTimeSecret => tr!("One-time link", "Одноразовая ссылка"),
            Self::Paste2 => tr!("Public paste", "Публичный текст"),
            Self::PrivateBin => tr!("Encrypted locally", "Локальное шифрование"),
        }
    }

    fn expiration(self, p: &Profile) -> Result<&'static str> {
        let i = EXPIRES
            .iter()
            .position(|&s| s == p.field("Expiration"))
            .context(tr!("Choose an expiry", "Выберите срок хранения"))?;
        Ok(match self {
            Self::Pastebin => BIN_TTL[i],
            Self::PasteEe => EE_TTL[i],
            Self::Upaste => upaste::MINUTES[i],
            Self::OneTimeSecret | Self::Paste2 | Self::PrivateBin => anyhow::bail!(bad_url()),
        })
    }

    pub(super) fn check(self, p: &Profile) -> Result<()> {
        match self {
            Self::OneTimeSecret => return onetime::check(p),
            Self::PrivateBin => return privatebin::check(p),
            Self::Pastebin | Self::PasteEe | Self::Upaste => {
                self.expiration(p)?;
            }
            Self::Paste2 => {}
        }
        let syntax = p.field("Syntax");
        ensure!(
            syntax.is_empty() || valid_id(syntax),
            tr!("Check syntax name", "Проверьте код подсветки")
        );
        let limit = if self == Self::Upaste { 64 } else { 128 };
        ensure!(
            p.field("Title").chars().count() <= limit
                && !p.field("Title").chars().any(char::is_control),
            tr_format!(
                "Use a one-line title up to {limit} characters",
                "Название до {limit} символов в одну строку"
            )
        );
        match self {
            Self::OneTimeSecret | Self::Paste2 | Self::PrivateBin => {}
            Self::Upaste => upaste::check(p)?,
            Self::Pastebin => ensure!(
                EXPOSURE.contains(&p.field("Exposure"))
                    && p.0["RequireUser"].is_boolean()
                    && p.0["RawURL"].is_boolean(),
                tr!(
                    "Choose Pastebin visibility",
                    "Выберите доступ к тексту Pastebin"
                )
            ),
            Self::PasteEe => ensure!(
                p.0["Encrypted"].is_boolean(),
                tr!(
                    "Choose a Paste.ee link type",
                    "Выберите тип ссылки Paste.ee"
                )
            ),
        }
        Ok(())
    }

    fn request(
        self,
        client: &Client,
        p: &Profile,
        base: Url,
        text: &str,
    ) -> Result<RequestBuilder> {
        let syntax = p.field("Syntax");
        let title = p.field("Title");
        let request = client.post(base);
        Ok(match self {
            Self::OneTimeSecret => return onetime::request(request, p, text),
            Self::Upaste => return upaste::request(request, p, text),
            Self::PrivateBin => anyhow::bail!(bad_url()),
            Self::Paste2 => request.form(&[
                ("code", text),
                ("lang", if syntax.is_empty() { "text" } else { syntax }),
                ("description", title),
                ("parent", ""),
            ]),
            Self::Pastebin => {
                let privacy = match p.field("Exposure") {
                    "Public" => "0",
                    "Unlisted" => "1",
                    "Private" => "2",
                    _ => anyhow::bail!(bad_url()),
                };
                let mut fields = vec![
                    ("api_option", "paste"),
                    ("api_dev_key", secret(p, "APIKey")?),
                    ("api_paste_code", text),
                    ("api_paste_private", privacy),
                    ("api_paste_expire_date", self.expiration(p)?),
                ];
                if !title.is_empty() {
                    fields.push(("api_paste_name", title));
                }
                if !syntax.is_empty() {
                    fields.push(("api_paste_format", syntax));
                }
                if privacy == "2" || p.0["RequireUser"] == true || present(&p.0["UserKey"]) {
                    fields.push(("api_user_key", secret(p, "UserKey")?));
                }
                request.form(&fields)
            }
            Self::PasteEe => {
                #[derive(Serialize)]
                struct Section<'a> {
                    name: &'a str,
                    syntax: &'a str,
                    contents: &'a str,
                }
                #[derive(Serialize)]
                struct Paste<'a> {
                    encrypted: bool,
                    description: &'a str,
                    expiration: &'a str,
                    sections: [Section<'a>; 1],
                }
                let mut token = reqwest::header::HeaderValue::from_str(secret(p, "APIKey")?)
                    .context(tr!("Check the API key", "Проверьте API-ключ"))?;
                token.set_sensitive(true);
                request.header("X-Auth-Token", token).json(&Paste {
                    encrypted: p.0["Encrypted"] == true,
                    description: title,
                    expiration: self.expiration(p)?,
                    sections: [Section {
                        name: "",
                        syntax: if syntax.is_empty() {
                            "autodetect"
                        } else {
                            syntax
                        },
                        contents: text,
                    }],
                })
            }
        })
    }

    fn result(self, p: &Profile, data: &[u8]) -> Result<Url> {
        match self {
            Self::OneTimeSecret => onetime::result(p, data),
            Self::Upaste => upaste::result(p, data),
            Self::PrivateBin => anyhow::bail!(bad_reply()),
            Self::Paste2 => {
                let location = std::str::from_utf8(data).context(bad_reply())?;
                let id = location
                    .strip_prefix("https://paste2.org/")
                    .or_else(|| location.strip_prefix('/'))
                    .filter(|s| valid_id(s))
                    .context(bad_reply())?;
                link_url(&format!("https://paste2.org/{id}"))
            }
            Self::Pastebin => {
                let text = std::str::from_utf8(data).context(bad_reply())?.trim();
                let id = text
                    .strip_prefix("https://pastebin.com/")
                    .filter(|s| valid_id(s))
                    .context(tr!(
                        "Pastebin rejected the paste. Check keys and limits.",
                        "Pastebin отклонил текст. Проверьте ключи и лимиты."
                    ))?;
                let prefix = if p.0["RawURL"] == true { "raw/" } else { "" };
                link_url(&format!("https://pastebin.com/{prefix}{id}"))
            }
            Self::PasteEe => {
                let reply: Value =
                    serde_json::from_slice(data).map_err(|_| anyhow::anyhow!(bad_reply()))?;
                let id = reply["id"]
                    .as_str()
                    .filter(|s| valid_id(s))
                    .context(bad_reply())?;
                let raw = reply["link"].as_str().context(bad_reply())?;
                let url = Url::parse(raw).context(bad_reply())?;
                ensure!(
                    reply["success"] != false
                        && raw.len() <= 8192
                        && url.scheme() == "https"
                        && matches!(url.host_str(), Some("paste.ee" | "pastee.dev"))
                        && url.port().is_none()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.path() == format!("/p/{id}")
                        && url.query().is_none()
                        && (url.fragment().is_none() || p.0["Encrypted"] == true),
                    bad_reply()
                );
                Ok(url)
            }
        }
    }

    pub(super) fn send(
        self,
        client: &Client,
        p: &Profile,
        base: Url,
        source: Source<'_>,
    ) -> Result<Url> {
        let (limit, size_error) = if self == Self::PrivateBin {
            (
                1 << 20,
                tr!(
                    "Use up to 1 MiB of UTF-8 text for PrivateBin",
                    "Для PrivateBin выберите до 1 МиБ текста UTF-8"
                ),
            )
        } else if self == Self::OneTimeSecret {
            // Four bytes per UTF-8 scalar at most. Check the character count before posting.
            (4 * onetime::MAX_CHARS as u64, onetime::size_error())
        } else {
            (
                8 << 20,
                tr!(
                    "Choose up to 8 MB of UTF-8 text",
                    "Выберите текст UTF-8 до 8 МБ"
                ),
            )
        };
        let mut content = String::new();
        let text = match source {
            Source::Text(text, _) => text,
            Source::File(..) => {
                let file = Content::new(source)?;
                ensure!(file.mime == "text/plain" && file.len <= limit, size_error);
                file.reader
                    .take(limit + 1)
                    .read_to_string(&mut content)
                    .context(size_error)?;
                &content
            }
        };
        ensure!(!text.is_empty() && text.len() as u64 <= limit, size_error);
        if self == Self::PrivateBin {
            return privatebin::send(client, p, base, text);
        }
        let request = self.request(client, p, base, text)?;
        if self == Self::Paste2 {
            // Paste2 returns the new paste in Location. Never follow it with the original body.
            let reply = request.send().map_err(|e| e.without_url()).context(tr!(
                "Cannot reach Paste2",
                "Не удалось подключиться к Paste2"
            ))?;
            ensure!(matches!(reply.status().as_u16(), 302 | 303), bad_reply());
            return self.result(
                p,
                reply
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .context(bad_reply())?
                    .as_bytes(),
            );
        }
        if self == Self::Upaste {
            let reply = upaste::response(request)?;
            return upaste::accepted(p, reply);
        }
        let mut data = Vec::new();
        let reply = response(request)?;
        reply.take(8193).read_to_end(&mut data)?;
        ensure!(data.len() <= 8192, bad_reply());
        self.result(p, &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PasteHost::{OneTimeSecret, Paste2, PasteEe, Pastebin};

    fn request(host: PasteHost, p: &Profile, text: &str) -> reqwest::blocking::Request {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        p.validate().unwrap();
        assert_eq!(host.missing(p), None);
        host.check(p).unwrap();
        host.request(&client, p, host.endpoint(p).unwrap(), text)
            .unwrap()
            .build()
            .unwrap()
    }

    #[test]
    fn pastebin_keeps_private_access_raw_url_and_expiration() {
        let mut p = Pastebin.profile(&json!({"PastebinSettings":{
            "Username":"old-name","Password":"old-password","UserKey":"user-test",
            "Exposure":2,"Expiration":5,"RawURL":true,"Title":"My log","TextFormat":"rust"
        }}));
        assert!(!p.json().contains("old-"));
        assert!(p.supports("text") && !p.supports("img") && !p.supports("file"));
        assert!(Pastebin.missing(&p).is_some());
        p.0["APIKey"] = "developer-test".into();
        let text = "строка & one = two\n+more";
        let req = request(Pastebin, &p, text);
        assert_eq!(req.url().as_str(), "https://pastebin.com/api/api_post.php");
        let body = std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(body.contains("api_dev_key=developer-test"));
        assert!(body.contains("api_user_key=user-test"));
        assert!(body.contains("api_paste_expire_date=2W"));
        assert!(body.contains("api_paste_format=rust"));
        assert!(body.contains("api_paste_private=2"));
        assert!(body.contains("api_paste_name=My+log"));
        assert!(body.contains("%26+one+%3D+two%0A%2Bmore"));
        assert_eq!(
            Pastebin
                .result(&p, b"https://pastebin.com/aB123\n")
                .unwrap()
                .as_str(),
            "https://pastebin.com/raw/aB123"
        );
        p.0["UserKey"] = "".into();
        assert!(Pastebin.missing(&p).is_some());
    }

    #[test]
    fn pastee_posts_sections_with_token_outside_the_url_and_body() {
        let mut p =
            PasteEe.profile(&json!({"Paste_eeUserKey":"token-test","Paste_eeEncryptPaste":true}));
        assert_eq!(PasteEe.expiration(&p).unwrap(), "never");
        p.0["Expiration"] = "H1".into();
        let req = request(PasteEe, &p, "a\nb");
        assert_eq!(req.url().as_str(), "https://api.paste.ee/v1/pastes");
        assert_eq!(req.headers()["x-auth-token"], "token-test");
        assert!(req.headers()["x-auth-token"].is_sensitive());
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"expiration":"3600","encrypted":true,"description":"","sections":[
                {"contents":"a\nb","name":"","syntax":"autodetect"}
            ]})
        );
        for link in ["https://paste.ee/p/abc", "https://pastee.dev/p/abc#key"] {
            let data = json!({"id":"abc","link":link}).to_string();
            assert_eq!(PasteEe.result(&p, data.as_bytes()).unwrap().as_str(), link);
        }
    }

    #[test]
    fn onetime_import_keeps_account_and_template_never_falls_back_to_guest() {
        let raw = json!({"OneTimeSecretAPIUsername":"user@example.org","OneTimeSecretAPIKey":"token-sample"});
        assert!(Hosted::config(&raw) && OneTimeSecret.configured(&raw));
        let mut p = OneTimeSecret.profile(&raw);
        p.0["Region"] = "eu".into();
        p.0["Expiration"] = "M10".into();
        let req = request(OneTimeSecret, &p, "секрет &\nтест");
        assert_eq!(
            req.url().as_str(),
            "https://eu.onetimesecret.com/api/v2/secret/conceal"
        );
        let auth = &req.headers()["authorization"];
        assert!(auth.is_sensitive() && auth.to_str().unwrap().starts_with("Basic "));
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"secret":{"secret":"секрет &\nтест","ttl":600}})
        );
        let template = OneTimeSecret.template(&p);
        assert!(!template.json().contains("token-sample") && !template.json().contains("user@"));
        assert_eq!(template.field("Region"), "eu");
        assert_eq!(template.field("Expiration"), "M10");
        assert!(OneTimeSecret.missing(&template).is_some());
        for raw in [
            json!({"OneTimeSecretAPIUsername":"user@example.org"}),
            json!({"OneTimeSecretAPIKey":"token-sample"}),
            json!({"OneTimeSecretAPIUsername":"user@example.org","OneTimeSecretAPIKey":"$DPAPIEncrypted$test"}),
        ] {
            let p = OneTimeSecret.profile(&raw);
            assert!(!p.json().contains("DPAPI"));
            assert!(OneTimeSecret.missing(&p).is_some());
        }
        p.0["Region"] = "example.invalid".into();
        assert!(p.validate().is_err());
        p.0["Region"] = "ca".into();
        p.0["Expiration"] = "N".into();
        assert!(OneTimeSecret.check(&p).is_err());
    }

    #[test]
    fn onetime_limits_utf8_characters_before_upload() {
        let client = Client::new();
        let p = OneTimeSecret.profile(&Value::Null);
        let endpoint = OneTimeSecret.endpoint(&p).unwrap();
        let mut text = "я".repeat(onetime::MAX_CHARS);
        assert!(
            OneTimeSecret
                .request(&client, &p, endpoint.clone(), &text)
                .is_ok()
        );
        text.push('а');
        assert!(OneTimeSecret.request(&client, &p, endpoint, &text).is_err());
    }

    #[test]
    fn onetime_guest_returns_only_the_recipient_link_on_the_selected_region() {
        let mut p = OneTimeSecret.profile(&Value::Null);
        let req = request(OneTimeSecret, &p, "sample");
        assert!(!req.headers().contains_key("authorization"));
        assert_eq!(req.url().host_str(), Some("onetimesecret.com"));
        let body =
            br#"{"record":{"secret":{"identifier":"abc123"},"receipt":{"identifier":"private"}}}"#;
        for (region, link) in [
            ("auto", "https://onetimesecret.com/secret/abc123"),
            ("uk", "https://uk.onetimesecret.com/secret/abc123"),
        ] {
            p.0["Region"] = region.into();
            let url = OneTimeSecret.result(&p, body).unwrap();
            assert_eq!(url.as_str(), link);
            assert!(PasteHost::private_link(url.as_str()));
        }
        for link in [
            "https://notonetimesecret.com/secret/abc123",
            "https://onetimesecret.com.example.org/secret/x",
            "https://other.invalid/?url=onetimesecret.com",
        ] {
            assert!(!PasteHost::private_link(link));
        }
        for record in [
            json!({"receipt":{"identifier":"private"}}),
            json!({"secret":{"identifier":"private"},"receipt":{"identifier":"private"}}),
            json!({"secret":{"identifier":"../private"}}),
            json!({"secret":{"identifier":"private","is_truncated":true}}),
        ] {
            let data = json!({"record":record}).to_string();
            let error = OneTimeSecret
                .result(&p, data.as_bytes())
                .unwrap_err()
                .to_string();
            assert!(!error.contains("private"));
        }
    }

    #[test]
    fn paste2_posts_public_form_and_accepts_only_its_own_paste_locations() {
        let mut p = Paste2.profile(&Value::Null);
        p.0["Title"] = "Build log".into();
        p.0["Syntax"] = "rust".into();
        let req = request(Paste2, &p, "a & b");
        assert_eq!(req.url().as_str(), "https://paste2.org/");
        assert!(!req.headers().contains_key("authorization"));
        assert_eq!(
            req.body().unwrap().as_bytes().unwrap(),
            b"code=a+%26+b&lang=rust&description=Build+log&parent="
        );
        let template = Paste2.template(&p);
        assert_eq!(template.field("Syntax"), "rust");
        assert!(template.field("Title").is_empty());
        for loc in ["/abc123", "https://paste2.org/abc123"] {
            assert_eq!(
                Paste2.result(&p, loc.as_bytes()).unwrap().as_str(),
                "https://paste2.org/abc123"
            );
        }
        for loc in [
            "/",
            "//evil.invalid",
            "http://paste2.org/id",
            "https://paste2.org.evil.invalid/id",
            "/id?secret",
            "/../id",
        ] {
            assert!(Paste2.result(&p, loc.as_bytes()).is_err());
        }
    }

    #[test]
    fn protected_accounts_and_templates_never_fall_back_to_guest() {
        let raw = json!({"PastebinSettings":{"UserKey":"$DPAPIEncrypted$test","Exposure":"Unlisted","Expiration":"M10"},
            "Paste_eeUserKey":"$DPAPIEncrypted$test","Paste_eeEncryptPaste":true});
        for host in [Pastebin, PasteEe] {
            let mut profile = host.profile(&raw);
            assert!(!profile.json().contains("DPAPI"));
            assert!(host.missing(&profile).is_some());
            profile.0["APIKey"] = "key-sample".into();
            if host == Pastebin {
                assert!(host.missing(&profile).is_some());
                profile.0["UserKey"] = "user-sample".into();
                assert_eq!(host.expiration(&profile).unwrap(), "10M");
            }
            profile.0["Title"] = "title-sample".into();
            profile.0["Headers"] = json!({"X-Token":"header-sample"});
            assert_eq!(host.missing(&profile), None);
            let template = Hosted::Paste(host).template(&profile);
            assert!(!template.json().contains("-sample"));
            assert_eq!(template.0["RequireUser"], profile.0["RequireUser"]);
            assert_eq!(template.0["Encrypted"], profile.0["Encrypted"]);
            assert!(host.missing(&template).is_some());
            assert_eq!(host.template(&template).0, template.0);
            template.validate().unwrap();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("template.json");
            template.export(&path).unwrap();
            let (cfg, _) = crate::config::Config::default().import(&path).unwrap();
            assert_eq!(cfg.profiles[0].0, template.0);
            assert!(!cfg.auto);
        }
    }

    #[test]
    fn rejects_redirects_unrecognized_settings_and_error_echoes() {
        let mut bin = Pastebin.profile(&json!({"PastebinSettings":{"Exposure":"Unknown"}}));
        assert!(Pastebin.check(&bin).is_err());
        bin.0["Server"] = "https://example.invalid".into();
        assert!(bin.validate().is_err());
        for body in [
            "Bad API request, key-sample",
            "https://pastebin.com/key-sample?x=y",
            "https://pastebin.com.evil.example/key-sample",
        ] {
            let error = Pastebin
                .result(&bin, body.as_bytes())
                .unwrap_err()
                .to_string();
            assert!(!error.contains("key-sample"));
        }
        let ee = PasteEe.profile(&Value::Null);
        for link in [
            "https://other.invalid/p/id",
            "https://paste.ee/p/other",
            "https://paste.ee/p/id?key=x",
            "http://paste.ee/p/id",
        ] {
            let data = json!({"id":"id","link":link}).to_string();
            assert!(PasteEe.result(&ee, data.as_bytes()).is_err());
        }
    }

    #[test]
    fn import_only_creates_factory_pastes_when_selected_and_keeps_shortcut_routes() {
        let raw = json!({"PastebinSettings":{"Exposure":"Unlisted","Expiration":"N","TextFormat":"text","RawURL":false},
            "Paste_eeUserKey":"","Paste_eeEncryptPaste":false});
        assert!(!Pastebin.configured(&raw) && !PasteEe.configured(&raw));
        let dir = tempfile::tempdir().unwrap();
        let app = json!({"DefaultTaskSettings":{"TextDestination":"Pastebin"}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"F8"},"TaskSettings":{
            "Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"Paste_ee"
        }}]});
        for (name, doc) in [
            ("ApplicationConfig", app),
            ("UploadersConfig", raw),
            ("HotkeysConfig", keys),
        ] {
            std::fs::write(dir.path().join(format!("{name}.json")), doc.to_string()).unwrap();
        }
        let (cfg, _) = crate::config::Config::default().import(dir.path()).unwrap();
        assert_eq!(cfg.profiles.len(), 2);
        assert_eq!(
            cfg.profiles[cfg.text.unwrap()].field("RustXService"),
            "Pastebin"
        );
        assert_eq!(
            cfg.profiles[cfg.keys[0].profile.unwrap()].field("RustXService"),
            "Paste_ee"
        );
        assert!(!cfg.auto);
    }
}
