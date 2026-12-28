use crate::{
    cloud::Content,
    config::Profile,
    upload::{Related, Source, Uploaded},
};
use anyhow::{Context, Result, ensure};
use reqwest::{
    Url,
    blocking::{Body, Client, RequestBuilder, Response, multipart},
};
use serde_json::{Value, json};
use std::io::Read;

mod file_links;
mod media;
mod paste;
mod photos;
mod public;
mod puush;
mod settings;
pub(crate) mod storage;
pub use paste::PasteHost;
pub use public::PublicHost;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hosted {
    Paste(PasteHost),
    Public(PublicHost),
    Immich,
    Plik,
    OwnCloud,
    Seafile,
    Chevereto,
    Pomf,
    Hastebin,
}

pub const PROVIDERS: [Hosted; 7] = [
    Hosted::OwnCloud,
    Hosted::Seafile,
    Hosted::Chevereto,
    Hosted::Pomf,
    Hosted::Hastebin,
    Hosted::Immich,
    Hosted::Plik,
];

fn credential(value: &Value) -> &str {
    value
        .as_str()
        .filter(|s| !s.starts_with("$DPAPIEncrypted$"))
        .unwrap_or_default()
}

impl Hosted {
    pub fn name(self) -> &'static str {
        match self {
            Self::Public(host) => host.key(),
            Self::Paste(host) => host.key(),
            Self::OwnCloud => "OwnCloud",
            Self::Seafile => "Seafile",
            Self::Chevereto => "Chevereto",
            Self::Pomf => "Pomf",
            Self::Hastebin => "Hastebin",
            Self::Immich => "Immich",
            Self::Plik => "Plik",
        }
    }

    pub fn of(p: &Profile) -> Option<Self> {
        if p.0.get("RequestURL").is_some() {
            return None;
        }
        PROVIDERS
            .into_iter()
            .find(|provider| provider.name() == p.field("RustXService"))
            .or_else(|| {
                PasteHost::ALL
                    .into_iter()
                    .find(|host| host.key() == p.field("RustXService"))
                    .map(Self::Paste)
            })
            .or_else(|| PublicHost::of(p).map(Self::Public))
    }

    pub fn accepts(self, kind: &str) -> bool {
        match self {
            Self::Public(host) => host.accepts(kind),
            Self::Hastebin | Self::Paste(_) => kind == "text",
            Self::Chevereto => kind == "img",
            Self::Immich => matches!(kind, "img" | "file"),
            _ => matches!(kind, "file" | "text" | "img"),
        }
    }

    pub fn label(self, p: &Profile) -> &'static str {
        if let Some(reason) = self.missing_access(p) {
            return reason;
        }
        match self {
            Self::Public(host) => host.label(p),
            Self::Paste(host) => host.label(p),
            Self::Seafile if p.0["Encrypted"] == true => tr!(
                "Encrypted library unsupported",
                "Шифрованная библиотека не поддерживается"
            ),
            Self::Plik if p.0["IsSecured"] == true => tr!("Password link", "Ссылка с паролем"),
            Self::Plik if p.0["OneShot"] == true => tr!("One download", "Одно скачивание"),
            Self::Immich if p.0["Share"] == true && p.0["ShowMetadata"] == true => tr!(
                "Public link with metadata",
                "Публичная ссылка с метаданными"
            ),
            Self::Immich | Self::Seafile | Self::OwnCloud if p.0["Share"] != true => {
                tr!("Account access", "Доступ по аккаунту")
            }
            Self::Seafile if !p.field("SharePassword").is_empty() => {
                tr!("Password link", "Ссылка с паролем")
            }
            _ => tr!("Public link", "Публичная ссылка"),
        }
    }

    fn server(self, v: &Value) -> &str {
        let field = match self {
            Self::Public(_) | Self::Paste(_) => return "",
            Self::OwnCloud => &v["OwnCloudHost"],
            Self::Seafile => &v["SeafileAPIURL"],
            Self::Chevereto => &v["CheveretoUploader"]["UploadURL"],
            Self::Pomf => &v["PomfUploader"]["UploadURL"],
            Self::Hastebin => &v["HastebinCustomDomain"],
            Self::Immich => &v["ImmichURL"],
            Self::Plik => &v["PlikSettings"]["URL"],
        };
        field.as_str().unwrap_or_default().trim()
    }

    pub fn config(v: &Value) -> bool {
        PROVIDERS.iter().any(|p| !p.server(v).is_empty())
            || v.get("VgymeUserKey").is_some()
            || v.get("ImgFishSettings").is_some()
            || v.get("SulAPIKey").is_some()
            || v.get("LithiioSettings").is_some()
            || v.get("PuushAPIKey").is_some()
            || v.get("ImageShackSettings").is_some()
            || v.get("FlickrOAuthInfo").is_some()
            || v.get("FlickrSettings").is_some()
            || v.get("PastebinSettings").is_some()
            || v.get("PrivateBinSettings").is_some()
            || v.get("Paste_eeUserKey").is_some()
            || v.get("Paste_eeEncryptPaste").is_some()
            || v.get("UpasteUserKey").is_some()
            || v.get("UpasteIsPublic").is_some()
            || v.get("OneTimeSecretAPIUsername").is_some()
            || v.get("OneTimeSecretAPIKey").is_some()
    }

    pub fn accounts(v: &Value, uses_hastebin: bool) -> impl Iterator<Item = (Self, Profile)> {
        PROVIDERS.into_iter().filter_map(move |kind| {
            let server=kind.server(v);
            if server.is_empty(){return None;}
            // ShareX writes the factory Hastebin domain to every backup.
            if kind==Self::Hastebin && server.trim_end_matches('/')=="https://hastebin.com"
                && !uses_hastebin {return None;}
            let mut profile=match kind {
                Self::Public(_) | Self::Paste(_) => return None,
                Self::OwnCloud=>json!({
                    "Username":v["OwnCloudUsername"],"Password":credential(&v["OwnCloudPassword"]),
                    "Folder":v["OwnCloudPath"],"Share":v["OwnCloudCreateShare"]==true,
                    "Direct":v["OwnCloudDirectLink"]==true,"Preview":v["OwnCloudUsePreviewLinks"]==true,
                    "AppendFilename":v["OwnCloudAppendFileNameToURL"]==true,
                    "LegacyDownload":v["OwnCloud81Compatibility"]==false,
                    "ExpireDays":if v["OwnCloudAutoExpire"]==true {v["OwnCloudExpiryTime"].as_i64().filter(|n|*n>0).unwrap_or(-1)} else {0},
                    "LegacyWebDAV":true
                }),
                Self::Seafile=>json!({
                    "Library":v["SeafileRepoID"],"Folder":v["SeafilePath"],
                    "Token":credential(&v["SeafileAuthToken"]),
                    "Encrypted":v["SeafileIsLibraryEncrypted"]==true,
                    "Share":v["SeafileCreateShareableURL"]==true,
                    "Direct":v["SeafileCreateShareableURLRaw"]==true,
                    "SharePassword":credential(&v["SeafileSharePassword"]),
                    "RequirePassword":v["SeafileSharePassword"].as_str().is_some_and(|s|!s.is_empty()),
                    "ExpireDays":v["SeafileShareDaysToExpire"].as_i64().unwrap_or(0)
                }),
                Self::Chevereto=>json!({"APIKey":credential(&v["CheveretoUploader"]["APIKey"]),"Direct":v["CheveretoDirectURL"]!=false}),
                Self::Pomf=>json!({"ResultURL":v["PomfUploader"]["ResultURL"]}),
                Self::Immich=>json!({"APIKey":credential(&v["ImmichAPIKey"]),"Share":v["ImmichAutoCreateShareableLink"]==true,"ShowMetadata":v["ImmichShowMetadata"]==true,"AllowDownload":true}),
                Self::Plik=>media::plik_profile(&v["PlikSettings"]),
                Self::Hastebin=>json!({"Syntax":v["HastebinSyntaxHighlighting"],"UseExtension":v["HastebinUseFileExtension"]!=false}),
            };
            profile["Name"]=kind.name().into();
            profile["RustXService"]=kind.name().into();
            profile["Server"]=server.into();
            Some((kind,Profile(profile)))
        })
    }

    pub fn endpoint(self, p: &Profile) -> Result<Url> {
        let flags: &[&str] = match self {
            Self::Public(host) => return host.endpoint(p),
            Self::Paste(host) => return host.endpoint(p),
            Self::Immich => &["Share", "ShowMetadata", "AllowDownload"],
            Self::Plik => {
                media::plik_ttl(&p.0)?;
                &["IsSecured", "OneShot", "Removable"]
            }
            Self::OwnCloud => &[
                "Share",
                "Direct",
                "Preview",
                "LegacyWebDAV",
                "LegacyDownload",
                "AppendFilename",
            ],
            Self::Seafile => &["Share", "Direct", "RequirePassword", "Encrypted"],
            Self::Pomf => &["RequireQuery", "AppendResultQuery"],
            Self::Chevereto => &["Direct", "RequireQuery"],
            Self::Hastebin => &["UseExtension", "RequireToken"],
        };
        for &flag in flags {
            ensure!(
                p.0.get(flag).is_none_or(Value::is_boolean),
                tr_format!(
                    "Use true or false for {flag}",
                    "Укажите true или false для {flag}"
                )
            );
        }
        let url = web(p.field("Server"))?;
        ensure!(
            url.scheme() == "https"
                || url.host_str() == Some("127.0.0.1")
                || url.host_str() == Some("[::1]"),
            tr!("Use HTTPS for this server", "Для этого сервера нужен HTTPS")
        );
        ensure!(
            url.query().is_none() || matches!(self, Self::Pomf | Self::Chevereto),
            bad_url()
        );
        Ok(url)
    }

    pub fn send(self, client: &Client, p: &Profile, source: Source<'_>) -> Result<Uploaded> {
        let base = self.endpoint(p)?;
        if let Some(reason) = self.missing_access(p) {
            anyhow::bail!(reason);
        }
        self.check_settings(p)?;
        let file = || Content::new(source);
        let mut related = Related::default();
        let link = match self {
            Self::Public(host) => return host.send(client, p, base, file()?),
            Self::Paste(host) => host.send(client, p, base, source)?,
            Self::OwnCloud => own_cloud(client, p, base, file()?)?,
            Self::Seafile => seafile(client, p, base, file()?)?,
            Self::Immich => media::immich(client, p, base, file()?)?,
            Self::Plik => media::plik(client, p, base, file()?)?,
            Self::Chevereto => {
                let file = file()?;
                ensure!(
                    file.mime.starts_with("image/"),
                    tr!("Choose an image", "Выберите изображение")
                );
                let form = multipart::Form::new()
                    .text("key", secret(p, "APIKey")?.to_owned())
                    .text("format", "json")
                    .part("source", part(file)?);
                let result = json_response(client.post(base).multipart(form))?;
                let image = &result["image"];
                related.thumbnail = image["thumb"]["url"]
                    .as_str()
                    .and_then(|v| link_url(v).ok())
                    .map(Into::into);
                let key = if p.0["Direct"] == false {
                    "url_viewer"
                } else {
                    "url"
                };
                link_url(image[key].as_str().context(bad_reply())?)?
            }
            Self::Pomf => {
                let form = multipart::Form::new().part("files[]", part(file()?)?);
                let result = json_response(client.post(base).multipart(form))?;
                ensure!(result["success"] == true, bad_reply());
                let url = result["files"][0]["url"].as_str().context(bad_reply())?;
                if Url::parse(url).is_ok() {
                    link_url(url)?
                } else {
                    let mut prefix = web(p.field("ResultURL"))?;
                    ensure!(
                        !url.starts_with("//") && !url.contains('\\') && !url.is_empty(),
                        bad_reply()
                    );
                    prefix
                        .path_segments_mut()
                        .map_err(|_| anyhow::anyhow!(bad_url()))?
                        .pop_if_empty()
                        .push("");
                    let mut joined = prefix.join(url.trim_start_matches('/'))?;
                    ensure!(joined.origin() == prefix.origin(), bad_reply());
                    // Keep the host's signed links intact. A query on the
                    // upload endpoint never belongs on a public result.
                    if p.0["AppendResultQuery"] == true
                        && joined.query().is_none()
                        && joined.path().starts_with(prefix.path())
                    {
                        joined.set_query(prefix.query());
                    }
                    joined
                }
            }
            Self::Hastebin => {
                let file = file()?;
                ensure!(
                    file.mime == "text/plain" && file.len <= 8 << 20,
                    tr!("Choose up to 8 MB of text", "Выберите текст до 8 МБ")
                );
                let url = append(&base, ["documents"])?;
                let mut request = client
                    .post(url)
                    .header("Content-Type", "text/plain; charset=utf-8");
                if !p.field("Token").is_empty() {
                    request = request.bearer_auth(secret(p, "Token")?);
                }
                let data = json_response(request.body(Body::sized(file.reader, file.len)))?;
                let key = data["key"].as_str().context(bad_reply())?;
                let suffix = file
                    .name
                    .rsplit_once('.')
                    .map(|(_, ext)| ext)
                    .filter(|ext| p.0["UseExtension"] == true && !ext.eq_ignore_ascii_case("txt"))
                    .unwrap_or(p.field("Syntax"));
                ensure!(
                    valid_id(key) && (suffix.is_empty() || valid_id(suffix)),
                    bad_reply()
                );
                let name = if suffix.is_empty() {
                    key.to_owned()
                } else {
                    format!("{key}.{suffix}")
                };
                append(&base, [name.as_str()])?
            }
        };
        Ok(Uploaded {
            url: link.into(),
            related,
        })
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn secret<'a>(p: &'a Profile, key: &str) -> Result<&'a str> {
    let value = credential(&p.0[key]);
    ensure!(
        !value.is_empty() && !value.contains(['\r', '\n']),
        tr!(
            "Enter server credentials in Profiles",
            "Укажите данные доступа в профиле сервера"
        )
    );
    Ok(value)
}

fn bad_url() -> &'static str {
    tr!("Check the server URL", "Проверьте адрес сервера")
}
fn bad_reply() -> &'static str {
    tr!("Unexpected server response", "Неожиданный ответ сервера")
}

fn web(raw: &str) -> Result<Url> {
    ensure!(!raw.is_empty(), bad_url());
    if raw.contains("://") {
        link_url(raw)
    } else {
        link_url(&format!("https://{raw}"))
    }
}

fn link_url(raw: &str) -> Result<Url> {
    ensure!(
        raw.len() <= 8192 && !raw.contains(['\r', '\n', '\\']),
        bad_url()
    );
    let url = Url::parse(raw).context(bad_url())?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        bad_url()
    );
    Ok(url)
}

fn append<'a>(base: &Url, parts: impl IntoIterator<Item = &'a str>) -> Result<Url> {
    let mut url = base.clone();
    {
        let mut path = url
            .path_segments_mut()
            .map_err(|_| anyhow::anyhow!(bad_url()))?;
        path.pop_if_empty();
        for part in parts {
            ensure!(
                !matches!(part, "." | "..")
                    && !part.contains(['\\', '/'])
                    && !part.chars().any(char::is_control),
                bad_url()
            );
            path.push(part);
        }
    }
    Ok(url)
}

fn response(request: RequestBuilder) -> Result<Response> {
    let res = request.send().map_err(|e| e.without_url()).context(tr!(
        "Cannot reach server",
        "Не удалось подключиться к серверу"
    ))?;
    ensure!(
        res.status().is_success(),
        tr_format!("Server returned {}", "Сервер ответил {}", res.status())
    );
    Ok(res)
}

fn json_response(request: RequestBuilder) -> Result<Value> {
    let mut data = Vec::new();
    response(request)?.take(1_048_577).read_to_end(&mut data)?;
    ensure!(data.len() <= 1_048_576, bad_reply());
    serde_json::from_slice(&data).context(bad_reply())
}

fn part(file: Content) -> Result<multipart::Part> {
    Ok(multipart::Part::reader_with_length(file.reader, file.len)
        .file_name(file.name)
        .mime_str(file.mime)?)
}

fn folder(p: &Profile) -> Result<String> {
    let s = p.field("Folder").trim_matches('/');
    ensure!(
        !s.contains('\\')
            && !s.chars().any(char::is_control)
            && !s.split('/').any(|v| matches!(v, "." | "..")),
        tr!("Check the upload folder", "Проверьте папку загрузки")
    );
    Ok(format!("/{s}"))
}

fn expiry(p: &Profile) -> Result<i64> {
    let days = if p.0["ExpireDays"].is_null() {
        Some(0)
    } else {
        p.0["ExpireDays"].as_i64()
    };
    days.filter(|n| (0..=36500).contains(n)).context(tr!(
        "Check the link lifetime",
        "Проверьте срок действия ссылки"
    ))
}

fn own_cloud(client: &Client, p: &Profile, base: Url, file: Content) -> Result<Url> {
    let username = secret(p, "Username")?;
    ensure!(
        !username.contains(':'),
        tr!("Check the username", "Проверьте логин")
    );
    let auth = |req: RequestBuilder| -> Result<RequestBuilder> {
        Ok(req
            .basic_auth(username, Some(secret(p, "Password")?))
            .header("OCS-APIRequest", "true"))
    };
    let dav = if p.0["LegacyWebDAV"] == true {
        append(&base, ["remote.php", "webdav"])?
    } else {
        append(&base, ["remote.php", "dav", "files", username])?
    };
    let path = format!("{}/{}", folder(p)?.trim_end_matches('/'), file.name);
    let target = append(&dav, path.split('/').filter(|s| !s.is_empty()))?;
    let days = expiry(p)?;
    response(
        auth(client.put(target.clone()))?
            .header("Content-Type", file.mime)
            .header("If-None-Match", "*")
            .body(Body::sized(file.reader, file.len)),
    )?;
    if p.0["Share"] != true {
        return Ok(target);
    }
    let api = append(
        &base,
        [
            "ocs",
            "v1.php",
            "apps",
            "files_sharing",
            "api",
            "v1",
            "shares",
        ],
    )?;
    let mut args = vec![
        ("path", path),
        ("shareType", "3".into()),
        ("permissions", "1".into()),
    ];
    if days > 0 {
        let until = chrono::Local::now().date_naive() + chrono::Duration::days(days);
        args.push(("expireDate", until.to_string()));
    }
    let reply = json_response(
        auth(client.post(api))?
            .query(&[("format", "json")])
            .form(&args),
    )
    .context(share_failed())?;
    let ocs = &reply["ocs"];
    ensure!(
        ocs["meta"]["statuscode"] == 100 || ocs["meta"]["statuscode"] == 200,
        share_failed()
    );
    let mut link = link_url(ocs["data"]["url"].as_str().context(share_failed())?)?;
    if p.0["Preview"] == true && file.mime.starts_with("image/") {
        link = append(&link, ["preview"])?;
    } else if p.0["Direct"] == true {
        if p.0["LegacyDownload"] == true {
            link.query_pairs_mut().append_key_only("download");
        } else {
            link = append(&link, ["download"])?;
        }
    }
    if p.0["AppendFilename"] == true {
        link = append(&link, [file.name.as_str()])?;
    }
    Ok(link)
}

fn share_failed() -> &'static str {
    tr!(
        "File uploaded. Check sharing settings before retrying",
        "Файл загружен. Проверьте настройки доступа перед повторной отправкой"
    )
}

fn seafile(client: &Client, p: &Profile, mut root: Url, file: Content) -> Result<Url> {
    let library = p.field("Library");
    ensure!(
        valid_id(library),
        tr!("Check library ID", "Проверьте ID библиотеки")
    );
    ensure!(
        p.0["Encrypted"] != true,
        tr!(
            "Choose an unencrypted Seafile library",
            "Выберите незашифрованную библиотеку Seafile"
        )
    );
    let days = expiry(p)?;
    let share = p.0["Share"] == true;
    let password =
        if share && (p.0["RequirePassword"] == true || !p.field("SharePassword").is_empty()) {
            Some(secret(p, "SharePassword")?)
        } else {
            None
        };
    let auth = format!("Token {}", secret(p, "Token")?);
    let folder = folder(p)?;
    if root.path().trim_end_matches('/').ends_with("/api2") {
        root.path_segments_mut()
            .map_err(|_| anyhow::anyhow!(bad_url()))?
            .pop_if_empty()
            .pop();
    }
    let repo = append(&root, ["api2", "repos", library])?;
    let api = append(&repo, ["upload-link", ""])?;
    let result = json_response(
        client
            .get(api)
            .header("Authorization", &auth)
            .query(&[("p", &folder)]),
    )?;
    let mut target = link_url(result.as_str().context(bad_reply())?)?;
    ensure!(
        target.origin() == root.origin(),
        tr!(
            "Seafile returned another upload host",
            "Seafile вернул другой адрес для загрузки"
        )
    );
    target.query_pairs_mut().append_pair("ret-json", "1");
    let form = multipart::Form::new()
        .text("parent_dir", folder.clone())
        .text("replace", "0")
        .part("file", part(file)?);
    let uploaded = json_response(client.post(target).multipart(form))?;
    let name = uploaded[0]["name"].as_str().context(bad_reply())?;
    ensure!(
        !matches!(name, "" | "." | "..")
            && !name.contains(['\\', '/'])
            && !name.chars().any(char::is_control),
        bad_reply()
    );
    let path = format!("{}/{name}", folder.trim_end_matches('/'));
    if !share {
        let mut link = append(&repo, ["file", ""])?;
        link.query_pairs_mut().append_pair("p", &path);
        return Ok(link);
    }
    let api = append(&root, ["api", "v2.1", "share-links", ""])?;
    let mut args = vec![("repo_id", library.to_owned()), ("path", path)];
    if days > 0 {
        args.push(("expire_days", days.to_string()));
    }
    if let Some(password) = password {
        args.push(("password", password.to_owned()));
    }
    let result = json_response(client.post(api).header("Authorization", &auth).form(&args))
        .context(share_failed())?;
    let mut url = link_url(result["link"].as_str().context(share_failed())?)?;
    if p.0["Direct"] == true {
        url.query_pairs_mut().append_pair("raw", "1");
    }
    Ok(url)
}

#[cfg(test)]
mod tests;
