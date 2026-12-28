use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PublicHost {
    ImgFish,
    Vgyme,
    Sul,
    Lithiio,
    ImageShack,
    Flickr,
    Puush,
    Uguu,
    Transfersh,
}

impl PublicHost {
    pub const ALL: [Self; 9] = [
        Self::ImgFish,
        Self::Vgyme,
        Self::Uguu,
        Self::Transfersh,
        Self::Sul,
        Self::Lithiio,
        Self::ImageShack,
        Self::Flickr,
        Self::Puush,
    ];

    pub fn of(p: &Profile) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|h| p.0.get("RequestURL").is_none() && p.field("RustXService") == h.key())
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::ImgFish => "ImgFish",
            Self::Vgyme => "Vgyme",
            Self::Sul => "Sul",
            Self::Lithiio => "Lithiio",
            Self::ImageShack => "ImageShack",
            Self::Flickr => "Flickr",
            Self::Puush => "Puush",
            Self::Uguu => "Uguu",
            Self::Transfersh => "Transfersh",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Vgyme => "vgy.me",
            Self::Sul => "s-ul",
            Self::Lithiio => "LobFile",
            Self::Puush => "puush",
            Self::Transfersh => "transfer.sh",
            _ => self.key(),
        }
    }
    pub fn default_url(self) -> &'static str {
        match self {
            Self::ImgFish => "https://img.fish/up",
            Self::Vgyme => "https://vgy.me/upload",
            Self::Sul => "https://s-ul.eu/api/v1/upload",
            Self::Lithiio => "https://lobfile.com/api/v3/upload",
            Self::ImageShack => "https://api.imageshack.com/v2/images",
            Self::Flickr => "https://up.flickr.com/services/upload/",
            Self::Puush => "https://puush.me/api/up",
            Self::Uguu => "https://uguu.se/upload.php?output=text",
            Self::Transfersh => "https://transfer.sh/",
        }
    }
    pub fn accepts(self, kind: &str) -> bool {
        kind == "img"
            || (!self.is_photo_account() && self != Self::Vgyme && matches!(kind, "file" | "text"))
    }
    pub fn selected(self, task: &Value, kind: &str) -> bool {
        let target = &task[format!("{kind}Destination")];
        target == self.key()
            || target == "FileUploader" && task[format!("{kind}FileDestination")] == self.key()
    }
    pub fn has_key(self) -> bool {
        !matches!(self, Self::Uguu | Self::Transfersh)
    }
    pub fn is_photo_account(self) -> bool {
        matches!(self, Self::ImageShack | Self::Flickr)
    }
    pub fn allow_anonymous(self) -> bool {
        matches!(self, Self::ImgFish | Self::Vgyme)
    }
    fn raw_key(self, v: &Value) -> &Value {
        match self {
            Self::ImgFish => &v["ImgFishSettings"]["APIKey"],
            Self::Vgyme => &v["VgymeUserKey"],
            Self::Sul => &v["SulAPIKey"],
            Self::Lithiio => &v["LithiioSettings"]["UserAPIKey"],
            Self::Puush => &v["PuushAPIKey"],
            Self::ImageShack => &v["ImageShackSettings"]["Auth_token"],
            Self::Flickr => &v["FlickrOAuthInfo"]["UserToken"],
            _ => &Value::Null,
        }
    }
    pub fn configured(self, v: &Value) -> bool {
        self.raw_key(v)
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
            || self == Self::ImgFish
                && v["ImgFishSettings"]
                    .get("FileIDLength")
                    .is_some_and(|n| n != 8)
    }
    pub fn profile(self, v: &Value) -> Profile {
        let mut p = json!({"Name":self.title(), "RustXService":self.key()});
        if self.is_photo_account() {
            photos::import(self, &mut p, v);
        } else if self.has_key() {
            let raw = self.raw_key(v);
            let key = credential(raw).trim();
            p["APIKey"] = if key.starts_with("$DPAPIEncrypted$") {
                ""
            } else {
                key
            }
            .into();
            // A missing uploader file and an explicitly empty key are different.
            if self.allow_anonymous() {
                p["Anonymous"] = raw.as_str().is_some_and(|s| s.trim().is_empty()).into();
            }
            if self == Self::ImgFish {
                p["FileIDLength"] = v["ImgFishSettings"]
                    .get("FileIDLength")
                    .cloned()
                    .unwrap_or_else(|| 8.into());
            }
        } else {
            p["Server"] = self.default_url().into();
        }
        Profile(p)
    }
    pub fn needs_key(self, p: &Profile) -> bool {
        if self.is_photo_account() {
            return photos::missing(self, p);
        }
        let key = p.field("APIKey").trim();
        self.has_key()
            && (!self.allow_anonymous() || p.0["Anonymous"] != true)
            && (key.is_empty() || key.starts_with("$DPAPIEncrypted$"))
    }
    pub fn template(self, p: &Profile) -> Profile {
        let mut template = self.profile(&Value::Null);
        if self.is_photo_account() || matches!(self, Self::Sul | Self::Lithiio | Self::Puush) {
            template.0["Name"] = p.field("Name").into();
            return template;
        }
        for key in [
            "Name",
            "Anonymous",
            "FileIDLength",
            "Server",
            "MaxDays",
            "MaxDownloads",
        ] {
            if let Some(value) = p.0.get(key) {
                template.0[key] = value.clone();
            }
        }
        template
    }
    pub fn label(self, p: &Profile) -> &'static str {
        if self.is_photo_account() {
            photos::label(self, p)
        } else if self.needs_key(p) {
            tr!("Enter API key", "Нужен API-ключ")
        } else if self.allow_anonymous() && p.0["Anonymous"] == true {
            tr!("Anonymous · public link", "Анонимно · публичная ссылка")
        } else {
            tr!("Public link", "Публичная ссылка")
        }
    }
    pub fn endpoint(self, p: &Profile) -> Result<Url> {
        if self.has_key() {
            ensure!(
                p.0.get("Anonymous").is_none_or(Value::is_boolean),
                bad_url()
            );
            ensure!(
                self.allow_anonymous() || p.0["Anonymous"] != true,
                tr!(
                    "This service requires an API key",
                    "Для этого сервиса нужен API-ключ"
                )
            );
            ensure!(
                p.0.get("Server").is_none_or(|s| s == self.default_url()),
                bad_url()
            );
            if self == Self::ImgFish {
                ensure!(
                    p.0["FileIDLength"]
                        .as_u64()
                        .is_some_and(|n| (8..=32).contains(&n)),
                    tr!("Use an ID length of 8 to 32", "Длина ID от 8 до 32")
                );
            }
            if self.is_photo_account() {
                photos::validate(self, p)?;
            }
            return web(self.default_url());
        }
        let url = web(p.field("Server"))?;
        ensure!(
            url.scheme() == "https" || matches!(url.host_str(), Some("127.0.0.1" | "[::1]")),
            tr!("Use HTTPS for this server", "Для этого сервера нужен HTTPS")
        );
        ensure!(
            url.query().is_none() || self == Self::Uguu && url.query() == Some("output=text"),
            bad_url()
        );
        if self == Self::Transfersh {
            for key in ["MaxDays", "MaxDownloads"] {
                if let Some(value) = p.0.get(key) {
                    ensure!(
                        value.as_u64().is_some_and(|n| (1..=99999).contains(&n)),
                        tr!(
                            "Use 1–99999 or leave the limit blank",
                            "Укажите 1–99999 или оставьте поле пустым"
                        )
                    );
                }
            }
        }
        Ok(url)
    }

    pub(super) fn send(
        self,
        client: &Client,
        p: &Profile,
        base: Url,
        file: Content,
    ) -> Result<Uploaded> {
        match self {
            Self::ImageShack | Self::Flickr => return photos::send(self, client, p, file),
            Self::Puush => return puush::send(client, p, file),
            Self::Sul | Self::Lithiio => return file_links::send(self, client, p, file),
            _ => {}
        }
        let mut request = client.post(base);
        let mut form = multipart::Form::new();
        let name = match self {
            Self::Sul | Self::Lithiio | Self::ImageShack | Self::Flickr | Self::Puush => {
                unreachable!()
            }
            Self::ImgFish => {
                request = request.header("Accept", "application/json");
                if p.0["Anonymous"] != true {
                    request = request.header("x-api-key", secret(p, "APIKey")?);
                }
                form = form.text(
                    "length",
                    p.0["FileIDLength"].as_u64().context(bad_url())?.to_string(),
                );
                "file"
            }
            Self::Vgyme => {
                ensure!(
                    file.mime.starts_with("image/"),
                    tr!("Choose an image", "Выберите изображение")
                );
                if p.0["Anonymous"] != true {
                    form = form.text("userkey", secret(p, "APIKey")?.to_owned());
                }
                "file"
            }
            Self::Uguu => "files[]",
            Self::Transfersh => {
                for (key, header) in [("MaxDays", "Max-Days"), ("MaxDownloads", "Max-Downloads")] {
                    if let Some(n) = p.0[key].as_u64() {
                        request = request.header(header, n);
                    }
                }
                "file"
            }
        };
        let request = request.multipart(form.part(name, part(file)?));
        let (url, deletion) = match self {
            Self::Sul | Self::Lithiio | Self::ImageShack | Self::Flickr | Self::Puush => {
                unreachable!()
            }
            Self::ImgFish | Self::Vgyme => {
                let v = json_response(request)?;
                let (link, delete) = if self == Self::ImgFish {
                    ensure!(v["error"].is_null() || v["error"] == "", bad_reply());
                    (&v["link"], &v["destroy"])
                } else {
                    ensure!(v.get("error").unwrap_or(&v["Error"]) == false, bad_reply());
                    (
                        v.get("image").unwrap_or(&v["Image"]),
                        v.get("delete").unwrap_or(&v["Delete"]),
                    )
                };
                (
                    public_url(link.as_str().context(bad_reply())?)?,
                    delete.as_str().and_then(|s| public_url(s).ok()),
                )
            }
            Self::Transfersh | Self::Uguu => {
                let reply = response(request)?;
                let deletion = reply
                    .headers()
                    .get("X-Url-Delete")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| public_url(s).ok());
                let mut bytes = vec![];
                reply.take(65537).read_to_end(&mut bytes)?;
                ensure!(bytes.len() <= 65536, bad_reply());
                let raw = std::str::from_utf8(&bytes).context(bad_reply())?.trim();
                let url = if self == Self::Uguu && raw.starts_with('{') {
                    let v: Value = serde_json::from_str(raw).context(bad_reply())?;
                    ensure!(v["success"] == true, bad_reply());
                    public_url(v["files"][0]["url"].as_str().context(bad_reply())?)?
                } else {
                    public_url(raw)?
                };
                (url, deletion)
            }
        };
        Ok(Uploaded {
            url,
            related: Related {
                deletion,
                ..Related::default()
            },
        })
    }
}

fn public_url(raw: &str) -> Result<String> {
    ensure!(
        !raw.chars().any(|c| c.is_whitespace() || c.is_control()),
        bad_reply()
    );
    Ok(link_url(raw)?.into())
}
