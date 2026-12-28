use crate::{
    config::Profile,
    upload::{Source, Uploaded},
};
use anyhow::{Context, Result, ensure};
use reqwest::{
    Url,
    blocking::{Body, Client, RequestBuilder, multipart},
    header::CONTENT_TYPE,
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};
use uuid::Uuid;

mod azure;
mod b2;
mod blobs;
mod drive;
mod files;
pub(crate) mod pushbullet;
pub(crate) mod youtube;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Dropbox,
    GoogleDrive,
    OneDrive,
    Imgur,
    Gist,
    Box,
    GoogleCloudStorage,
    BackblazeB2,
    AzureStorage,
    Pushbullet,
    YouTube,
}

const SERVICES: [Service; 11] = [
    Service::Dropbox,
    Service::GoogleDrive,
    Service::OneDrive,
    Service::Imgur,
    Service::Gist,
    Service::Box,
    Service::GoogleCloudStorage,
    Service::BackblazeB2,
    Service::AzureStorage,
    Service::Pushbullet,
    Service::YouTube,
];

impl Service {
    pub fn template(self, profile: &Profile) -> Profile {
        let fields: &[&str] = match self {
            Self::Pushbullet => &[],
            Self::YouTube => &["Short"],
            Self::BackblazeB2 => &["Bucket", "ObjectPrefix", "Domain"],
            Self::AzureStorage => &[
                "AccountName",
                "Container",
                "Environment",
                "ObjectPrefix",
                "Domain",
                "CacheControl",
            ],
            Self::Box => &["FolderID", "Access", "Share"],
            Self::GoogleCloudStorage => &[
                "Bucket",
                "Domain",
                "ObjectPrefix",
                "Share",
                "RemoveExtensionImage",
                "RemoveExtensionText",
                "RemoveExtensionVideo",
            ],
            Self::GoogleDrive => &["FolderID", "Share", "Direct"],
            Self::OneDrive => &["FolderID", "Share"],
            Self::Gist => &["Share", "Direct"],
            Self::Dropbox => &["Folder", "Share", "Direct"],
            Self::Imgur => &["Album", "Direct"],
        };
        let mut template =
            json!({"RustXService":self.name(),"Name":profile.field("Name"),"AccessToken":""});
        for &key in fields {
            if let Some(value) = profile
                .0
                .get(key)
                .filter(|v| v.is_boolean() || v.is_string())
            {
                template[key] = value.clone();
            }
        }
        let mut profile = Profile(template);
        Self::reset_publication(&mut profile);
        profile
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dropbox => "Dropbox",
            Self::GoogleDrive => "GoogleDrive",
            Self::OneDrive => "OneDrive",
            Self::Imgur => "Imgur",
            Self::Gist => "Gist",
            Self::Box => "Box",
            Self::GoogleCloudStorage => "GoogleCloudStorage",
            Self::BackblazeB2 => "BackblazeB2",
            Self::AzureStorage => "AzureStorage",
            Self::Pushbullet => "Pushbullet",
            Self::YouTube => "YouTube",
        }
    }
    pub fn of(p: &Profile) -> Option<Self> {
        if p.0.get("RequestURL").is_some() {
            return None;
        }
        SERVICES
            .into_iter()
            .find(|service| service.name() == p.field("RustXService"))
    }
    pub fn endpoint(self) -> &'static str {
        match self {
            Self::Dropbox => "https://content.dropboxapi.com/2/files/upload",
            Self::GoogleDrive => {
                "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id,webViewLink,webContentLink&supportsAllDrives=true"
            }
            Self::OneDrive => "https://graph.microsoft.com/v1.0/me/drive",
            Self::Imgur => "https://api.imgur.com/3/upload",
            Self::Gist => "https://api.github.com/gists",
            Self::Box => "https://upload.box.com/api/2.0/files/content",
            Self::GoogleCloudStorage => "https://storage.googleapis.com/upload/storage/v1/b",
            Self::BackblazeB2 => "https://api.backblazeb2.com/b2api/v4/b2_authorize_account",
            Self::AzureStorage => "https://blob.core.windows.net",
            Self::Pushbullet => "https://api.pushbullet.com/v2/pushes",
            Self::YouTube => {
                "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=multipart&part=id,snippet,status&notifySubscribers=false"
            }
        }
    }
    pub fn missing_access(self, p: &Profile) -> bool {
        let absent = |key| p.field(key).is_empty() || p.field(key).starts_with("$DPAPIEncrypted$");
        (absent("AccessToken") && (self != Self::Imgur || absent("ClientID")))
            || (self == Self::BackblazeB2 && absent("ApplicationKeyId"))
            || (self == Self::Pushbullet && !pushbullet::valid_id(p.field("DeviceID")))
    }
    pub fn label(self, p: &Profile) -> &'static str {
        if self.missing_access(p) {
            match self {
                Self::Pushbullet if !pushbullet::valid_id(p.field("DeviceID")) => {
                    tr!("Enter device ID", "Нужен ID устройства")
                }
                Self::BackblazeB2 => tr!("Enter key ID and key", "Нужны ID и ключ"),
                Self::AzureStorage => tr!("Enter account key", "Нужен ключ аккаунта"),
                _ => tr!("Enter access token", "Нужен токен доступа"),
            }
        } else if self == Self::YouTube {
            youtube::label(p)
        } else if self == Self::Pushbullet {
            tr!("One device", "Одно устройство")
        } else if self == Self::BackblazeB2 {
            tr!("Bucket permissions", "По правам бакета")
        } else if self == Self::AzureStorage {
            tr!("Container permissions", "По правам контейнера")
        } else if self == Self::Box && p.0["Share"] == true {
            match files::box_access(&p.0["Access"]) {
                Some("open") => tr!("Public link", "Публичная ссылка"),
                Some("company") => tr!("Company link", "Для компании"),
                _ => tr!("Invited people", "По приглашению"),
            }
        } else if self == Self::GoogleCloudStorage && p.0["Share"] != true {
            tr!("Bucket permissions", "По правам бакета")
        } else if p.0["Share"] == true {
            tr!("Public link", "Публичная ссылка")
        } else if matches!(self, Self::Imgur | Self::Gist) {
            tr!("Unlisted link", "Доступ по ссылке")
        } else {
            tr!("Account access", "Доступ по аккаунту")
        }
    }
    fn account_key(self) -> String {
        format!(
            "{}OAuth2Info",
            if self == Self::OneDrive {
                "OneDriveV2"
            } else {
                self.name()
            }
        )
    }
    pub fn accounts(raw: &Value) -> impl Iterator<Item = Profile> + '_ {
        SERVICES.into_iter().filter_map(move |service| {
            if service == Self::Pushbullet {
                return pushbullet::account(raw);
            }
            if service == Self::YouTube {
                return youtube::account(raw);
            }
            if matches!(service, Self::BackblazeB2 | Self::AzureStorage) {
                return blobs::account(service, raw);
            }
            let auth = &raw[service.account_key()];
            let token = auth["Token"]["access_token"].as_str().unwrap_or_default();
            if token.is_empty()
                && !(service == Self::GoogleCloudStorage
                    && raw["GoogleCloudStorageBucket"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                    || service == Self::Box
                        && raw["BoxOAuth2Info"].is_object()
                        && raw["BoxSelectedFolder"].is_object())
            {
                return None;
            }
            if service == Self::Gist
                && raw["GistCustomURL"]
                    .as_str()
                    .is_some_and(|url| !url.is_empty())
            {
                return None;
            }
            let token = if token.starts_with("$DPAPIEncrypted$") {
                ""
            } else {
                token
            };
            let mut account =
                json!({"Name":service.name(),"RustXService":service.name(),"AccessToken":token});
            let mut set = |key: &str, value: &Value| {
                if value.is_boolean() || value.is_string() {
                    account[key] = value.clone()
                }
            };
            match service {
                Self::BackblazeB2 | Self::AzureStorage | Self::Pushbullet | Self::YouTube => {
                    unreachable!()
                }
                Self::Box => {
                    let folder = raw["BoxSelectedFolder"].get("id").unwrap_or(&Value::Null);
                    set("Share", &raw["BoxShare"]);
                    account["FolderID"] = if folder.is_null() {
                        "0".into()
                    } else if let Some(n) = folder.as_u64() {
                        n.to_string().into()
                    } else {
                        folder.clone()
                    };
                    let access = files::box_access(&raw["BoxShareAccessLevel"]);
                    account["Access"] = access
                        .unwrap_or(if account["Share"] == true {
                            ""
                        } else {
                            "collaborators"
                        })
                        .into();
                }
                Self::GoogleCloudStorage => {
                    for field in [
                        "Bucket",
                        "Domain",
                        "ObjectPrefix",
                        "RemoveExtensionImage",
                        "RemoveExtensionText",
                        "RemoveExtensionVideo",
                    ] {
                        set(field, &raw[format!("GoogleCloudStorage{field}")]);
                    }
                    set("Share", &raw["GoogleCloudStorageSetPublicACL"]);
                }
                Self::Dropbox => {
                    set("Folder", &raw["DropboxUploadPath"]);
                    set("Share", &raw["DropboxAutoCreateShareableLink"]);
                    set("Direct", &raw["DropboxUseDirectLink"]);
                }
                Self::GoogleDrive => {
                    if raw["GoogleDriveUseFolder"] == true {
                        set("FolderID", &raw["GoogleDriveFolderID"])
                    }
                    set("Share", &raw["GoogleDriveIsPublic"]);
                    set("Direct", &raw["GoogleDriveDirectLink"]);
                }
                Self::OneDrive => {
                    set("FolderID", &raw["OneDriveV2SelectedFolder"]["id"]);
                    set("Share", &raw["OneDriveAutoCreateShareableLink"]);
                }
                Self::Gist => {
                    set("Share", &raw["GistPublishPublic"]);
                    set("Direct", &raw["GistRawURL"]);
                }
                Self::Imgur => {
                    if raw["ImgurAccountType"] == "Anonymous" {
                        return None;
                    }
                    set("Direct", &raw["ImgurDirectLink"]);
                    if raw["ImgurUploadSelectedAlbum"] == true {
                        set("Album", &raw["ImgurSelectedAlbum"]["id"])
                    }
                }
            }
            Some(Profile(account))
        })
    }
    pub fn config(raw: &Value) -> bool {
        raw["PushbulletSettings"].is_object()
            || blobs::configured(raw, Service::BackblazeB2)
            || blobs::configured(raw, Service::AzureStorage)
            || raw["GoogleCloudStorageBucket"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            || SERVICES
                .iter()
                .any(|s| raw.get(s.account_key()).is_some_and(Value::is_object))
    }
}
pub(crate) struct Content {
    pub name: String,
    pub mime: &'static str,
    pub reader: Box<dyn Read + Send>,
    pub len: u64,
}
impl Content {
    pub fn new(source: Source<'_>) -> Result<Self> {
        match source {
            Source::Text(s, alias) => {
                ensure!(
                    s.len() <= 8 << 20,
                    tr!("Text exceeds 8 MB", "Текст больше 8 МБ")
                );
                Ok(Self {
                    name: alias
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{}.txt", Uuid::new_v4().simple())),
                    mime: "text/plain",
                    len: s.len() as u64,
                    reader: Box::new(Cursor::new(s.as_bytes().to_vec())),
                })
            }
            Source::File(path, _) => {
                let file = File::open(path)?;
                let name = source.name()?;
                Ok(Self {
                    name: name.into(),
                    mime: mime(path),
                    len: file.metadata()?.len(),
                    reader: Box::new(file),
                })
            }
        }
    }
}
fn mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "txt" | "md" => "text/plain",
        _ => "application/octet-stream",
    }
}
fn ascii_json(value: &Value) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for unit in value.to_string().encode_utf16() {
        if unit < 127 {
            out.push(unit as u8 as char)
        } else {
            write!(&mut out, "\\u{unit:04x}").unwrap()
        }
    }
    out
}
fn related(meta: Value, content: Content) -> (String, Body) {
    let boundary = Uuid::new_v4().simple().to_string();
    let prefix = format!(
        "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: {}\r\n\r\n",
        content.mime
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    let size = (prefix.len() + tail.len()) as u64 + content.len;
    let reader = Cursor::new(prefix.into_bytes())
        .chain(content.reader)
        .chain(Cursor::new(tail.into_bytes()));
    (
        format!("multipart/related; boundary={boundary}"),
        Body::sized(reader, size),
    )
}
fn id(s: &str) -> Result<&str> {
    ensure!(
        !s.is_empty()
            && s.len() <= 512
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'!' | b'_' | b'-' | b'.'))
            && s != "."
            && s != "..",
        tr!(
            "Check the cloud folder or object ID",
            "Проверьте ID папки или объекта"
        )
    );
    Ok(s)
}
impl Service {
    fn request(self, client: &Client, p: &Profile, mut file: Content) -> Result<RequestBuilder> {
        let large = tr!(
            "This file exceeds the single-request upload limit",
            "Файл слишком большой для отправки одним запросом"
        );
        let folder = p.field("FolderID");
        let request = match self {
            Self::BackblazeB2 | Self::AzureStorage | Self::Pushbullet => unreachable!(),
            Self::YouTube => youtube::request(client, p, file)?,
            Self::Box => files::box_request(client, p, file)?,
            Self::GoogleCloudStorage => files::gcs_request(client, p, file)?,
            Self::Dropbox => {
                ensure!(file.len <= 150_000_000, large);
                let dir = crate::storage::expand(p.field("Folder"), "", &chrono::Local::now());
                let dir = dir.trim_matches('/');
                ensure!(
                    !dir.split('/').any(|v| matches!(v, "." | "..")),
                    tr!("Invalid Dropbox folder", "Недопустимая папка Dropbox")
                );
                let path = if dir.is_empty() {
                    format!("/{}", file.name)
                } else {
                    format!("/{dir}/{}", file.name)
                };
                let arg =
                    ascii_json(&json!({"path":path,"mode":"add","autorename":true,"mute":false}));
                client
                    .post(self.endpoint())
                    .header("Dropbox-API-Arg", arg)
                    .header(CONTENT_TYPE, "application/octet-stream")
                    .body(Body::sized(file.reader, file.len))
            }
            Self::GoogleDrive => {
                ensure!(file.len <= drive::MULTIPART_LIMIT, large);
                let meta = drive::metadata(p, &file.name)?;
                let (content_type, body) = related(meta, file);
                client
                    .post(self.endpoint())
                    .header(CONTENT_TYPE, content_type)
                    .body(body)
            }
            Self::OneDrive => {
                ensure!(file.len <= 250_000_000, large);
                let mut url = Url::parse(self.endpoint())?;
                {
                    let mut parts = url.path_segments_mut().unwrap();
                    if folder.is_empty() || folder == "root" {
                        parts.push("root:");
                    } else {
                        parts.push("items").push(&format!("{}:", id(folder)?));
                    }
                    parts.push(&format!("{}:", file.name)).push("content");
                }
                url.query_pairs_mut()
                    .append_pair("@microsoft.graph.conflictBehavior", "rename");
                client
                    .put(url)
                    .header(CONTENT_TYPE, file.mime)
                    .body(Body::sized(file.reader, file.len))
            }
            Self::Imgur => {
                ensure!(
                    file.mime.starts_with("image/") || file.mime.starts_with("video/"),
                    tr!(
                        "Choose an image or video for Imgur",
                        "Выберите изображение или видео для Imgur"
                    )
                );
                let kind = if file.mime.starts_with("video/") {
                    "video"
                } else {
                    "image"
                };
                let part = multipart::Part::reader_with_length(file.reader, file.len)
                    .file_name(file.name)
                    .mime_str(file.mime)?;
                let mut form = multipart::Form::new().part(kind, part);
                if !p.field("Album").is_empty() {
                    form = form.text("album", id(p.field("Album"))?.to_owned())
                }
                client.post(self.endpoint()).multipart(form)
            }
            Self::Gist => {
                ensure!(file.len <= 1_048_576, large);
                let mut text = String::new();
                file.reader
                    .by_ref()
                    .take(1_048_577)
                    .read_to_string(&mut text)
                    .context(tr!("Gist needs UTF-8 text", "Для Gist нужен текст UTF-8"))?;
                ensure!(text.len() <= 1_048_576, large);
                client.post(self.endpoint()).json(
                    &json!({"public":p.0["Share"]==true,"files":{(file.name):{"content":text}}}),
                )
            }
        };
        if self == Self::Imgur
            && p.field("AccessToken").is_empty()
            && !p.field("ClientID").is_empty()
        {
            return Ok(request.header(
                "Authorization",
                format!("Client-ID {}", p.field("ClientID")),
            ));
        }
        let token = p.field("AccessToken");
        ensure!(
            !token.is_empty() && !token.starts_with("$DPAPIEncrypted$"),
            tr!(
                "Set AccessToken in the server profile",
                "Укажите AccessToken в профиле сервера"
            )
        );
        Ok(request.bearer_auth(token))
    }
    pub fn send(self, client: &Client, p: &Profile, source: Source<'_>) -> Result<Uploaded> {
        if self == Self::Pushbullet {
            return pushbullet::send(client, p, source);
        }
        let file = if self == Self::YouTube {
            youtube::content(source)?
        } else {
            Content::new(source)?
        };
        match self {
            Self::BackblazeB2 => return b2::send(client, p, file),
            Self::AzureStorage => return azure::send(client, p, file),
            _ => (),
        }
        let filename = file.name.clone();
        let result = if self == Self::GoogleDrive && file.len > drive::MULTIPART_LIMIT {
            drive::send(client, p, file)?
        } else {
            let reply = self
                .request(client, p, file)?
                .send()
                .and_then(|r| r.error_for_status())
                .map_err(|e| e.without_url())
                .with_context(|| {
                    tr_format!(
                        "{} upload failed. Check access and token expiry",
                        "Ошибка отправки в {}. Проверьте права и срок действия токена",
                        self.name()
                    )
                })?;
            ensure!(reply.status().is_success(), "HTTP {}", reply.status());
            crate::upload::after_upload(|| json_response(reply))?
        };
        self.uploaded(client, p, &result, &filename)
    }

    fn uploaded(
        self,
        client: &Client,
        p: &Profile,
        result: &Value,
        filename: &str,
    ) -> Result<Uploaded> {
        ensure!(
            result["success"] != false && result["error"].is_null(),
            tr!(
                "The service rejected the upload",
                "Сервис отклонил загрузку"
            )
        );
        crate::upload::after_upload(|| {
            let url = self.link(client, p, result, filename)?;
            let parsed = Url::parse(&url)?;
            ensure!(
                parsed.scheme() == "https"
                    && parsed.has_host()
                    && parsed.username().is_empty()
                    && parsed.password().is_none()
                    && url.len() <= 8192,
                tr!("Invalid cloud link", "Некорректная ссылка на файл")
            );
            Ok(Uploaded {
                url,
                related: Default::default(),
            })
        })
    }
    fn link(self, client: &Client, p: &Profile, record: &Value, name: &str) -> Result<String> {
        let share = p.0["Share"] == true;
        let direct = p.0["Direct"] == true;
        let missing = tr!("Missing link", "Нет ссылки");
        let token = p.field("AccessToken");
        let field = |key: &str| record[key].as_str().context(missing);
        match self {
            Self::BackblazeB2 | Self::AzureStorage | Self::Pushbullet => unreachable!(),
            Self::YouTube => youtube::link(p, field("id")?),
            Self::Box => files::box_link(client, p, record),
            Self::GoogleCloudStorage => files::gcs_link(p, record),
            Self::Dropbox => {
                let path = field("path_display")?;
                if !share {
                    let mut link = Url::parse("https://www.dropbox.com/home")?;
                    link.path_segments_mut()
                        .unwrap()
                        .extend(path.trim_matches('/').split('/'));
                    return Ok(link.into());
                }
                let response = json_reply(
                    client
                        .post(
                            "https://api.dropboxapi.com/2/sharing/create_shared_link_with_settings",
                        )
                        .bearer_auth(token)
                        .json(&json!({"path":path})),
                )?;
                let mut link = Url::parse(response["url"].as_str().context(missing)?)?;
                if direct {
                    let preserved: Vec<_> = link
                        .query_pairs()
                        .filter(|(k, _)| k != "dl" && k != "raw")
                        .map(|(k, v)| (k.into_owned(), v.into_owned()))
                        .collect();
                    link.query_pairs_mut()
                        .clear()
                        .extend_pairs(preserved)
                        .append_pair("raw", "1");
                }
                Ok(link.into())
            }
            Self::GoogleDrive => {
                let item = id(field("id")?)?;
                if share {
                    json_reply(client.post(format!("https://www.googleapis.com/drive/v3/files/{item}/permissions?supportsAllDrives=true"))
                        .bearer_auth(token).json(&json!({"type":"anyone","role":"reader","allowFileDiscovery":false})))?;
                }
                Ok(field(if direct {
                    "webContentLink"
                } else {
                    "webViewLink"
                })?
                .into())
            }
            Self::OneDrive => {
                if !share {
                    return Ok(field("webUrl")?.into());
                }
                let item = id(field("id")?)?;
                let response = json_reply(
                    client
                        .post(format!("{}/items/{item}/createLink", self.endpoint()))
                        .bearer_auth(token)
                        .json(&json!({"type":"view","scope":"anonymous"})),
                )?;
                Ok(response["link"]["webUrl"].as_str().context(missing)?.into())
            }
            Self::Gist => {
                if direct {
                    Ok(record["files"][name]["raw_url"]
                        .as_str()
                        .context(missing)?
                        .into())
                } else {
                    Ok(field("html_url")?.into())
                }
            }
            Self::Imgur => {
                let data = &record["data"];
                if direct {
                    Ok(data["link"].as_str().context(missing)?.into())
                } else {
                    Ok(format!(
                        "https://imgur.com/{}",
                        id(data["id"].as_str().context(missing)?)?
                    ))
                }
            }
        }
    }
}
fn json_reply(request: RequestBuilder) -> Result<Value> {
    let response = request.send().map_err(|e| e.without_url())?;
    json_response(response)
}

fn json_response(response: reqwest::blocking::Response) -> Result<Value> {
    ensure!(response.status().is_success(), "HTTP {}", response.status());
    let mut bytes = Vec::new();
    response.take(2_097_153).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 2_097_152,
        tr!("Response exceeds 2 MB", "Ответ больше 2 МБ")
    );
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepted_video_without_link_is_not_retried() {
        let client = Client::new();
        let p = Profile(json!({"RustXService":"YouTube","Privacy":"private"}));
        let read = |reply: &Value| Service::YouTube.uploaded(&client, &p, reply, "capture.mp4");
        for reply in [json!({}), json!({"id":"bad/target"})] {
            let err = read(&reply).err().unwrap();
            assert!(err.is::<crate::upload::MissingLink>());
        }
        let rejected = read(&json!({"error":{"message":"private"}})).err().unwrap();
        assert!(
            !rejected.is::<crate::upload::MissingLink>()
                && !rejected.to_string().contains("private")
        );
        assert_eq!(
            read(&json!({"id":"ab_cd-Ef123"})).unwrap().url,
            "https://www.youtube.com/watch?v=ab_cd-Ef123"
        );
    }

    #[test]
    fn tokenless_profiles_keep_available_destinations() {
        let raw = json!({"GoogleCloudStorageBucket":"captures","BoxOAuth2Info":{},"BoxSelectedFolder":{"id":"54"}});
        assert!(Service::config(&raw));
        let accounts = Service::accounts(&raw).collect::<Vec<_>>();
        assert_eq!(accounts.len(), 2);
        for account in accounts {
            assert!(account.endpoint().is_ok());
            assert!(account.field("AccessToken").is_empty());
            assert_ne!(account.0["Share"], true);
        }
    }

    #[test]
    fn cloud_templates_include_only_destination_settings() {
        for service in SERVICES {
            let p = Profile(
                json!({"RustXService":service.name(),"Name":"Test","FolderID":"42","Bucket":"screens","AccountName":"studio","Container":"images","Domain":"cdn.example.org","Share":true,"Access":"company","Direct":true,"ClientID":"secret","AccessToken":"secret","PrivateField":"secret","Headers":{"x":"secret"}}),
            );
            let template = service.template(&p);
            assert!(!template.json().contains("secret"));
            assert!(Service::of(&template) == Some(service));
            assert!(template.endpoint().is_ok());
            assert_eq!(template.field("AccessToken"), "");
            if service == Service::Box {
                assert_eq!(template.field("Access"), "company");
            }
            if service == Service::GoogleCloudStorage {
                assert_eq!(template.field("Domain"), "cdn.example.org");
            }
        }
    }

    #[test]
    fn access_tokens_only_to_fixed_provider_hosts() {
        let client = Client::new();
        for (service, host) in [
            (Service::Dropbox, "content.dropboxapi.com"),
            (Service::OneDrive, "graph.microsoft.com"),
            (Service::Gist, "api.github.com"),
            (Service::GoogleDrive, "www.googleapis.com"),
            (Service::Imgur, "api.imgur.com"),
            (Service::Box, "upload.box.com"),
            (Service::GoogleCloudStorage, "storage.googleapis.com"),
        ] {
            let p = Profile(
                json!({"RustXService":service.name(),"AccessToken":"example","Folder":"screens","FolderID":if service==Service::Box{"123"}else{"demoID!123"},"Bucket":"sample","Endpoint":"https://other.invalid","Domain":"cdn.example.org"}),
            );
            let mut file = Content::new(Source::Text("sample", None)).unwrap();
            if service != Service::Gist {
                file.mime = "image/png";
                file.name = "тест #50.png".into();
            }
            let req = service.request(&client, &p, file).unwrap().build().unwrap();
            assert_eq!(req.url().host_str(), Some(host));
            assert_eq!(req.url().scheme(), "https");
            assert_eq!(req.headers()["authorization"], "Bearer example");
            match service {
                Service::BackblazeB2
                | Service::AzureStorage
                | Service::Pushbullet
                | Service::YouTube => {
                    unreachable!()
                }
                Service::Dropbox => {
                    let arg: Value =
                        serde_json::from_str(req.headers()["dropbox-api-arg"].to_str().unwrap())
                            .unwrap();
                    assert_eq!(arg["path"], "/screens/тест #50.png");
                    assert_eq!(arg["autorename"], true);
                }
                Service::OneDrive => assert!(req.url().path().contains("demoID!123:/%D1%82")),
                Service::Gist => {
                    let body: Value =
                        serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
                    assert_eq!(body["public"], false);
                }
                Service::GoogleDrive => assert!(
                    req.headers()["content-type"]
                        .to_str()
                        .unwrap()
                        .starts_with("multipart/related;")
                ),
                Service::GoogleCloudStorage => {
                    assert_eq!(req.url().path(), "/upload/storage/v1/b/sample/o")
                }
                Service::Imgur | Service::Box => assert!(
                    req.headers()["content-type"]
                        .to_str()
                        .unwrap()
                        .starts_with("multipart/form-data;")
                ),
            }
        }
    }
    #[test]
    fn missing_authorization_and_ambiguous_accounts() {
        let p = Profile(json!({"RustXService":"Gist","AccessToken":""}));
        assert!(
            Service::Gist
                .request(
                    &Client::new(),
                    &p,
                    Content::new(Source::Text("example", None)).unwrap()
                )
                .is_err()
        );
        let mixed = Profile(json!({"RequestURL":"https://demo.invalid","RustXService":"Dropbox"}));
        assert!(Service::of(&mixed).is_none());
        assert_eq!(mixed.endpoint().unwrap().host_str(), Some("demo.invalid"));
        assert!(id("../folders").is_err());
        assert!(id("abc?key=k").is_err());
    }
    #[test]
    fn import_omits_private_client_and_refresh_credentials() {
        let raw = json!({"DropboxOAuth2Info":{"Client_Secret":"client","Token":{"access_token":"$DPAPIEncrypted$example","refresh_token":"refresh"}},"DropboxUploadPath":"screens/%y","DropboxAutoCreateShareableLink":true});
        let p = Service::accounts(&raw).next().unwrap();
        assert_eq!(p.field("AccessToken"), "");
        assert_eq!(p.field("Folder"), "screens/%y");
        assert!(p.0["Share"] == true);
        assert!(!p.json().contains("refresh"));
        assert!(!p.json().contains("client"));
    }
    #[test]
    fn private_links_do_not_request_sharing() {
        let client = Client::new();
        let profile = Profile(json!({"Share":false}));
        let result = Service::GoogleDrive
            .link(
                &client,
                &profile,
                &json!({"id":"xyz","webViewLink":"https://drive.google.com/file/d/xyz"}),
                "x",
            )
            .unwrap();
        assert_eq!(result, "https://drive.google.com/file/d/xyz");
        let result = Service::OneDrive
            .link(
                &client,
                &profile,
                &json!({"webUrl":"https://example.org/private"}),
                "x",
            )
            .unwrap();
        assert_eq!(result, "https://example.org/private");
    }
}
