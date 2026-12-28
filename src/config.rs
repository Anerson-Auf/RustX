mod actions;
mod destinations;
use crate::cloud::Service;
use crate::hosted::{Hosted, PasteHost, PublicHost};
use crate::links::ShareVia;
use crate::shorteners::{self, Shortener};
use crate::storage::Storage;
use crate::workflow::LinkRoute;
use crate::workflow::{Output, Workflow};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

const MAX: u64 = 8 << 20;
const CONFIGS: [&str; 3] = [
    "ApplicationConfig.json",
    "HotkeysConfig.json",
    "UploadersConfig.json",
];

#[derive(Clone, Serialize, Deserialize)]
pub struct Binding {
    #[serde(default)]
    pub workflow: Workflow,
    pub job: String,
    pub keys: String,
    pub profile: Option<usize>,
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Profile(pub Value);

pub fn parse_profile(raw: &str) -> Result<Profile> {
    ensure!(
        raw.len() <= MAX as usize,
        tr!("Profile exceeds 8 MB", "Профиль больше 8 МБ")
    );
    let v: Value = serde_json::from_str(raw).map_err(|e| {
        anyhow::anyhow!(tr_format!(
            "Check JSON at line {}, column {}",
            "Проверьте JSON · строка {}, позиция {}",
            e.line(),
            e.column()
        ))
    })?;
    let mut p = Profile(v);
    Service::reset_publication(&mut p);
    PublicHost::reset_publication(&mut p);
    p.validate()?;
    Ok(p)
}
impl Profile {
    // ShareX CustomUploaderDestinationType is a flags enum. Decode it on
    // demand so exporting an imported .sxcu preserves the original fields.
    fn destination(&self, name: &str) -> bool {
        let value = &self.0["DestinationType"];
        let bits = match value {
            Value::Null => 0,
            Value::String(s) if matches!(s.trim(), "" | "None") => 0,
            Value::String(s) => match s.trim().parse::<u64>() {
                Ok(n) => n,
                Err(_) => return s.split(',').any(|v| v.trim() == name && name != "None"),
            },
            Value::Number(n) => match n.as_u64() {
                Some(n) => n,
                None => return false,
            },
            _ => return false,
        };
        if bits > 31 {
            return false;
        }
        match name {
            "None" => bits == 0,
            "ImageUploader" => bits & 1 != 0,
            "TextUploader" => bits & 2 != 0,
            "FileUploader" => bits & 4 != 0,
            "URLShortener" => bits & 8 != 0,
            "URLSharingService" => bits & 16 != 0,
            _ => false,
        }
    }

    pub fn text_attachment(&self) -> bool {
        if !matches!(
            self.field("Body").to_ascii_lowercase().as_str(),
            "" | "formdata" | "multipartformdata" | "binary"
        ) {
            return false;
        }
        self.destination("FileUploader") && !self.destination("TextUploader")
    }
    pub fn supports(&self, kind: &str) -> bool {
        if kind == "share" {
            return self.shares_urls();
        }
        if kind == "shorten" {
            return self.shortens_urls();
        }
        if let Some(provider) = Hosted::of(self) {
            return provider.accepts(kind);
        }
        match Service::of(self) {
            Some(Service::YouTube) => return kind == "file",
            Some(Service::Gist) => return kind == "text",
            Some(Service::Imgur) => return matches!(kind, "file" | "img"),
            _ => {}
        }
        if self.0.get("RequestURL").is_some() {
            if !self.destination("None") {
                let has = |expected: &str| self.destination(expected);
                let usable = match kind {
                    "img" => has("ImageUploader") || has("FileUploader"),
                    "file" => has("FileUploader"),
                    "text" => has("TextUploader") || self.text_attachment(),
                    _ => false,
                };
                if !usable {
                    return false;
                }
            }
            let body = self.field("Body").to_ascii_lowercase();
            if matches!(body.as_str(), "json" | "xml" | "none" | "formurlencoded") && kind != "text"
            {
                return false;
            }
            if kind == "text" && body == "binary" {
                return self.text_attachment();
            }
        }
        !self.links_only()
    }
    pub fn shortens_urls(&self) -> bool {
        Shortener::of(self).is_some()
            || self.0.get("RequestURL").is_some() && self.destination("URLShortener")
    }
    pub fn shares_urls(&self) -> bool {
        Service::of(self) == Some(Service::Pushbullet)
            || self.0.get("RequestURL").is_some()
                && self.destination("URLSharingService")
                && !self.field("Body").eq_ignore_ascii_case("binary")
    }
    pub fn links_only(&self) -> bool {
        Shortener::of(self).is_some()
            || (self.0.get("RequestURL").is_some()
                && (self.shortens_urls() || self.destination("URLSharingService"))
                && !["ImageUploader", "TextUploader", "FileUploader"]
                    .iter()
                    .any(|k| self.destination(k)))
    }
    pub(crate) fn validate(&self) -> Result<()> {
        self.endpoint()?;
        if self.0.get("RequestURL").is_some() {
            ensure!(
                matches!(
                    self.field("Body").to_ascii_lowercase().as_str(),
                    "" | "none"
                        | "formdata"
                        | "multipartformdata"
                        | "formurlencoded"
                        | "json"
                        | "xml"
                        | "binary"
                ),
                tr!(
                    "Unsupported request body",
                    "Неподдерживаемый формат запроса"
                )
            );
        }
        for key in ["Headers", "Parameters", "Arguments"] {
            ensure!(
                self.0[key].is_null()
                    || self.0[key]
                        .as_object()
                        .is_some_and(|o| o.values().all(Value::is_string)),
                tr_format!(
                    "{key} needs text keys and values",
                    "В поле {key} нужны текстовые пары ключ и значение"
                )
            );
        }
        ensure!(
            matches!(
                self.field("RequestMethod").to_ascii_uppercase().as_str(),
                "" | "GET" | "PUT" | "POST" | "PATCH"
            ),
            tr!("Unsupported method", "Метод не поддерживается")
        );
        Ok(())
    }

    pub fn json(&self) -> String {
        let pretty = serde_json::to_string_pretty(&self.0).unwrap();
        if pretty.len() > MAX as usize {
            self.0.to_string()
        } else {
            pretty
        }
    }

    pub fn export(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let json = match Storage::from(self)? {
            None => self.json(),
            Some(Storage::SharedFolder) => {
                let account = crate::storage::folder::account(&self.0).context("LocalhostRoot")?;
                Profile(serde_json::json!({"LocalhostAccountList":[account.0],"LocalhostSelectedImages":0,"LocalhostSelectedFiles":0,"LocalhostSelectedText":0})).json()
            }
            Some(Storage::S3) => Profile(serde_json::json!({"AmazonS3Settings":self.0})).json(),
            Some(_) => Profile(serde_json::json!({"FTPAccountList":[self.0]})).json(),
        };
        ensure!(
            json.len() <= MAX as usize,
            tr!("Profile exceeds 8 MB", "Профиль больше 8 МБ")
        );
        let path = path.with_extension(if self.0.get("RequestURL").is_some() {
            "sxcu"
        } else {
            "json"
        });
        let dir = path
            .parent()
            .context(tr!("Choose a folder", "Укажите папку"))?;
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        f.write_all(json.as_bytes())?;
        f.as_file().sync_all()?;
        f.persist_noclobber(path).context(tr!(
            "Could not save this profile. Choose an unused file name",
            "Не удалось записать профиль. Укажите свободное имя файла"
        ))?;
        Ok(())
    }
    pub fn field(&self, key: &str) -> &str {
        let value = &self.0[key];
        let text = value.as_str().unwrap_or_default();
        if !matches!(key, "RequestMethod" | "Body")
            || value.is_null()
            || self.0.get("RequestURL").is_none()
        {
            return text;
        }
        // Read ShareX enum ordinals without rewriting the original .sxcu on export.
        if value.is_string() && (text.is_empty() || !text.bytes().all(|n| n.is_ascii_digit())) {
            return text;
        }
        let options: &[&str] = if key == "RequestMethod" {
            &["GET", "POST", "PUT", "PATCH"]
        } else {
            &[
                "None",
                "MultipartFormData",
                "FormURLEncoded",
                "JSON",
                "XML",
                "Binary",
            ]
        };
        value
            .as_u64()
            .or_else(|| text.parse().ok())
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| options.get(i).copied())
            .unwrap_or("Unsupported")
    }
    pub fn endpoint(&self) -> Result<reqwest::Url> {
        if let Some(service) = Shortener::of(self) {
            return service.endpoint(self);
        }
        if let Some(provider) = Hosted::of(self) {
            return provider.endpoint(self);
        }
        if let Some(service) = Service::of(self) {
            return service.profile_url(self);
        }
        if let Some(store) = Storage::from(self)? {
            return store.base(self);
        }
        let url = reqwest::Url::parse(self.field("RequestURL"))
            .context(tr!("Check the server address", "Проверьте адрес сервера"))?;
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none(),
            tr!(
                "Use an HTTP or HTTPS address without a password",
                "Нужен адрес HTTP или HTTPS без пароля"
            )
        );
        Ok(url)
    }
    pub fn shared_folder(&self) -> bool {
        self.0.get("LocalhostRoot").is_some()
            && matches!(Storage::from(self), Ok(Some(Storage::SharedFolder)))
    }
    pub fn host(&self) -> String {
        if self.shared_folder() {
            return self.field("LocalhostRoot").to_owned();
        }
        self.endpoint()
            .map(|u| {
                if self.0.get("RequestURL").is_some() {
                    u.origin().ascii_serialization()
                } else {
                    format!(
                        "{}{}",
                        u.host_str().unwrap_or_default(),
                        u.port().map(|n| format!(":{n}")).unwrap_or_default()
                    )
                }
            })
            .unwrap_or_default()
    }
    pub fn label(&self) -> &str {
        if let Some(service) = Shortener::of(self) {
            return service.label(self);
        }
        if let Some(provider) = Hosted::of(self) {
            return provider.label(self);
        }
        if let Some(service) = Service::of(self) {
            return service.label(self);
        }
        match Storage::from(self) {
            Ok(Some(kind)) => kind.label(self),
            _ => self.field("Body"),
        }
    }
    pub fn name(&self) -> String {
        if self.0.get("RustXService").is_none()
            && let Some(bucket) = self.0["Bucket"].as_str()
        {
            return bucket.to_owned();
        }
        let name = self.field("Name").trim();
        if name.is_empty() {
            self.host()
        } else {
            name.to_string()
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub related: crate::upload::Related,
    pub path: PathBuf,
    pub url: Option<String>,
    pub when: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: crate::i18n::Language,
    pub close_to_tray: bool,
    pub keys_paused: bool,
    pub toolbar: crate::launcher::Bar,
    pub pause_fullscreen: bool,
    pub work_area: bool,
    pub close_after_frame: bool,
    pub sheet: crate::clips::timeline::Sheet,
    pub cutout: crate::cutout::Options,
    pub vision: std::sync::Arc<crate::vision::Options>,
    pub pin_options: crate::region::PinOptions,
    pub detect_windows: bool,
    pub detect_controls: bool,
    pub guides: crate::region::Guides,
    pub pixel_template: Option<std::sync::Arc<str>>,
    pub tool_layout: Option<std::sync::Arc<crate::region::ToolLayout>>,
    pub tasks: crate::post::Tasks,
    pub profiles: Vec<std::sync::Arc<Profile>>,
    pub review: bool,
    pub effects: bool,
    pub preset: Vec<crate::effects::Effect>,
    pub output: Output,
    pub image: Option<usize>,
    pub file: Option<usize>,
    pub text: Option<usize>,
    pub strict_routes: [bool; 3],
    pub shortener: Option<usize>,
    pub sharer: Option<ShareVia>,
    pub folder: PathBuf,
    pub region: Option<crate::region::Remembered>,
    pub format: String,
    pub quality: u8,
    pub delay: crate::workflow::CaptureDelay,
    pub cursor: bool,
    pub record_cursor: Option<bool>,
    pub record_highlight: bool,
    pub highlighter: crate::highlight::Options,
    pub audio: Option<String>,
    pub video_fps: u8,
    pub gif_fps: u8,
    pub record_ms: u32,
    pub record_delay_ms: u32,
    pub encoding: crate::recording::Encoding,
    pub quick: bool,
    pub count: u8,
    pub interval: f64,
    pub series_region: Option<crate::native::Rect>,
    pub copy: bool,
    pub copy_url: bool,
    pub clipboard_url: crate::download::ClipboardUrl,
    pub clipboard_index: bool,
    pub indexer: crate::indexer::Options,
    pub binary_units: bool,
    pub files: crate::file_rules::Rules,
    pub watches: Vec<crate::watch::Rule>,
    pub after: crate::links::Policy,
    pub link_templates: std::sync::Arc<Vec<crate::links::Format>>,
    pub trust_shortener: bool,
    pub auto: bool,
    pub updates: bool,
    pub keys: Vec<Binding>,
    pub history: Vec<Entry>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            language: crate::i18n::Language::System,
            close_to_tray: true,
            keys_paused: false,
            toolbar: Default::default(),
            pause_fullscreen: false,
            work_area: false,
            close_after_frame: false,
            sheet: Default::default(),
            cutout: Default::default(),
            vision: Default::default(),
            pin_options: Default::default(),
            detect_windows: true,
            detect_controls: true,
            guides: Default::default(),
            pixel_template: None,
            tool_layout: None,
            tasks: crate::post::Tasks::default(),
            profiles: vec![],
            review: false,
            effects: false,
            preset: vec![],
            output: Output::Save,
            image: None,
            file: None,
            text: None,
            strict_routes: [false; 3],
            shortener: None,
            sharer: None,
            region: None,
            folder: dirs::picture_dir().unwrap_or_else(root).join("RustX"),
            format: "PNG".into(),
            quality: 90,
            delay: Default::default(),
            cursor: false,
            record_cursor: None,
            record_highlight: false,
            highlighter: Default::default(),
            audio: None,
            video_fps: 30,
            gif_fps: 10,
            record_ms: 0,
            record_delay_ms: 0,
            encoding: Default::default(),
            quick: false,
            count: 5,
            interval: 3.0,
            series_region: None,
            copy: true,
            copy_url: true,
            clipboard_url: Default::default(),
            clipboard_index: false,
            indexer: Default::default(),
            binary_units: false,
            files: Default::default(),
            watches: Vec::new(),
            after: Default::default(),
            link_templates: Default::default(),
            trust_shortener: false,
            auto: false,
            updates: true,
            history: vec![],
            keys: [
                ("RectangleRegion", "Control, Alt, F8"),
                ("PrintScreen", "Control, Alt, F9"),
                ("ActiveWindow", "Control, Alt, F10"),
                ("ScreenRecorder", "Control, Alt, F11"),
            ]
            .into_iter()
            .map(|(job, keys)| Binding {
                workflow: Workflow::default(),
                job: job.into(),
                keys: keys.into(),
                profile: None,
            })
            .collect(),
        }
    }
}
pub fn root() -> PathBuf {
    std::env::var_os("RUSTX_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_local_dir().unwrap().join("RustX"))
}
fn protect(bytes: &[u8], seal: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI allocates the result with LocalAlloc, even for an empty payload.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        ensure!(
            ok != 0,
            tr!(
                "Windows could not open the protected data",
                "Windows не удалось открыть защищённые данные"
            )
        );
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}
#[derive(Default)]
struct Destinations {
    links: std::collections::HashMap<Shortener, usize>,
    cloud: std::collections::HashMap<&'static str, usize>,
    custom: Vec<Option<usize>>,
    ftp: Vec<Option<usize>>,
    folders: Vec<Option<usize>>,
    s3: Option<usize>,
}
impl Destinations {
    fn sharer(
        &self,
        accounts: &Value,
        settings: &Value,
        task: &Value,
        profiles: &[std::sync::Arc<Profile>],
    ) -> Option<ShareVia> {
        let selected = settings["URLSharingServiceDestination"]
            .as_str()
            .unwrap_or_default();
        if selected == "Pushbullet" {
            return self.cloud.get(selected).copied().map(ShareVia::Profile);
        }
        if !matches!(selected, "" | "CustomURLSharingService") {
            return crate::sharing::Service::from_key(selected).map(ShareVia::Service);
        }
        let index = if task["OverrideCustomUploader"] == true {
            &task["CustomUploaderIndex"]
        } else if selected == "CustomURLSharingService"
            && accounts.get("CustomURLSharingServiceSelected").is_none()
        {
            &Value::from(0)
        } else {
            &accounts["CustomURLSharingServiceSelected"]
        };
        Self::override_index(&self.custom, index)
            .filter(|&i| profiles[i].shares_urls())
            .map(ShareVia::Profile)
    }
    fn shortener(
        &self,
        accounts: &Value,
        settings: &Value,
        task: &Value,
        profiles: &[std::sync::Arc<Profile>],
    ) -> Option<usize> {
        let kind = settings["URLShortenerDestination"]
            .as_str()
            .unwrap_or_default();
        if !matches!(kind, "" | "CustomURLShortener") {
            let provider = shorteners::ALL.into_iter().find(|s| s.key() == kind)?;
            return self.links.get(&provider).copied();
        }
        let index = if task["OverrideCustomUploader"] == true {
            &task["CustomUploaderIndex"]
        } else if kind == "CustomURLShortener"
            && accounts.get("CustomURLShortenerSelected").is_none()
        {
            &Value::from(0)
        } else {
            &accounts["CustomURLShortenerSelected"]
        };
        Self::override_index(&self.custom, index).filter(|&i| profiles[i].shortens_urls())
    }
    fn folder_selection(kind: &str) -> &'static str {
        match kind {
            "Image" => "LocalhostSelectedImages",
            "Text" => "LocalhostSelectedText",
            _ => "LocalhostSelectedFiles",
        }
    }
    fn selections(raw: &Value, kind: &str) -> [bool; 3] {
        [
            raw.get(format!("Custom{kind}UploaderSelected")).is_some(),
            raw.get(format!("FTPSelected{kind}")).is_some(),
            raw.get(Self::folder_selection(kind)).is_some(),
        ]
    }
    fn resolve(&self, v: &Value, t: &Value, overrides: &Value, kind: &str) -> Option<usize> {
        let pick = |list: &[Option<usize>], key: &str| {
            let index = match v.get(key) {
                Some(i) => usize::try_from(i.as_u64()?).ok()?,
                None => 0,
            };
            list.get(index).copied().flatten()
        };
        let request = t[format!("{kind}Destination")].as_str().unwrap_or_default();
        let request = if request == "FileUploader" {
            t[format!("{kind}FileDestination")].as_str()?
        } else {
            request
        };
        let selection = match request {
            "CustomFileUploader" => "File",
            "CustomImageUploader" => "Image",
            "CustomTextUploader" => "Text",
            _ => kind,
        };
        let custom = if overrides["OverrideCustomUploader"] == true {
            Self::override_index(&self.custom, &overrides["CustomUploaderIndex"])
        } else {
            pick(&self.custom, &format!("Custom{selection}UploaderSelected"))
        };
        let ftp = if overrides["OverrideFTP"] == true {
            Self::override_index(&self.ftp, &overrides["FTPIndex"])
        } else {
            pick(&self.ftp, &format!("FTPSelected{kind}"))
        };
        let folder = pick(&self.folders, Self::folder_selection(kind));
        match request {
            "" if overrides["OverrideCustomUploader"] == true => custom,
            "" if overrides["OverrideFTP"] == true => ftp,
            "FTP" => ftp,
            "SharedFolder" | "Localhost" => folder,
            "AmazonS3" => self.s3,
            "CustomImageUploader" | "CustomTextUploader" | "CustomFileUploader" => custom,
            "" => {
                // UploadersConfig alone may contain a selection for every
                // service. Infer a route only when a single list matches.
                // Count lists before filtering broken entries, not after.
                let selected = Self::selections(v, kind);
                let infer = !selected.contains(&true);
                match (
                    (infer || selected[0]) && !self.custom.is_empty(),
                    (infer || selected[1]) && !self.ftp.is_empty(),
                    (infer || selected[2]) && !self.folders.is_empty(),
                    infer && self.s3.is_some(),
                ) {
                    (true, false, false, false) => custom,
                    (false, true, false, false) => ftp,
                    (false, false, true, false) => folder,
                    (false, false, false, true) => self.s3,
                    _ => None,
                }
            }
            _ => self.cloud.get(request).copied(),
        }
    }
    fn override_index(list: &[Option<usize>], index: &Value) -> Option<usize> {
        list.get(usize::try_from(index.as_u64()?).ok()?)
            .copied()
            .flatten()
    }
    // Account overrides select an index within a provider. A mixed task may use
    // FTP for files, a custom HTTP server for images and a cloud account for text.
    fn routes(
        &self,
        accounts: Option<&Value>,
        defaults: &Value,
        task: &Value,
    ) -> Option<[Option<usize>; 3]> {
        let from_task = task["UseDefaultDestinations"] == false;
        if !from_task && task["OverrideFTP"] != true && task["OverrideCustomUploader"] != true {
            return None;
        }
        Some(["Image", "File", "Text"].map(|kind| {
            // Partial exports can specify only the image destination. A
            // recording started from that shortcut still needs the file route.
            let source = if from_task && task.get(format!("{kind}Destination")).is_some() {
                task
            } else {
                defaults
            };
            self.resolve(accounts.unwrap_or(&Value::Null), source, task, kind)
        }))
    }
}
fn clear_protected(p: &mut Profile, key: &str) {
    if p.field(key).starts_with("$DPAPIEncrypted$") {
        p.0[key] = "".into();
    }
}
impl Config {
    pub fn pause_folders(&mut self) {
        for r in &mut self.watches {
            r.automatic = false
        }
    }
    pub fn load() -> Result<Self> {
        let path = root().join("config.dpapi");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&protect(&fs::read(path)?, false)?)?)
    }
    pub fn save(&self) -> Result<()> {
        let dir = root();
        fs::create_dir_all(&dir)?;
        let mut f = tempfile::NamedTempFile::new_in(&dir)?;
        f.write_all(&protect(&serde_json::to_vec(self)?, true)?)?;
        f.as_file().sync_all()?;
        f.persist(dir.join("config.dpapi"))?;
        Ok(())
    }
    fn add(&mut self, mut p: Profile) -> Result<usize> {
        Service::reset_publication(&mut p);
        PublicHost::reset_publication(&mut p);
        p.validate()?;
        if let Some(i) = self.profiles.iter().position(|v| v.0 == p.0) {
            return Ok(i);
        }
        self.profiles.push(p.into());
        Ok(self.profiles.len() - 1)
    }
    fn add_uploader(&mut self, profile: Profile) -> Result<()> {
        let next = self.profiles.len();
        let i = self.add(profile)?;
        if i != next {
            return Ok(());
        }
        // A standalone .sxcu adds a server. It must not redirect existing
        // shortcuts or fill a destination an earlier backup left unavailable.
        let p = &self.profiles[i];
        let untyped = p.destination("None");
        for (slot, (route, flag, kind)) in [
            (&mut self.image, "ImageUploader", "img"),
            (&mut self.file, "FileUploader", "file"),
            (&mut self.text, "TextUploader", "text"),
        ]
        .into_iter()
        .enumerate()
        {
            if route.is_none()
                && !self.strict_routes[slot]
                && (p.destination(flag) || (untyped && kind != "text"))
                && p.supports(kind)
            {
                *route = Some(i);
            }
        }
        if p.shortens_urls() {
            self.shortener.get_or_insert(i);
        }
        if p.shares_urls() {
            self.sharer.get_or_insert(ShareVia::Profile(i));
        }
        Ok(())
    }
    pub fn import(self, path: &Path) -> Result<(Self, String)> {
        let mut docs = vec![];
        if path.is_dir() {
            for name in CONFIGS {
                let p = path.join(name);
                if p.try_exists()? {
                    docs.push(parse(fs::File::open(p)?)?)
                }
            }
        } else if matches!(
            path.extension()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "sxb" | "zip"
        ) {
            let mut archive = zip::ZipArchive::new(fs::File::open(path)?)?;
            ensure!(
                archive.len() <= 4096,
                tr!("Too many archive entries", "Слишком много записей в архиве")
            );
            let mut found = [false; CONFIGS.len()];
            for i in 0..archive.len() {
                let file = archive.by_index(i)?;
                let slot = {
                    let name = file.name().unwrap_or_default();
                    let basename = name.rsplit(['/', '\\']).next().unwrap_or_default();
                    CONFIGS
                        .iter()
                        .position(|n| n.eq_ignore_ascii_case(basename))
                };
                if let Some(slot) = slot {
                    ensure!(
                        !found[slot],
                        tr_format!(
                            "Duplicate {}. Import a single set of JSON files.",
                            "Повторяется {}. Импортируйте один набор JSON.",
                            CONFIGS[slot]
                        )
                    );
                    found[slot] = true;
                    docs.push(parse(file)?);
                }
            }
        } else {
            let doc = parse(fs::File::open(path)?)?;
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sxcu"))
            {
                ensure!(
                    doc.get("RequestURL").is_some(),
                    tr!("Invalid RequestURL", "Неверный RequestURL")
                );
            }
            docs.push(doc)
        }
        self.merge(docs)
    }
    fn merge(mut self, mut docs: Vec<Value>) -> Result<(Self, String)> {
        ensure!(
            !docs.is_empty(),
            tr!("No ShareX files found", "Файлы ShareX не найдены")
        );
        let mut skipped = 0;
        for doc in &mut docs {
            destinations::normalize(doc);
            actions::normalize(doc, &mut skipped);
        }
        let mut unavailable = 0;
        let mut blank_urls = 0;
        let mut invalid_profiles = 0;
        let mut missing_tokens = 0;
        let mut unknown_actions = 0;
        let mut invalid_keys = 0;
        let mut shortener_issue = None;
        let mut destinations = Destinations::default();
        let defaults = docs
            .iter()
            .filter(|doc| doc.get("RequestURL").is_none() && doc.get("RustXService").is_none())
            .find_map(|doc| doc.get("DefaultTaskSettings"))
            .unwrap_or(&Value::Null);
        let task_overrides = || {
            docs.iter()
                .filter(|doc| doc.get("RequestURL").is_none() && doc.get("RustXService").is_none())
                .filter_map(|doc| doc["Hotkeys"].as_array())
                .flatten()
                .map(|v| &v["TaskSettings"])
                .filter(|t| t["UseDefaultDestinations"] == false)
        };
        let uses_hastebin = defaults["TextDestination"] == "Hastebin"
            || task_overrides().any(|t| t["TextDestination"] == "Hastebin");
        let mut upload = false;
        let mut accounts = None;
        for v in &docs {
            if v.get("RequestURL").is_some() {
                self.add_uploader(Profile(v.clone()))?;
            } else if v.get("RustXService").is_some() {
                let profile = Profile(v.clone());
                ensure!(
                    Service::of(&profile).is_some()
                        || Hosted::of(&profile).is_some()
                        || Shortener::of(&profile).is_some(),
                    tr!("Unsupported cloud service", "Сервис не поддерживается")
                );
                self.add(profile)?;
            } else if Service::config(v)
                || Hosted::config(v)
                || Shortener::config(v)
                || v.get("CustomUploadersList").is_some()
                || v.get("CustomUploaders").is_some()
                || v.get("FTPAccountList").is_some()
                || v.get("LocalhostAccountList").is_some()
                || v.get("AmazonS3Settings").is_some()
            {
                ensure!(
                    accounts.is_none(),
                    tr!(
                        "Multiple uploader configurations. Import one set of accounts at a time.",
                        "Несколько конфигураций серверов. Импортируйте один набор профилей за раз."
                    )
                );
                accounts = Some(v);
                let list = v["CustomUploadersList"]
                    .as_array()
                    .or(v["CustomUploaders"].as_array())
                    .map_or(&[][..], Vec::as_slice);
                let ftp = v["FTPAccountList"]
                    .as_array()
                    .map_or(&[][..], Vec::as_slice);
                let folders = v["LocalhostAccountList"]
                    .as_array()
                    .map_or(&[][..], Vec::as_slice);
                ensure!(
                    list.len() + ftp.len() + folders.len() <= 512,
                    tr!("Too many profiles", "Слишком много профилей")
                );
                destinations.custom = list
                    .iter()
                    .map(|raw| {
                        raw.get("RequestURL")?;
                        self.add(Profile(raw.clone())).ok()
                    })
                    .collect();
                destinations.ftp = ftp
                    .iter()
                    .map(|raw| {
                        let mut p = Profile(raw.clone());
                        let obj = p.0.as_object_mut()?;
                        obj.entry("Protocol").or_insert_with(|| Value::from("FTP"));
                        if obj.contains_key("RequestURL")
                            || obj.contains_key("Bucket")
                            || obj.contains_key("RustXService")
                        {
                            return None;
                        }
                        obj.remove("Keypath");
                        obj.remove("Passphrase");
                        obj.remove("FTPSCertificateLocation");
                        obj.insert("AllowPlainFTP".into(), false.into());
                        if obj.get("Protocol").and_then(Value::as_str) == Some("SFTP") {
                            obj.insert("HostKeySHA256".into(), "".into());
                        }
                        clear_protected(&mut p, "Password");
                        self.add(p).ok()
                    })
                    .collect();
                destinations.folders = folders
                    .iter()
                    .map(|raw| {
                        let profile = crate::storage::folder::account(raw)?;
                        self.add(profile).ok()
                    })
                    .collect();
                let blank = list
                    .iter()
                    .zip(&destinations.custom)
                    .filter(|(raw, slot)| {
                        slot.is_none()
                            && raw["RequestURL"]
                                .as_str()
                                .is_none_or(|url| url.trim().is_empty())
                    })
                    .count();
                let unavailable = destinations
                    .ftp
                    .iter()
                    .chain(&destinations.custom)
                    .chain(&destinations.folders)
                    .filter(|v| v.is_none())
                    .count();
                skipped += unavailable;
                blank_urls += blank;
                invalid_profiles += unavailable - blank;
                let mut s3 = Profile(v["AmazonS3Settings"].clone());
                destinations.s3 = None;
                if !s3.field("Bucket").is_empty()
                    && s3.0.get("RequestURL").is_none()
                    && s3.0.get("RustXService").is_none()
                {
                    clear_protected(&mut s3, "SecretAccessKey");
                    destinations.s3 = self.add(s3).ok();
                    skipped += usize::from(destinations.s3.is_none());
                }
                destinations.cloud.clear();
                for (provider, account) in Hosted::accounts(v, uses_hastebin) {
                    let needs_access = provider.missing_access(&account).is_some();
                    if let Ok(index) = self.add(account) {
                        missing_tokens += usize::from(needs_access);
                        destinations.cloud.insert(provider.name(), index);
                    } else {
                        invalid_profiles += 1;
                        skipped += 1;
                    }
                }
                for account in Service::accounts(v) {
                    let service = Service::of(&account).unwrap();
                    let needs_token = service.missing_access(&account);
                    match self.add(account) {
                        Ok(idx) => {
                            missing_tokens += usize::from(needs_token);
                            destinations.cloud.insert(service.name(), idx);
                        }
                        Err(_) => {
                            skipped += 1;
                            invalid_profiles += 1;
                        }
                    }
                }
            } else if !v.is_object()
                || (v.get("DefaultTaskSettings").is_none()
                    && v.get("Hotkeys").is_none()
                    && !v["ActionsToolbarList"].is_array())
            {
                bail!(tr!(
                    "Choose an .sxcu file or a ShareX configuration",
                    "Нужен профиль .sxcu или конфигурация ShareX"
                ))
            }
        }
        for rule in &mut self.watches {
            rule.enabled = false;
            rule.automatic = false
        }
        let raw = accounts.unwrap_or(&Value::Null);
        for host in PasteHost::ALL {
            let selected = defaults["TextDestination"] == host.key();
            if !selected
                && !task_overrides().any(|t| t["TextDestination"] == host.key())
                && !host.configured(raw)
            {
                continue;
            }
            let account = host.profile(raw);
            let needs_key = Hosted::Paste(host).missing_access(&account).is_some();
            match self.add(account) {
                Ok(i) => {
                    missing_tokens += usize::from(needs_key);
                    destinations.cloud.insert(host.key(), i);
                }
                Err(_) => {
                    invalid_profiles += 1;
                    skipped += 1;
                }
            }
        }
        // These hosts can be selected in a task even without an uploader file.
        // Ignore factory settings unless the host is selected or configured.
        for host in PublicHost::ALL {
            let selected = ["Image", "File", "Text"].map(|kind| host.selected(defaults, kind));
            let used = selected.contains(&true)
                || task_overrides().any(|t| {
                    ["Image", "File", "Text"]
                        .iter()
                        .any(|kind| host.selected(t, kind))
                });
            if !used && !host.configured(raw) {
                continue;
            }
            let account = host.profile(raw);
            let needs_key = host.needs_key(&account);
            match self.add(account) {
                Ok(i) => {
                    missing_tokens += usize::from(needs_key);
                    destinations.cloud.insert(host.key(), i);
                }
                Err(_) => {
                    invalid_profiles += 1;
                    skipped += 1;
                }
            }
        }
        // Resolve once, after all providers have been read. Explicit choices
        // without matching accounts cannot inherit a previous server.
        for (slot, (route, kind, input)) in [
            (&mut self.image, "Image", "img"),
            (&mut self.file, "File", "file"),
            (&mut self.text, "Text", "text"),
        ]
        .into_iter()
        .enumerate()
        {
            let explicit = defaults.get(format!("{kind}Destination")).is_some()
                || Destinations::selections(raw, kind).contains(&true);
            if explicit || (accounts.is_some() && route.is_none() && !self.strict_routes[slot]) {
                *route = destinations
                    .resolve(raw, defaults, defaults, kind)
                    .filter(|&i| self.profiles[i].supports(input));
                self.strict_routes[slot] = explicit;
                if route.is_none() && explicit {
                    skipped += 1;
                    unavailable += 1;
                }
            }
        }
        for provider in shorteners::ALL {
            let selected = |task: &Value| task["URLShortenerDestination"] == provider.key();
            let used = selected(defaults) || task_overrides().any(selected);
            if provider.configured(raw) || used {
                if matches!(
                    provider,
                    Shortener::Yourls | Shortener::Polr | Shortener::Bitly | Shortener::Kutt
                ) && !provider.configured(raw)
                {
                    continue;
                }
                if let Ok(i) = self.add(provider.profile(raw)) {
                    destinations.links.insert(provider, i);
                } else {
                    skipped += 1;
                }
            }
        }
        if raw.get("CustomURLSharingServiceSelected").is_some()
            || defaults.get("URLSharingServiceDestination").is_some()
        {
            self.sharer = destinations.sharer(raw, defaults, defaults, &self.profiles);
            if self.sharer.is_none() && defaults.get("URLSharingServiceDestination").is_some() {
                skipped += 1;
            }
        }
        if raw.get("CustomURLShortenerSelected").is_some()
            || defaults.get("URLShortenerDestination").is_some()
        {
            self.shortener = destinations.shortener(raw, defaults, defaults, &self.profiles);
            if self.shortener.is_none() && defaults.get("URLShortenerDestination").is_some() {
                skipped += 1;
                shortener_issue = Some(
                    if defaults["URLShortenerDestination"] == "BITLY"
                        && !Shortener::Bitly.configured(raw)
                    {
                        tr!("Bitly token missing", "Нет токена Bitly")
                    } else {
                        tr!("Shortener unavailable", "Нет сокращателя ссылок")
                    },
                );
            }
        }
        for v in &docs {
            // A standalone uploader may contain extension fields named like app settings.
            if v.get("RequestURL").is_some() || v.get("RustXService").is_some() {
                continue;
            }
            if v.get("DefaultTaskSettings").is_some() || v["ActionsToolbarList"].is_array() {
                self.toolbar.import(v, &mut skipped);
            }
            if let Some(t) = v.get("DefaultTaskSettings") {
                if let Some(binary) = v["BinaryUnits"].as_bool() {
                    self.binary_units = binary;
                }
                if let Some(pause) = v["DisableHotkeys"].as_bool() {
                    self.keys_paused = pause;
                }
                if let Some(pause) = v["DisableHotkeysOnFullscreen"].as_bool() {
                    self.pause_fullscreen = pause;
                }
                crate::watch::import(
                    t,
                    None,
                    None,
                    Default::default(),
                    &mut self.watches,
                    &mut skipped,
                );
                if let Some(list) = v["ClipboardContentFormats"].as_array() {
                    self.link_templates = crate::links::formats(list, &mut skipped);
                }
                if let Some(seconds) = v["AutoCaptureRepeatTime"].as_f64() {
                    self.interval = (seconds.clamp(1.0, 86400.0) * 1000.0).round() / 1000.0;
                }
                if let Some(area) = v.get("AutoCaptureRegion") {
                    self.series_region = crate::workflow::rectangle(area).map(|r| r.rect);
                }
                let global = Workflow::import(t, true, &mut skipped);
                upload |= global.upload == Some(true);
                global.apply(&mut self);
                if v["UseCustomScreenshotsPath"] == true {
                    if let Some(p) = Workflow::default_folder(&v["CustomScreenshotsPath"]) {
                        self.folder = p
                    } else {
                        skipped += 1
                    }
                }
            }
            if let Some(h) = v["Hotkeys"].as_array() {
                let mut keys = vec![];
                for item in h {
                    let t = &item["TaskSettings"];
                    let routes = destinations
                        .routes(accounts, defaults, t)
                        .map(|mut routes| {
                            for (slot, kind) in routes.iter_mut().zip(["img", "file", "text"]) {
                                *slot = slot.filter(|&i| self.profiles[i].supports(kind));
                            }
                            routes
                        });
                    let mut workflow = Workflow::import(t, false, &mut skipped);
                    if t["Job"] == "CustomWindow" {
                        let source = if t["UseDefaultCaptureSettings"] == false {
                            t
                        } else {
                            defaults
                        };
                        workflow.window_title = source["CaptureSettings"]["CaptureCustomWindow"]
                            .as_str()
                            .filter(|s| {
                                !s.trim().is_empty()
                                    && s.encode_utf16().count() < 511
                                    && !s.chars().any(char::is_control)
                            })
                            .map(str::to_owned);
                    }
                    if t["WatchFolderList"].is_array() {
                        let single =
                            routes.and_then(|[a, b, c]| if a == b && b == c { a } else { None });
                        crate::watch::import(
                            t,
                            single,
                            routes.filter(|_| single.is_none()),
                            workflow.files.clone(),
                            &mut self.watches,
                            &mut skipped,
                        );
                    }
                    let Some(job) = crate::jobs::imported(t["Job"].as_str().unwrap_or("")) else {
                        skipped += 1;
                        unknown_actions += 1;
                        continue;
                    };
                    let info = &item["HotkeyInfo"];
                    let mut combo = info["Hotkey"].as_str().unwrap_or("").to_string();
                    if info["Win"] == true {
                        combo.push_str(", Win")
                    }
                    if crate::native::combo(&combo).is_none() {
                        skipped += 1;
                        invalid_keys += 1;
                        continue;
                    }
                    // A local export must survive a missing ShareX uploader override.
                    if crate::jobs::local_tool(job) {
                        workflow.upload = Some(false);
                        keys.push(Binding {
                            workflow,
                            keys: combo,
                            job: job.into(),
                            profile: None,
                        });
                        continue;
                    }
                    let mut profile = None;
                    let own_sharer = t["UseDefaultDestinations"] == false
                        && t.get("URLSharingServiceDestination").is_some();
                    let share_settings = if own_sharer { t } else { defaults };
                    if own_sharer
                        || (t["OverrideCustomUploader"] == true
                            && share_settings["URLSharingServiceDestination"]
                                == "CustomURLSharingService")
                    {
                        workflow.sharer = destinations
                            .sharer(raw, share_settings, t, &self.profiles)
                            .map_or(LinkRoute::Missing, LinkRoute::Profile);
                    }
                    let own = t["UseDefaultDestinations"] == false
                        && t.get("URLShortenerDestination").is_some();
                    let link_settings = if own { t } else { defaults };
                    let link_override = own
                        || (t["OverrideCustomUploader"] == true
                            && (job == "ShortenURL"
                                || link_settings["URLShortenerDestination"]
                                    == "CustomURLShortener"));
                    if link_override {
                        let short = destinations.shortener(raw, link_settings, t, &self.profiles);
                        if job == "ShortenURL" {
                            if short.is_none() {
                                skipped += 1;
                                continue;
                            }
                            profile = short;
                        } else {
                            workflow.shortener =
                                short.map_or(LinkRoute::Missing, LinkRoute::Profile);
                        }
                    }
                    if job != "ShortenURL"
                        && job != "StopUploads"
                        && let Some(routes) = routes
                    {
                        if matches!(job, "UploadText" | "IndexFolder") {
                            profile = routes[2].filter(|&i| self.profiles[i].supports("text"));
                            if profile.is_none() {
                                skipped += 1;
                                continue;
                            }
                        } else {
                            // A region shortcut can finish as a still or a recording.
                            // Preserve all three destinations even if one is unavailable.
                            workflow.routes = Some(routes);
                            let mixed = crate::jobs::file_upload(job)
                                || matches!(
                                    job,
                                    "ClipboardUpload" | "ClipboardUploadWithContentViewer"
                                );
                            let primary =
                                usize::from(crate::jobs::Recorder::from_job(job).is_some());
                            if (mixed && routes.iter().all(Option::is_none))
                                || (!mixed && routes[primary].is_none())
                            {
                                skipped += 1;
                                unavailable += 1;
                                workflow.upload = Some(false);
                            }
                        }
                    }
                    upload |= workflow.upload == Some(true);
                    keys.push(Binding {
                        workflow,
                        keys: combo,
                        job: job.into(),
                        profile,
                    });
                }
                if !keys.is_empty() || h.is_empty() {
                    self.keys = keys;
                }
            }
        }
        self.auto = false;
        self.trust_shortener = false;
        let mut msg = tr_format!(
            "Servers {} · shortcuts {} · skipped {}",
            "Серверов {} · сочетаний {} · пропущено {}",
            self.profiles.len(),
            self.keys.len(),
            skipped
        );
        if skipped > 0 {
            // Only report categories. Imported names, URLs and task descriptions can contain secrets.
            let other = skipped
                - blank_urls
                - invalid_profiles
                - unknown_actions
                - invalid_keys
                - unavailable
                - usize::from(shortener_issue.is_some());
            let mut reasons = Vec::new();
            for (count, label) in [
                (blank_urls, tr!("empty RequestURL", "пустой RequestURL")),
                (
                    invalid_profiles,
                    tr!("invalid profiles", "некорректные профили"),
                ),
                (
                    unknown_actions,
                    tr!("unsupported actions", "действия без поддержки"),
                ),
                (
                    invalid_keys,
                    tr!("invalid shortcuts", "некорректные клавиши"),
                ),
                (
                    unavailable,
                    tr!("unavailable destinations", "недоступные назначения"),
                ),
                (other, tr!("other settings", "прочие настройки")),
            ] {
                if count > 0 {
                    reasons.push(format!("{label} × {count}"));
                }
            }
            if let Some(reason) = shortener_issue {
                reasons.push(reason.to_owned());
            }
            msg.push_str(&format!(" ({})", reasons.join(", ")));
        }
        if missing_tokens > 0 {
            msg.push_str(&tr_format!(
                " · missing credentials × {missing_tokens}",
                " · нужны данные доступа × {missing_tokens}"
            ));
        }
        if upload {
            msg.push_str(tr!(
                " · enable automatic uploads manually",
                " · включите автоотправку вручную"
            ))
        }
        Ok((self, msg))
    }
}
fn parse(input: impl Read) -> Result<Value> {
    let mut data = vec![];
    input.take(MAX + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() <= MAX as usize,
        tr!("Settings exceed 8 MB", "Настройки больше 8 МБ")
    );
    serde_json::from_slice(data.strip_prefix(&[239, 187, 191]).unwrap_or(&data))
        .context(tr!("Invalid ShareX JSON", "Некорректный JSON ShareX"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn legacy_settings_keep_the_tray_and_respect_opt_out() {
        let legacy: Config = serde_json::from_value(json!({})).unwrap();
        assert!(legacy.close_to_tray && legacy.snapshot(None).close_to_tray);
        let disabled: Config = serde_json::from_value(json!({"close_to_tray":false})).unwrap();
        assert!(!disabled.close_to_tray && !disabled.snapshot(None).close_to_tray);
    }

    #[test]
    fn after_upload_actions_templates_and_shortcut_inheritance() {
        let app = json!({
            "DefaultTaskSettings":{
                "AfterUploadJob":"ShowAfterUploadWindow, CopyURLToClipboard, ShowQRCode",
                "AdvancedSettings":{
                    "ClipboardContentFormat":"[img]$url[/img]",
                    "AutoShortenURLLength":100,
                    "AutoCloseAfterUploadForm":true
                }
            },
            "ClipboardContentFormats":[
                {"Description":"Photo","Format":"![]($url)"},
                {"Description":"Private","Format":"$url $deletionurl"}
            ]
        });
        let keys = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"F7"},"TaskSettings":{
                "Job":"FileUpload","UseDefaultAfterUploadJob":false,
                "AfterUploadJob":"UseURLShortener","UseDefaultAdvancedSettings":false,
                "AdvancedSettings":{"AutoShortenURLLength":0,"ClipboardContentFormat":""}
            }},
            {"HotkeyInfo":{"Hotkey":"F8"},"TaskSettings":{
                "Job":"ClipboardUpload","UseDefaultAfterUploadJob":true,"AfterUploadJob":"None"
            }}
        ]});
        let original = Config {
            trust_shortener: true,
            ..Config::default()
        };
        let (c, _) = original.merge(vec![app, keys]).unwrap();
        assert!(!c.trust_shortener);
        assert_eq!(c.link_templates.len(), 1);
        assert_eq!(c.link_templates[0].name, "Photo");
        let file = c.snapshot(Some(&c.keys[0]));
        assert!(
            !file.copy_url && !file.tasks.link_qr && file.after.wants_short("https://example.org")
        );
        assert_eq!(file.after.template(), "$result");
        assert_eq!(file.after.panel, Some(false));
        let clip = c.snapshot(Some(&c.keys[1]));
        assert!(
            clip.copy_url && clip.tasks.link_qr && !clip.after.wants_short("https://example.org")
        );
        assert_eq!(clip.after.threshold, Some(100));
        assert_eq!(clip.after.template(), "[img]$url[/img]");
        assert_eq!(clip.after.panel, Some(true));
        assert_eq!(clip.after.close, Some(true));
    }
    #[test]
    fn network_monitor_imports_as_a_standalone_tool() {
        let pref = json!({"ActionsToolbarList":["NetworkMonitor","MonitorTest"]});
        let hot = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F2"},"TaskSettings":{"Job":"NetworkMonitor","OverrideCustomUploader":true,"CustomUploaderIndex":111,"AfterCaptureJob":"UploadImageToHost"}}]});
        let (cfg, _) = Config::default().merge(vec![pref, hot]).unwrap();
        assert_eq!(cfg.keys.len(), 1);
        assert_eq!(cfg.keys[0].job, "NetworkMonitor");
        assert!(cfg.keys[0].profile.is_none());
        assert_eq!(cfg.keys[0].workflow.upload, Some(false));
        assert_eq!(cfg.toolbar.items, ["NetworkMonitor", "MonitorTest"]);
    }
    #[test]
    fn pixel_editor_imports_as_a_standalone_tool() {
        let pref = json!({"ActionsToolbarList":["PixelEditor","MonitorTest"]});
        let hot = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F2"},"TaskSettings":{"Job":"PixelEditor","OverrideCustomUploader":true,"CustomUploaderIndex":111,"AfterCaptureJob":"UploadImageToHost"}}]});
        let (cfg, _) = Config::default().merge(vec![pref, hot]).unwrap();
        assert_eq!(cfg.keys.len(), 1);
        assert_eq!(cfg.keys[0].job, "PixelEditor");
        assert!(cfg.keys[0].profile.is_none());
        assert_eq!(cfg.keys[0].workflow.upload, Some(false));
        assert_eq!(cfg.toolbar.items, ["PixelEditor", "MonitorTest"]);
    }
    #[test]
    fn sharex_action_inventory_imports_each_binding() {
        // HotkeyType, ShareX/Enums.cs at 706503d26e, excluding None.
        let actions = "
            FileUpload FolderUpload ClipboardUpload ClipboardUploadWithContentViewer UploadText
            UploadURL DragDropUpload ShortenURL StopUploads PrintScreen ActiveWindow CustomWindow
            ActiveMonitor RectangleRegion RectangleTransparent CustomRegion LastRegion
            ScrollingCapture AutoCapture StartAutoCapture StopAutoCapture ScreenRecorder
            ScreenRecorderActiveWindow ScreenRecorderCustomRegion StartScreenRecorder
            ScreenRecorderGIF ScreenRecorderGIFActiveWindow ScreenRecorderGIFCustomRegion
            StartScreenRecorderGIF StopScreenRecording PauseScreenRecording AbortScreenRecording
            ColorPicker ScreenColorPicker Ruler ClassicRuler MouseHighlighter PinToScreen
            PinToScreenFromScreen PinToScreenFromClipboard PinToScreenFromFile
            PinToScreenCloseAll ImageEditor PhotoEditor PixelEditor ImageBeautifier ImageEffects
            ImageViewer BackgroundRemover ImageComparer IconConverter ImageCombiner ImageSplitter
            ImageResizer ImageConverter ImageWatermark ImageThumbnailer VideoConverter
            VideoTrimmer VideoThumbnailer AnalyzeImage OCR QRCode QRCodeDecodeFromScreen
            QRCodeScanRegion HashCheck Metadata StripMetadata IndexFolder ClipboardViewer
            BorderlessWindow ActiveWindowBorderless ActiveWindowTopMost InspectWindow
            NetworkMonitor MonitorTest DisableHotkeys OpenMainWindow OpenScreenshotsFolder
            OpenHistory OpenImageHistory ToggleActionsToolbar ToggleTrayMenu ExitShareX
            AnimatedGifTrimmer
        ";
        for action in actions.split_whitespace() {
            let input = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F2"},"TaskSettings":{"Job":action}}]});
            let (cfg, _) = Config::default().merge(vec![input]).unwrap();
            assert_eq!(cfg.keys.len(), 1, "{action}");
            assert_eq!(cfg.keys[0].keys, "Control, F2", "{action}");
            assert_eq!(
                cfg.keys[0].job,
                crate::jobs::imported(action).unwrap(),
                "{action}"
            );
        }
    }
    #[test]
    fn custom_window_import_resolves_title_for_each_binding() {
        let prefs =
            json!({"DefaultTaskSettings":{"CaptureSettings":{"CaptureCustomWindow":"Default"}}});
        let hot = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"F4"},"TaskSettings":{"Job":"CustomWindow"}},
            {"HotkeyInfo":{"Hotkey":"F5"},"TaskSettings":{"Job":"CustomWindow","UseDefaultCaptureSettings":false,"CaptureSettings":{"CaptureCustomWindow":"Урок"}}},
            {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{"Job":"CustomWindow","UseDefaultCaptureSettings":false}}
        ]});
        let (cfg, _) = Config::default().merge(vec![hot, prefs]).unwrap();
        let titles: Vec<_> = cfg
            .keys
            .iter()
            .map(|k| k.workflow.window_title.as_deref())
            .collect();
        assert_eq!(titles, [Some("Default"), Some("Урок"), None]);
    }
    #[test]
    fn photo_editor_imports_as_a_standalone_tool() {
        let pref = json!({"ActionsToolbarList":["PhotoEditor","MonitorTest"]});
        let hot = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F2"},"TaskSettings":{"Job":"PhotoEditor","OverrideCustomUploader":true,"CustomUploaderIndex":111,"AfterCaptureJob":"UploadImageToHost"}}]});
        let (cfg, _) = Config::default().merge(vec![pref, hot]).unwrap();
        assert_eq!(cfg.keys.len(), 1);
        assert_eq!(cfg.keys[0].job, "PhotoEditor");
        assert!(cfg.keys[0].profile.is_none());
        assert_eq!(cfg.keys[0].workflow.upload, Some(false));
        assert_eq!(cfg.toolbar.items, ["PhotoEditor", "MonitorTest"]);
    }
    #[test]
    fn window_commands_and_hotkey_options_follow_sharex() {
        let settings = json!({"DisableHotkeys":true,"DisableHotkeysOnFullscreen":true,"DefaultTaskSettings":{"ToolsSettings":{"BorderlessWindowSettings":{"ExcludeTaskbarArea":true,"AutoCloseWindow":false,"WindowTitle":"Ignore this title"}}}});
        let names = [
            "BorderlessWindow",
            "InspectWindow",
            "ActiveWindowBorderless",
            "ActiveWindowTopMost",
            "DisableHotkeys",
            "ToggleActionsToolbar",
            "ToggleTrayMenu",
            "ExitShareX",
            "MonitorTest",
        ];
        let hotkeys=names.iter().enumerate().map(|(i,name)|json!({
            "HotkeyInfo":{"Hotkey":format!("Control, NumPad{}",i+1)},
            "TaskSettings":{"Job":name,"OverrideCustomUploader":true,"CustomUploaderIndex":99,"UseDefaultToolsSettings":i!=2,
                "ToolsSettings":{"BorderlessWindowSettings":{"ExcludeTaskbarArea":false,"AutoCloseWindow":true}}}
        })).collect::<Vec<_>>();
        let (cfg, _) = Config::default()
            .merge(vec![settings, json!({"Hotkeys":hotkeys})])
            .unwrap();
        assert_eq!(cfg.keys.len(), names.len());
        assert!(cfg.keys_paused && cfg.pause_fullscreen && cfg.work_area && !cfg.close_after_frame);
        for (i, (binding, name)) in cfg.keys.iter().zip(names).enumerate() {
            assert_eq!(binding.job, name);
            let plan = cfg.snapshot(Some(binding));
            assert_eq!(plan.work_area, i != 2);
            assert_eq!(plan.close_after_frame, i == 2);
            assert!(!plan.auto && binding.profile.is_none());
        }
        assert!(
            !serde_json::to_string(&cfg)
                .unwrap()
                .contains("Ignore this title")
        );
    }
    #[test]
    fn import_report_explains_skips_without_profile_data() {
        let prefs = json!({"DefaultTaskSettings":{"URLShortenerDestination":"BITLY"}});
        let uploaders = json!({"CustomUploadersList":[{"Name":"private name","RequestURL":""},{"RequestURL":"  "},{"RequestURL":"https://example.invalid/private-url"}]});
        let hot = json!({"Hotkeys":[{"TaskSettings":{"Job":"private action"}},{"HotkeyInfo":{"Hotkey":"private key"},"TaskSettings":{"Job":"PrintScreen"}}]});
        let (_, msg) = Config::default()
            .merge(vec![prefs, uploaders, hot])
            .unwrap();
        assert!(msg.contains("RequestURL × 2") && msg.contains("Bitly"));
        assert!(msg.contains("× 1") && !msg.contains("private"));
    }
    #[test]
    fn folder_index_preserves_text_destination_and_shortcut_options() {
        let prefs = json!({"BinaryUnits":true,"DefaultTaskSettings":{"ToolsSettings":{"IndexerSettings":{"Output":"Json","MaxDepthLevel":3,"UseCustomCSSFile":true,"CustomCSSFilePath":"do not read"}},"UploadSettings":{"ClipboardUploadAutoIndexFolder":true}}});
        let hot = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F3"},"TaskSettings":{"Job":"IndexFolder","UseDefaultDestinations":false,"TextDestination":"CustomTextUploader","UseDefaultToolsSettings":false,"ToolsSettings":{"IndexerSettings":{"Output":0,"SkipFiles":true,"MaxDepthLevel":2,"IndentationText":"--"}}}},
        {"HotkeyInfo":{"Hotkey":"Control, F4"},"TaskSettings":{"Job":"ClipboardUpload","UseDefaultUploadSettings":false,"UploadSettings":{"ClipboardUploadAutoIndexFolder":false}}}]});
        let servers = json!({"CustomUploadersList":[{"RequestURL":"https://example.invalid","DestinationType":"TextUploader"}],"CustomTextUploaderSelected":0});
        let (cfg, _) = Config::default().merge(vec![prefs, hot, servers]).unwrap();
        assert_eq!(cfg.keys.len(), 2);
        assert_eq!(cfg.indexer.output, crate::indexer::Format::Json);
        assert_eq!(cfg.indexer.max_depth_level, 3);
        assert!(cfg.clipboard_index && cfg.binary_units);
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(plan.text, Some(0));
        assert_eq!(plan.indexer.output, crate::indexer::Format::Txt);
        assert_eq!(plan.indexer.indentation_text, "--");
        assert!(plan.indexer.skip_files && plan.binary_units);
        let second = cfg.snapshot(Some(&cfg.keys[1]));
        assert!(!second.clipboard_index);
        assert_eq!(second.indexer, cfg.indexer);
        assert!(!serde_json::to_string(&cfg).unwrap().contains("do not read"));
    }
    #[test]
    fn image_tools_import_global_and_override_settings() {
        let settings = json!({"DefaultTaskSettings":{"ToolsSettings":{"BackgroundRemoverOptions":{"SelectedModelFileName":"test.onnx","SelectedDevice":"GPU"},"AIOptions":{"Provider":1,"GeminiModel":"example","GeminiAPIKey":"hidden"}}}});
        let hot = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F3"},"TaskSettings":{"Job":"AnalyzeImage","UseDefaultToolsSettings":false,"ToolsSettings":{"AIOptions":{"Provider":"OpenAILegacy","OpenAIModel":"other","Input":"test"},"BackgroundRemoverOptions":{"SelectedModelFileName":"../untrusted.onnx","SelectedDevice":2}}}}]});
        let (cfg, _) = Config::default().merge(vec![settings, hot]).unwrap();
        assert_eq!(cfg.cutout.model, "test.onnx");
        assert!(cfg.cutout.device == crate::cutout::Device::Gpu);
        assert!(cfg.vision.provider == crate::vision::Provider::Gemini);
        assert!(cfg.vision.key.is_empty());
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert!(plan.vision.provider == crate::vision::Provider::Legacy);
        assert_eq!(plan.vision.model, "other");
        assert_eq!(plan.vision.prompt, "test");
        assert!(plan.cutout.model.is_empty());
        assert!(plan.cutout.device == crate::cutout::Device::Cpu);
    }
    #[test]
    fn image_viewer_and_metadata_ignore_expired_server_settings() {
        let names = [
            "ImageViewer",
            "Metadata",
            "BackgroundRemover",
            "AnalyzeImage",
        ];
        let hotkeys=names.iter().enumerate().map(|(i,name)|json!({
            "HotkeyInfo":{"Hotkey":format!("Control, F{}",i+1)},
            "TaskSettings":{"Job":name,"OverrideCustomUploader":true,"CustomUploaderIndex":99,"AfterCaptureJob":"UploadImageToHost"}
        })).collect::<Vec<_>>();
        let (cfg, _) = Config::default()
            .merge(vec![json!({"Hotkeys":hotkeys})])
            .unwrap();
        assert_eq!(cfg.keys.len(), names.len());
        for (binding, name) in cfg.keys.iter().zip(names) {
            assert_eq!(binding.job, name);
            assert_eq!(binding.profile, None);
            assert_eq!(binding.workflow.upload, Some(false));
        }
    }
    #[test]
    fn image_tools_import_independently_of_upload_accounts() {
        let names = [
            "ImageResizer",
            "ImageSplitter",
            "ImageWatermark",
            "IconConverter",
            "ImageConverter",
        ];
        let hotkeys=names.iter().enumerate().map(|(i,name)|json!({
            "HotkeyInfo":{"Hotkey":format!("Control, F{}",i+1)},
            "TaskSettings":{"Job":name,"OverrideCustomUploader":true,"CustomUploaderIndex":99,"UseDefaultDestinations":false,"ImageDestination":"CustomImageUploader"}
        })).collect::<Vec<_>>();
        let (cfg, _) = Config::default()
            .merge(vec![json!({"Hotkeys":hotkeys})])
            .unwrap();
        assert_eq!(cfg.keys.len(), names.len());
        for (binding, name) in cfg.keys.iter().zip(names) {
            assert_eq!(binding.job, name);
            assert_eq!(crate::photos::Kind::from_job(name).unwrap().job(), name);
            assert_eq!(binding.profile, None);
            assert_eq!(binding.workflow.upload, Some(false));
        }
    }
    #[test]
    fn typed_destination_does_not_cross_content_boundaries() {
        let mut p = Profile(
            json!({"RequestURL":"https://example.invalid","DestinationType":"ImageUploader"}),
        );
        assert!(p.supports("img") && !p.supports("text") && !p.supports("file"));
        assert!(crate::upload::send(&p, crate::upload::Source::Text("private", None)).is_err());
        p.0["DestinationType"] = "TextUploader, ImageUploader".into();
        assert!(p.supports("img") && p.supports("text") && !p.supports("file"));
        p.0["DestinationType"] = "TextUploader, FileUploader".into();
        assert!(p.supports("file") && p.supports("text") && !p.text_attachment());
        let raw = json!({"CustomUploadersList":[{"RequestURL":"https://img.invalid","DestinationType":"ImageUploader"},{"RequestURL":"https://upload.invalid","DestinationType":"FileUploader","Body":"Binary"}],"CustomFileUploaderSelected":1});
        let app = json!({"DefaultTaskSettings":{"ImageDestination":"CustomImageUploader","TextDestination":"CustomTextUploader"}});
        let hot = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F1"},"TaskSettings":{"Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"FileUploader","TextFileDestination":"CustomFileUploader"}}]});
        let (cfg, _) = Config::default().merge(vec![app, hot, raw]).unwrap();
        assert_eq!(cfg.text, None);
        assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).text, Some(1));
    }
    #[test]
    fn shortener_and_upload_text_choices_follow_the_task() {
        let app = json!({"DefaultTaskSettings":{"URLShortenerDestination":"YOURLS","ImageDestination":"CustomImageUploader","TextDestination":"CustomTextUploader"}});
        let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://img.invalid","DestinationType":"ImageUploader"},{"RequestURL":"https://paste.invalid","DestinationType":"TextUploader","Body":"Json"},{"RequestURL":"https://go.invalid","DestinationType":"URLShortener"}],
        "YourlsAPIURL":"https://links.invalid/api","YourlsSignature":"secret","CustomTextUploaderSelected":1,"CustomURLShortenerSelected":2,
        "KuttSettings":{"Host":"https://sub.invalid/link","APIKey":"secret"}});
        let keys = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"Control, F1"},"TaskSettings":{"Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"CustomTextUploader","URLShortenerDestination":"Kutt"}},
            {"HotkeyInfo":{"Hotkey":"Control, F2"},"TaskSettings":{"Job":"ShortenURL","UseDefaultDestinations":false,"URLShortenerDestination":"VGD"}},
            {"HotkeyInfo":{"Hotkey":"Control, F3"},"TaskSettings":{"Job":"ShortenURL","UseDefaultDestinations":false,"URLShortenerDestination":"CustomURLShortener"}},
            {"HotkeyInfo":{"Hotkey":"Control, F4"},"TaskSettings":{"Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"CustomTextUploader","URLShortenerDestination":"Unsupported"}},
            {"HotkeyInfo":{"Hotkey":"Control, F5"},"TaskSettings":{"Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"Unsupported"}}
        ]});
        let (cfg, _) = Config::default().merge(vec![app, accounts, keys]).unwrap();
        assert_eq!(cfg.keys.len(), 4);
        assert!(!cfg.trust_shortener);
        let plan = |i: usize| cfg.snapshot(Some(&cfg.keys[i]));
        assert_eq!(cfg.profiles[cfg.shortener.unwrap()].host(), "links.invalid");
        assert_eq!(plan(0).text, Some(1));
        assert_eq!(plan(0).image, Some(0));
        assert_eq!(
            cfg.profiles[plan(0).shortener.unwrap()].host(),
            "sub.invalid"
        );
        assert_eq!(cfg.profiles[plan(1).shortener.unwrap()].host(), "v.gd");
        assert_eq!(plan(2).shortener, Some(2));
        assert_eq!(plan(3).shortener, None);
        for p in cfg.profiles.iter().filter(|p| Shortener::of(p).is_some()) {
            let (again, _) = Config::default().merge(vec![p.0.clone()]).unwrap();
            assert_eq!(again.profiles[0].0, p.0);
        }
    }
    #[test]
    fn shorteners_never_default_to_a_file_server() {
        let uploader =
            json!({"RequestURL":"https://demo.invalid","DestinationType":"URLShortener"});
        let (c, _) = Config::default().merge(vec![uploader.clone()]).unwrap();
        assert_eq!(
            (c.file, c.image, c.text, c.shortener),
            (None, None, None, Some(0))
        );
        let mut bundle = json!({"CustomUploadersList":[{},uploader,{"RequestURL":"https://other.invalid"}],"CustomURLShortenerSelected":1});
        let (c, _) = Config::default().merge(vec![bundle.clone()]).unwrap();
        assert_eq!(c.shortener, Some(0));
        bundle["CustomURLShortenerSelected"] = json!(2);
        bundle["CustomFileUploaderSelected"] = json!(1);
        let (c, _) = Config::default().merge(vec![bundle]).unwrap();
        assert_eq!(c.shortener, None);
        assert_eq!(c.file, None);
    }
    #[test]
    fn cloud_routes_and_single_account_roundtrip() {
        let settings = json!({"DefaultTaskSettings":{"ImageDestination":"Imgur","FileDestination":"OneDrive","TextDestination":"Gist"}});
        let raw = json!({"ImgurOAuth2Info":{"Token":{"access_token":"demo"}},
        "OneDriveV2OAuth2Info":{"Token":{"access_token":"$DPAPIEncrypted$demo"}},"OneDriveV2SelectedFolder":{"id":"folder"},
        "GistOAuth2Info":{"Token":{"access_token":"example"}}});
        let (cfg, _) = Config::default().merge(vec![raw, settings]).unwrap();
        assert!(!cfg.auto);
        assert_eq!(cfg.profiles[cfg.image.unwrap()].name(), "Imgur");
        assert_eq!(cfg.profiles[cfg.text.unwrap()].name(), "Gist");
        let account = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(account.field("FolderID"), "folder");
        assert_eq!(account.field("AccessToken"), "");
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("server.json");
        account.export(&path).unwrap();
        let (reloaded, _) = Config::default().import(&path).unwrap();
        assert_eq!(reloaded.profiles[0].0, account.0);
        assert_eq!(reloaded.file, None);
    }
    #[test]
    fn cloud_storage_box_and_shortcuts_survive_import_and_export() {
        let defaults = json!({"DefaultTaskSettings":{"ImageDestination":"FileUploader","ImageFileDestination":"GoogleCloudStorage","FileDestination":"Box","TextDestination":"FileUploader","TextFileDestination":"Box"}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"ScreenRecorder","UseDefaultDestinations":false,"FileDestination":"GoogleCloudStorage"}}]});
        let mut raw = json!({"BoxOAuth2Info":{"Token":{"access_token":"$DPAPIEncrypted$fake","refresh_token":"never-keep"}},"BoxSelectedFolder":{"id":"54"},"BoxShare":true,"BoxShareAccessLevel":"Company",
            "GoogleCloudStorageOAuth2Info":{"Token":{"access_token":"sample","refresh_token":"never-keep"},"Client_Secret":"never-keep"},"GoogleCloudStorageBucket":"captures","GoogleCloudStorageObjectPrefix":"shots/%y","GoogleCloudStorageDomain":"cdn.example.org/img","GoogleCloudStorageSetPublicACL":false,"GoogleCloudStorageRemoveExtensionVideo":true});
        let (cfg, msg) = Config {
            auto: true,
            ..Default::default()
        }
        .merge(vec![raw.clone(), defaults.clone(), keys])
        .unwrap();
        assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).file, cfg.image);
        assert_eq!(cfg.file, cfg.text);
        assert!(!cfg.auto);
        assert!(msg.contains('×') && !msg.contains("fake") && !msg.contains("sample"));
        let bx = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(bx.field("RustXService"), "Box");
        assert_eq!(bx.field("FolderID"), "54");
        assert_eq!(bx.field("Access"), "company");
        assert_eq!(bx.field("AccessToken"), "");
        let gcs = &cfg.profiles[cfg.image.unwrap()];
        assert_eq!(gcs.field("RustXService"), "GoogleCloudStorage");
        assert_eq!(gcs.field("Bucket"), "captures");
        assert_eq!(gcs.field("ObjectPrefix"), "shots/%y");
        assert_eq!(gcs.field("Domain"), "cdn.example.org/img");
        assert_eq!(gcs.0["Share"], false);
        assert_eq!(gcs.0["RemoveExtensionVideo"], true);
        let dir = tempfile::tempdir().unwrap();
        for profile in [bx, gcs] {
            let path = dir
                .path()
                .join(format!("{}.json", profile.field("RustXService")));
            profile.export(&path).unwrap();
            let (copy, _) = Config::default().import(&path).unwrap();
            assert_eq!(copy.profiles[0].0, profile.0);
            assert!(!profile.json().contains("never-keep"));
        }
        raw["BoxShareAccessLevel"] = "unknown".into();
        let (cfg, _) = Config::default().merge(vec![defaults, raw]).unwrap();
        assert!(cfg.image.is_some() && cfg.file.is_none() && cfg.text.is_none());
    }

    #[test]
    fn sharex_series_and_recording_controls_are_independent() {
        let keys = [
            "PauseScreenRecording",
            "AbortScreenRecording",
            "StartAutoCapture",
            "StopAutoCapture",
        ];
        let hotkeys: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, name)| {
                json!({
                    "HotkeyInfo":{"Hotkey":format!("Control, F{}",i+1)},
                    "TaskSettings":{"Job":name}
                })
            })
            .collect();
        let app = json!({"DefaultTaskSettings":{},"AutoCaptureRegion":"-300, 10, 230, 120","AutoCaptureRepeatTime":2.375});
        let (cfg, _) = Config::default()
            .merge(vec![app, json!({"Hotkeys":hotkeys})])
            .unwrap();
        assert_eq!(
            cfg.keys.iter().map(|k| k.job.as_str()).collect::<Vec<_>>(),
            keys
        );
        let plan = cfg.snapshot(Some(&cfg.keys[2]));
        assert_eq!(plan.series_region.unwrap().x, -300);
        assert!(plan.region.is_none());
        assert_eq!(plan.interval, 2.375);
        assert!(!plan.auto);
        let old: Config = serde_json::from_str(r#"{"interval":5}"#).unwrap();
        assert_eq!(old.interval, 5.0);
    }
    #[test]
    fn sharex_aliases_presets_and_broken_file_routes() {
        let names = [
            "QRCodeScanRegion",
            "ActiveMonitor",
            "PinToScreenFromScreen",
            "ScreenRecorderGIFCustomRegion",
            "FileUpload",
            "FolderUpload",
            "DragDropUpload",
        ];
        let keys: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                json!({
                    "HotkeyInfo":{"Hotkey":format!("Control, F{}",i+1)},
                    "TaskSettings":{"Job":name,"UseDefaultDestinations":!crate::jobs::file_upload(name),
                        "FileDestination":"Missing","UseDefaultCaptureSettings":false,
                        "CaptureSettings":{"CaptureCustomRegion":"30, 20, 200, 150","GIFFPS":17}}
                })
            })
            .collect();
        let (cfg, _) = Config::default()
            .merge(vec![json!({"Hotkeys":keys})])
            .unwrap();
        assert_eq!(
            cfg.keys.iter().map(|k| k.job.as_str()).collect::<Vec<_>>(),
            [
                "ScanQR",
                "Monitor",
                "PinToScreen",
                "ScreenRecorderGIFCustomRegion",
                "FileUpload",
                "FolderUpload",
                "DragDropUpload"
            ]
        );
        for key in &cfg.keys[4..] {
            assert_eq!(key.workflow.routes, Some([None; 3]));
            assert_eq!(key.workflow.upload, Some(false));
        }
        let cfg = cfg.snapshot(Some(&cfg.keys[3]));
        assert_eq!(cfg.region.as_ref().unwrap().rect.w, 200);
        assert_eq!(cfg.gif_fps, 17);
    }
    #[test]
    fn workflows_resolve_in_any_file_order_without_enabling_uploads() {
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F5"},"TaskSettings":{
            "Description":"Short clip","Job":"ScreenRecorderGIF",
            "UseDefaultCaptureSettings":false,"CaptureSettings":{"GIFFPS":13},
            "UseDefaultAfterCaptureJob":false,"AfterCaptureJob":"UploadImageToHost, SaveImageToFile",
            "UseDefaultDestinations":false,"FileDestination":"FTP"
        }}]});
        let global = json!({"DefaultTaskSettings":{"CaptureSettings":{"GIFFPS":10},"FileDestination":"CustomFileUploader"}});
        let profiles = json!({"CustomUploadersList":[{"RequestURL":"https://demo.invalid"}],"FTPAccountList":[{"Host":"ftp.example.org","Protocol":"FTPS"}]});
        for docs in [
            vec![profiles.clone(), global.clone(), keys.clone()],
            vec![keys, global, profiles],
        ] {
            let (cfg, _) = Config::default().merge(docs).unwrap();
            assert_eq!(cfg.file, Some(0));
            let clip = cfg.snapshot(Some(&cfg.keys[0]));
            assert_eq!(clip.file, Some(1));
            assert!(!clip.auto);
            assert_eq!((cfg.gif_fps, clip.gif_fps), (10, 13));
            assert_eq!(cfg.keys[0].workflow.name, "Short clip");
        }
    }
    #[test]
    fn file_uploader_routes_use_the_file_index_for_images_and_text() {
        let defaults = json!({"DefaultTaskSettings":{"ImageDestination":"FileUploader","ImageFileDestination":"CustomFileUploader","TextDestination":"FileUploader","TextFileDestination":"CustomFileUploader"}});
        let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://other.invalid"},{"RequestURL":"https://file.invalid"}],
            "CustomFileUploaderSelected":1,"CustomImageUploaderSelected":0,"CustomTextUploaderSelected":0});
        let (cfg, _) = Config::default().merge(vec![defaults, accounts]).unwrap();
        assert_eq!((cfg.image, cfg.file, cfg.text), (Some(1), Some(1), Some(1)));
    }
    #[test]
    fn folder_shortcuts_preserve_image_text_and_file_accounts() {
        let hotkeys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{
            "Job":"FolderUpload","UseDefaultDestinations":false,"ImageDestination":"Chevereto",
            "FileDestination":"Pomf","TextDestination":"Hastebin"
        }},{"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"DragDropUpload","OverrideCustomUploader":true,"CustomUploaderIndex":0}},
        {"HotkeyInfo":{"Hotkey":"Control, F8"},"TaskSettings":{"Job":"StopUploads"}}]});
        let accounts = json!({"HastebinCustomDomain":"https://text.invalid","PomfUploader":{"UploadURL":"https://file.invalid"},
            "CheveretoUploader":{"UploadURL":"https://image.invalid"},"CustomUploadersList":[{"RequestURL":"https://other.invalid"}]});
        let (cfg, _) = Config::default().merge(vec![hotkeys, accounts]).unwrap();
        let folder = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(
            folder.profiles[folder.image.unwrap()].host(),
            "image.invalid"
        );
        assert_eq!(folder.profiles[folder.file.unwrap()].host(), "file.invalid");
        assert_eq!(folder.profiles[folder.text.unwrap()].host(), "text.invalid");
        let drop = cfg.snapshot(Some(&cfg.keys[1]));
        assert_eq!(
            (drop.image, drop.file, drop.text),
            (Some(0), Some(0), Some(0))
        );
        assert_eq!(cfg.keys[2].job, "StopUploads");
    }
    #[test]
    fn mixed_account_overrides_and_file_rules_apply_to_shortcuts_and_watches() {
        let cfg = json!({"DefaultTaskSettings":{
            "ImageDestination":"CustomImageUploader","FileDestination":"FTP","TextDestination":"Hastebin",
            "AdvancedSettings":{"ImageExtensions":["svg"],"TextExtensions":["rs","ts"]},
            "UploadSettings":{"NameFormatPattern":"shared","FileUploadUseNamePattern":true}
        }});
        let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://a.invalid"},{"RequestURL":"https://b.invalid"}],
            "HastebinCustomDomain":"https://text.invalid",
            "FTPAccountList":[{"Host":"one.invalid","Protocol":"FTPS"},{"Host":"two.invalid","Protocol":"FTPS"}]});
        let hotkeys = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{"Job":"FolderUpload",
                "OverrideCustomUploader":true,"CustomUploaderIndex":1,"OverrideFTP":true,"FTPIndex":1,
                "UseDefaultUploadSettings":false,"UploadSettings":{"NameFormatPattern":"hidden"},
                "UseDefaultAdvancedSettings":false,"AdvancedSettings":{"ImageExtensions":[]},
                "WatchFolderList":[{"FolderPath":"D:/Watch"}]}},
            {"HotkeyInfo":{"Hotkey":"F7"},"TaskSettings":{"Job":"FileUpload",
                "UseDefaultAdvancedSettings":true,"AdvancedSettings":{"TextExtensions":[]},
                "UseDefaultUploadSettings":true,"UploadSettings":{"NameFormatPattern":"unused"}}}
        ]});
        let (imported, _) = Config::default()
            .merge(vec![hotkeys, cfg, accounts])
            .unwrap();
        let c: Config = serde_json::from_slice(&serde_json::to_vec(&imported).unwrap()).unwrap();
        let plan = c.snapshot(Some(&c.keys[0]));
        assert_eq!(plan.image, Some(1));
        assert_eq!(plan.file, Some(3));
        assert_eq!(plan.text, c.text);
        assert_eq!(plan.profiles[plan.text.unwrap()].host(), "text.invalid");
        assert_eq!(plan.files.kind(Path::new("logo.svg")), "file");
        assert_eq!(plan.files.kind(Path::new("draft.rs")), "text");
        let other = c.snapshot(Some(&c.keys[1]));
        assert_eq!(other.files.kind(Path::new("logo.SVG")), "img");
        assert_eq!(other.files.kind(Path::new("draft.rs")), "text");
        assert_eq!(
            other.files.remote(Path::new("private.rs")).as_deref(),
            Some("shared.rs")
        );
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("private.rs");
        std::fs::write(&path, "sample").unwrap();
        let stamp = crate::batch::Stamp::from(&path.metadata().unwrap());
        let item = c.watches[0].item(&c, path, stamp);
        assert_eq!(item.server, plan.text);
        assert!(item.as_text(&c));
        assert_eq!(item.remote.as_deref(), Some("hidden.rs"));
        assert!(!c.watches[0].enabled);
    }
    #[test]
    fn trim_import_maps_grid_defaults_and_shortcut_overrides() {
        let app = json!({"DefaultTaskSettings":{"ToolsSettings":{"VideoThumbnailOptions":{"ColumnCount":4,"ThumbnailCount":12,"Spacing":7}}}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F4"},"TaskSettings":{
            "Job":"VideoThumbnailer","UseDefaultToolsSettings":false,"ToolsSettings":{"VideoThumbnailOptions":{
            "ThumbnailCount":900,"ColumnCount":6,"Padding":-1,"MaxThumbnailWidth":240}}
        }}]});
        let (cfg, _) = Config::default().merge(vec![app, keys]).unwrap();
        assert_eq!(cfg.sheet.grid(), (4, 3));
        assert_eq!(cfg.sheet.space, 7);
        let layout = cfg.snapshot(Some(&cfg.keys[0])).sheet;
        assert_eq!(
            (layout.grid(), layout.width, layout.padding),
            ((6, 6), 240, 0)
        );
    }
    #[test]
    fn highlight_import_preserves_shortcut_defaults() {
        let app = json!({"DefaultTaskSettings":{"CaptureSettings":{"ShowCursor":false,"ScreenRecordShowCursor":true,"ScreenRecordMouseHighlighter":true},
            "ToolsSettings":{"MouseHighlighterOptions":{"Radius":25,"Mode":"Circle"}}}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F4"},"TaskSettings":{
            "Job":"MouseHighlighter","UseDefaultToolsSettings":false,"ToolsSettings":{"MouseHighlighterOptions":{"Radius":40}}
        }},{"HotkeyInfo":{"Hotkey":"Control, F5"},"TaskSettings":{
            "Job":"ScreenRecorderGIF","UseDefaultCaptureSettings":false,"CaptureSettings":{"ShowCursor":true,"ScreenRecordShowCursor":false,"ScreenRecordMouseHighlighter":false}
        }}]});
        let (cfg, _) = Config::default().merge(vec![app, keys]).unwrap();
        assert!(cfg.record_highlight && !cfg.cursor && cfg.record_cursor == Some(true));
        assert_eq!(cfg.keys[0].job, "MouseHighlighter");
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(plan.highlighter.radius, 40);
        assert!(plan.highlighter.ripple && plan.record_highlight);
        let plan = cfg.snapshot(Some(&cfg.keys[1]));
        assert!(!plan.record_highlight && plan.cursor && plan.record_cursor == Some(false));
        assert!(!plan.highlighter.ripple && plan.highlighter.radius == 25);
    }
    #[test]
    fn live_region_import_keeps_its_own_capture_and_output_settings() {
        let app = json!({"DefaultTaskSettings":{"CaptureSettings":{"ShowCursor":false}}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F4"},"TaskSettings":{
            "Job":"RectangleTransparent","UseDefaultCaptureSettings":false,
            "CaptureSettings":{"ShowCursor":true,"ScreenshotDelay":2,"RegionCaptureOptions":{"ActiveMonitorMode":true,"ShowScreenCrosshair":true}},
            "UseDefaultAfterCaptureJob":false,"AfterCaptureJob":"CopyImageToClipboard"
        }}]});
        let (cfg, _) = Config::default().merge(vec![app, keys]).unwrap();
        assert_eq!(cfg.keys[0].job, "RectangleTransparent");
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert!(plan.cursor && !cfg.cursor);
        assert_eq!(plan.delay.millis(), 2000);
        assert!(plan.guides.lines() && plan.guides.monitor_only == Some(true));
        assert!(plan.output == Output::Copy);
    }
    #[test]
    fn import_folders_without_starting_background_transfers() {
        let app = json!({"DefaultTaskSettings":{
            "WatchFolderEnabled":true,
            "WatchFolderList":[{"FolderPath":"D:/Shots","Filter":"*.png","IncludeSubdirectories":true},
                {"FolderPath":"//server/secret"},{"FolderPath":"D:/bad/../here"}]
        }});
        let tasks = json!({"Hotkeys":[{"TaskSettings":{
            "Job":"FileUpload","OverrideCustomUploader":true,"CustomUploaderIndex":0,
            "WatchFolderEnabled":true,
            "WatchFolderList":[{"FolderPath":"D:/Incoming","Filter":"*.pdf","MoveFilesToScreenshotsFolder":true}]
        }}]});
        let servers =
            json!({"CustomUploadersList":[{"RequestURL":"https://example.invalid/upload"}]});
        let (mut c, _) = Config::default().merge(vec![servers, app, tasks]).unwrap();
        assert_eq!(c.watches.len(), 2);
        assert!(c.watches[0].recursive);
        assert_eq!(c.watches[1].server, Some(0));
        assert!(c.watches.iter().all(|r| !r.automatic && !r.enabled));
        assert!(c.snapshot(None).watches.is_empty());
        c.watches[1].enabled = true;
        c.watches[1].automatic = true;
        c.pause_folders();
        assert!(c.watches[1].enabled && !c.watches[1].automatic);
        let (c, _) = c
            .merge(vec![json!({"RequestURL":"https://example.invalid/upload"})])
            .unwrap();
        assert!(c.watches.iter().all(|r| !r.automatic && !r.enabled));
    }
    #[test]
    fn url_upload_routes_and_clipboard_modes_follow_sharex() {
        use crate::download::ClipboardUrl;
        let app =
            json!({"DefaultTaskSettings":{"UploadSettings":{"ClipboardUploadShareURL":true}}});
        let keys = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{
                "Job":"UploadURL","UseDefaultDestinations":false,"ImageDestination":"Chevereto","FileDestination":"Pomf","TextDestination":"Hastebin"
            }},
            {"HotkeyInfo":{"Hotkey":"F7"},"TaskSettings":{
                "Job":"ClipboardUpload","UseDefaultUploadSettings":false,
                "UploadSettings":{"ClipboardUploadURLContents":true,"ClipboardUploadShortenURL":true}
            }},
            {"HotkeyInfo":{"Hotkey":"F8"},"TaskSettings":{
                "Job":"ClipboardUpload","UseDefaultUploadSettings":true,
                "UploadSettings":{"ClipboardUploadShortenURL":true}
            }},
            {"HotkeyInfo":{"Hotkey":"F9"},"TaskSettings":{
                "Job":"ClipboardUpload","UseDefaultUploadSettings":false,
                "UploadSettings":{"ClipboardUploadShortenURL":true}
            }},
            {"HotkeyInfo":{"Hotkey":"F10"},"TaskSettings":{
                "Job":"ClipboardUpload","UseDefaultUploadSettings":false,
                "UploadSettings":{"ClipboardUploadShareURL":false}
            }}
        ]});
        let servers = json!({"HastebinCustomDomain":"https://text.invalid","PomfUploader":{"UploadURL":"https://file.invalid"},
            "CheveretoUploader":{"UploadURL":"https://image.invalid"}});
        let (cfg, _) = Config::default().merge(vec![app, keys, servers]).unwrap();
        let url = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(cfg.keys[0].job, "UploadURL");
        assert_eq!(url.profiles[url.file.unwrap()].host(), "file.invalid");
        assert_eq!(url.profiles[url.image.unwrap()].host(), "image.invalid");
        assert_eq!(url.profiles[url.text.unwrap()].host(), "text.invalid");
        let modes = cfg.keys[1..]
            .iter()
            .map(|k| cfg.snapshot(Some(k)).clipboard_url)
            .collect::<Vec<_>>();
        assert_eq!(
            modes,
            [
                ClipboardUrl::Contents,
                ClipboardUrl::Share,
                ClipboardUrl::Shorten,
                ClipboardUrl::Text
            ]
        );
    }
    #[test]
    fn clipboard_shortcuts_keep_separate_routes_for_text_images_and_files() {
        let hotkeys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{
            "Job":"ClipboardUploadWithContentViewer","UseDefaultDestinations":false,"ImageDestination":"Chevereto",
            "FileDestination":"Pomf","TextDestination":"Hastebin"
        }},{"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"ShortenURL","OverrideCustomUploader":true,"CustomUploaderIndex":0}}]});
        let accounts = json!({"HastebinCustomDomain":"https://text.invalid","PomfUploader":{"UploadURL":"https://file.invalid"},
            "CheveretoUploader":{"UploadURL":"https://image.invalid"},"CustomUploadersList":[{"RequestURL":"https://link.invalid","DestinationType":"URLShortener"}]});
        let (cfg, _) = Config::default().merge(vec![accounts, hotkeys]).unwrap();
        let clip = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(clip.profiles[clip.text.unwrap()].host(), "text.invalid");
        assert_eq!(clip.profiles[clip.file.unwrap()].host(), "file.invalid");
        assert_eq!(clip.profiles[clip.image.unwrap()].host(), "image.invalid");
        let short = cfg.snapshot(Some(&cfg.keys[1]));
        assert!(short.profiles[short.shortener.unwrap()].shortens_urls());
    }
    #[test]
    fn self_hosted_hastebin_override_keeps_the_factory_domain_only_when_selected() {
        let defaults = json!({"DefaultTaskSettings":{"TextDestination":"CustomTextUploader"}});
        let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://notes.invalid","Body":"JSON","DestinationType":"TextUploader"}],
            "HastebinCustomDomain":"https://hastebin.com/","HastebinSyntaxHighlighting":"rs","HastebinUseFileExtension":false});
        for use_global in [true, false] {
            let keys = json!({"ApplicationVersion":"22.5.0","Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},
                "TaskSettings":{"Job":"UploadText","UseDefaultDestinations":use_global,"TextDestination":6}}]});
            let (cfg, _) = Config::default()
                .merge(vec![keys, accounts.clone(), defaults.clone()])
                .unwrap();
            assert_eq!(cfg.keys.len(), 1);
            assert_eq!(cfg.text, Some(0));
            assert_eq!(cfg.profiles.len(), if use_global { 1 } else { 2 });
            if !use_global {
                let p = &cfg.profiles[cfg.keys[0].profile.unwrap()];
                assert_eq!(p.host(), "hastebin.com");
                assert_eq!(p.field("Syntax"), "rs");
                assert_eq!(p.0["UseExtension"], false);
            }
            assert!(!cfg.auto);
        }
    }

    #[test]
    fn self_hosted_routes_survive_backup_import_and_account_export() {
        let defaults = json!({"DefaultTaskSettings":{"ImageDestination":"Chevereto","FileDestination":"OwnCloud","TextDestination":"Hastebin"}});
        let accounts = json!({
            "OwnCloudHost":"https://files.example.org/cloud","OwnCloudUsername":"demo","OwnCloudPassword":"$DPAPIEncrypted$abc",
            "OwnCloudCreateShare":false,"OwnCloudPath":"/images","OwnCloudUsePreviewLinks":true,
            "SeafileAPIURL":"https://files.example.org/api2/","SeafileAuthToken":"test","SeafileRepoID":"lib",
            "PomfUploader":{"UploadURL":"https://pomf.example.org/upload","ResultURL":"https://cdn.example.org"},
            "CheveretoUploader":{"UploadURL":"images.example.org/api/1/upload","APIKey":"dummy"},"CheveretoDirectURL":false,
            "HastebinCustomDomain":"https://hastebin.com","HastebinSyntaxHighlighting":"rs"
        });
        let shortcuts = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{"Job":"ScreenRecorder","UseDefaultDestinations":false,"FileDestination":"Seafile"}},
            {"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":"FileUploader","ImageFileDestination":"Pomf"}}
        ]});
        let (cfg, _) = Config::default()
            .merge(vec![shortcuts, accounts, defaults])
            .unwrap();
        let service = |i: Option<usize>| cfg.profiles[i.unwrap()].field("RustXService");
        assert_eq!(
            (service(cfg.image), service(cfg.file), service(cfg.text)),
            ("Chevereto", "OwnCloud", "Hastebin")
        );
        assert_eq!(service(cfg.snapshot(Some(&cfg.keys[0])).file), "Seafile");
        assert_eq!(service(cfg.snapshot(Some(&cfg.keys[1])).image), "Pomf");
        assert!(!cfg.auto);
        let dir = tempfile::tempdir().unwrap();
        for (i, p) in cfg.profiles.iter().enumerate() {
            let path = dir.path().join(format!("{i}.json"));
            p.export(&path).unwrap();
            let (copy, _) = Config::default().import(&path).unwrap();
            assert_eq!(p.0, copy.profiles[0].0);
            assert!(!p.json().contains("DPAPIEncrypted"));
        }
    }
    #[test]
    fn immich_and_plik_preserve_routes_and_require_review() {
        let defaults = json!({"DefaultTaskSettings":{"ImageDestination":"FileUploader","ImageFileDestination":"Immich","FileDestination":"Plik","TextDestination":"FileUploader","TextFileDestination":"Plik"}});
        let accounts = json!({"ImmichURL":"https://photos.invalid/api/assets","ImmichAPIKey":"token","ImmichAutoCreateShareableLink":true,"ImmichShowMetadata":true,"PlikSettings":{"URL":"https://send.invalid","APIKey":"token","OneShot":true,"TTL":2,"TTLUnit":0,"IsSecured":true,"Login":"demo","Password":"$DPAPIEncrypted$fake"}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{"Job":"ScreenRecorder","UseDefaultDestinations":false,"FileDestination":"Immich"}}]});
        let (cfg, _) = Config {
            auto: true,
            ..Default::default()
        }
        .merge(vec![defaults, accounts, keys])
        .unwrap();
        let photos = &cfg.profiles[cfg.image.unwrap()];
        let files = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(photos.field("RustXService"), "Immich");
        assert_eq!(photos.0["Share"], true);
        assert_eq!(photos.0["ShowMetadata"], true);
        assert_eq!(files.field("RustXService"), "Plik");
        assert_eq!(files.field("Password"), "");
        assert_eq!(files.0["IsSecured"], true);
        assert_eq!(files.0["OneShot"], true);
        assert_eq!(files.0["TTLUnit"], 0);
        assert_eq!(files.0["TTL"], 2);
        assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).file, cfg.image);
        assert_eq!(cfg.text, cfg.file);
        assert!(!cfg.auto);
        let dir = tempfile::tempdir().unwrap();
        for profile in [photos, files] {
            let path = dir
                .path()
                .join(format!("{}.json", profile.field("RustXService")));
            profile.export(&path).unwrap();
            let (copy, _) = Config::default().import(&path).unwrap();
            assert_eq!(copy.profiles[0].0, profile.0);
        }
    }

    #[test]
    fn shared_folder_routes_preserve_indices_and_require_local_review() {
        let accounts = json!({"LocalhostAccountList":[{},{"LocalhostRoot":"D:\\Public","Name":"images","RustXFolderApproved":true,"UserName":"private","Password":"private"},{"LocalhostRoot":"\\\\test.invalid\\docs","Name":"docs"}],
           "LocalhostSelectedImages":1,"LocalhostSelectedFiles":2,"LocalhostSelectedText":0});
        let settings = json!({"DefaultTaskSettings":{"ImageDestination":"FileUploader","ImageFileDestination":"SharedFolder","TextDestination":"FileUploader","TextFileDestination":"SharedFolder","FileDestination":"SharedFolder"}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":"FileUploader","ImageFileDestination":"SharedFolder"}}]});
        let (cfg, _) = Config::default()
            .merge(vec![settings, accounts, keys])
            .unwrap();
        assert_eq!((cfg.image, cfg.file, cfg.text), (Some(0), Some(1), None));
        assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).image, Some(0));
        assert!(!cfg.auto);
        let profile = &cfg.profiles[0];
        assert!(!profile.json().contains("private"));
        assert!(profile.0.get("RustXFolderApproved").is_none());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("export.json");
        let mut approved = profile.as_ref().clone();
        approved.0["RustXFolderApproved"] = true.into();
        approved.export(&path).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("RustXFolderApproved"));
        let (copy, _) = Config::default().import(&path).unwrap();
        assert_eq!(copy.profiles[0].0, profile.0);
    }
    #[test]
    fn providers_follow_task_destinations_and_preserve_ftp_indices() {
        let docs = vec![
            json!({"DefaultTaskSettings":{"ImageDestination":"FileUploader","ImageFileDestination":"FTP","TextDestination":"CustomTextUploader","FileDestination":"AmazonS3"}}),
            json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"RectangleRegion","OverrideFTP":true,"FTPIndex":1}}]}),
            json!({"CustomUploadersList":[{"RequestURL":"https://upload.example.org"}],
             "FTPAccountList":[{},{"Protocol":"SFTP","Host":"a.example.org","Keypath":"ignored","HostKeySHA256":"untrusted","Password":"$DPAPIEncrypted$unavailable"},{"Host":"b.example.org","Protocol":"FTP","AllowPlainFTP":true}],
             "FTPSelectedImage":2,"AmazonS3Settings":{"Bucket":"demo","Endpoint":"s3.amazonaws.com"}}),
        ];
        let (cfg, _) = Config {
            auto: true,
            ..Config::default()
        }
        .merge(docs)
        .unwrap();
        assert_eq!((cfg.image, cfg.file, cfg.text), (Some(2), Some(3), Some(0)));
        let shortcut = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(
            (shortcut.image, shortcut.file, shortcut.text),
            (Some(1), Some(3), Some(0))
        );
        assert_eq!(cfg.profiles[1].field("Password"), "");
        assert_eq!(cfg.profiles[1].field("HostKeySHA256"), "");
        assert_eq!(cfg.profiles[1].field("Keypath"), "");
        assert_eq!(cfg.profiles[2].0["AllowPlainFTP"], false);
        assert!(!cfg.auto);
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("storage.json");
        cfg.profiles[3].export(&path).unwrap();
        let (restored, _) = Config::default().import(&path).unwrap();
        assert_eq!(restored.profiles[0].0, cfg.profiles[3].0);
    }
    #[test]
    fn recorder_countdown_and_encoding_follow_shortcut_inheritance() {
        use crate::recording::Rate;
        let defaults = json!({"DefaultTaskSettings":{"CaptureSettings":{
            "ScreenshotDelay":8,"ScreenRecordStartDelayEnabled":true,"ScreenRecordStartDelay":2.375,
            "FFmpegOptions":{"VideoCodec":"libx264","x264_Preset":3,"x264_CRF":24,"AAC_Bitrate":192}
        }}});
        let mut hotkeys = Vec::new();
        for (i, (inherit, enabled, seconds)) in [
            (true, false, 1.),
            (false, false, 10.),
            (false, true, 0.5),
            (false, true, 200.),
        ]
        .into_iter()
        .enumerate()
        {
            hotkeys.push(json!({"HotkeyInfo":{"Hotkey":format!("Control, F{}",i+1)},"TaskSettings":{
                "Job":"ScreenRecorder","UseDefaultCaptureSettings":inherit,
                "CaptureSettings":{"ScreenRecordStartDelayEnabled":enabled,"ScreenRecordStartDelay":seconds,
                    "FFmpegOptions":{"x264_Use_Bitrate":true,"x264_Bitrate":8000}}
            }}));
        }
        let (cfg, _) = Config::default()
            .merge(vec![defaults, json!({"Hotkeys":hotkeys})])
            .unwrap();
        let cfg: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!((cfg.delay.millis(), cfg.record_delay_ms), (8000, 2375));
        for (i, expected) in [2375, 0, 500, 60_000].into_iter().enumerate() {
            let plan = cfg.snapshot(Some(&cfg.keys[i]));
            assert_eq!(plan.record_delay_ms, expected);
            assert_eq!(plan.encoding.preset_name(), "faster");
            assert_eq!(plan.encoding.audio_rate(), 192);
            assert_eq!(
                plan.encoding.video_rate(),
                if i == 0 {
                    Rate::Crf(24)
                } else {
                    Rate::Kbps(8000)
                }
            );
        }
        let old: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.record_delay_ms, 0);
        assert_eq!(old.encoding.video_rate(), Rate::Crf(20));
        let enabled = json!({"DefaultTaskSettings":{"CaptureSettings":{"ScreenRecordStartDelayEnabled":true}}});
        assert_eq!(old.merge(vec![enabled]).unwrap().0.record_delay_ms, 3000);
    }

    #[test]
    fn recorder_keeps_per_key_gif_options_when_importing_sharex() {
        use crate::recording::encoding::Palette;
        let defaults = json!({"DefaultTaskSettings":{"CaptureSettings":{"FFmpegOptions":{
            "VideoCodec":"hevc_nvenc","GIFStatsMode":0,"GIFDither":"sierra2_4a","GIFBayerScale":4
        }}}});
        let mut keys = Vec::new();
        for (i, options) in [
            json!({"VideoCodec":"gif","GIFStatsMode":"DiFf","GIFDither":1}),
            json!({"GIFStatsMode":2,"GIFDither":"Floyd_Steinberg","GIFBayerScale":0}),
            json!({"GIFStatsMode":1,"GIFDither":"atkinson","GIFBayerScale":6}),
            json!({"GIFStatsMode":5,"GIFDither":"bayer:foo=2","GIFBayerScale":-1}),
            json!({"GIFStatsMode":"single","GIFDither":0,"UseCustomCommands":true}),
        ]
        .into_iter()
        .enumerate()
        {
            keys.push(json!({"HotkeyInfo":{"Hotkey":format!("Control, F{}",i+1)},"TaskSettings":{
                "Job":"ScreenRecorderGIF","UseDefaultCaptureSettings":i==2,"CaptureSettings":{"FFmpegOptions":options}
            }}));
        }
        let (cfg, _) = Config::default()
            .merge(vec![json!({"Hotkeys":keys}), defaults])
            .unwrap();
        let cfg: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(cfg.keys.len(), 5);
        for (i, key) in cfg.keys.iter().enumerate() {
            let e = cfg.snapshot(Some(key)).encoding;
            assert_eq!(e.encoder(), "hevc_nvenc");
            let expected = match i {
                0 => (Palette::Diff, 1, 4),
                1 => (Palette::Single, 3, 0),
                _ => (Palette::Full, 5, 4),
            };
            assert_eq!((e.palette(), e.dither(), e.bayer_scale()), expected);
        }
        assert_eq!(Config::default().encoding.palette(), Palette::Fast);
    }

    #[test]
    fn recorder_keeps_hardware_profiles_distinct_and_translates_old_nvenc_presets() {
        for (version, preset, tune) in [
            ("14.1.0", "p2", "hq"),
            ("15.0.0", "p2", "hq"),
            ("16.0.0", "p4", "ll"),
            ("22.5.0", "p4", "ll"),
        ] {
            let app = json!({"ApplicationVersion":version,"DefaultTaskSettings":{"CaptureSettings":{"FFmpegOptions":{
                "VideoCodec":6,"NVENC_Preset":3,"NVENC_Bitrate":5620,"QSV_Bitrate":8700,"AudioSource":"not selected"
            }}}});
            let keys = json!({"ApplicationVersion":version,"Hotkeys":[
                {"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"ScreenRecorder","UseDefaultCaptureSettings":false,
                 "CaptureSettings":{"FFmpegOptions":{"VideoCodec":"h264_qsv","QSV_Preset":1}}}},
                {"HotkeyInfo":{"Hotkey":"Control, F8"},"TaskSettings":{"Job":"ScreenRecorder","UseDefaultCaptureSettings":false,
                 "CaptureSettings":{"FFmpegOptions":{"NVENC_Bitrate":7300}}}}
            ]});
            let (cfg, _) = Config::default().merge(vec![app, keys]).unwrap();
            let cfg: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
            let first = cfg.snapshot(Some(&cfg.keys[0]));
            let second = cfg.snapshot(Some(&cfg.keys[1]));
            assert_eq!(cfg.audio, None);
            assert_eq!(cfg.encoding.encoder(), "hevc_nvenc");
            assert_eq!(cfg.encoding.preset_name(), preset);
            assert_eq!(cfg.encoding.nv_mode(), tune);
            assert_eq!(
                cfg.encoding.video_rate(),
                crate::recording::Rate::Kbps(5620)
            );
            assert_eq!(first.encoding.encoder(), "h264_qsv");
            assert_eq!(first.encoding.preset_name(), "faster");
            assert_eq!(
                first.encoding.video_rate(),
                crate::recording::Rate::Kbps(8700)
            );
            assert_eq!(second.encoding.encoder(), "hevc_nvenc");
            assert_eq!(
                second.encoding.video_rate(),
                crate::recording::Rate::Kbps(7300)
            );
        }
    }

    #[test]
    fn recorder_import_never_selects_an_external_audio_device() {
        let local = || Config {
            audio: Some("Synthetic global".into()),
            ..Config::default()
        };
        for source in [
            json!(""),
            json!("None"),
            json!(null),
            json!("Foreign microphone"),
        ] {
            let settings = json!({"FFmpegOptions":{"AudioSource":source}});
            let app = json!({"DefaultTaskSettings":{"CaptureSettings":settings}});
            let (global, report) = local().merge(vec![app]).unwrap();
            assert!(global.audio.is_none());
            assert!(!report.contains("Foreign microphone"));
            let keys = json!({"Hotkeys":[
                {"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"ScreenRecorder",
                    "UseDefaultCaptureSettings":false,"CaptureSettings":settings}},
                {"HotkeyInfo":{"Hotkey":"Control, F8"},"TaskSettings":{"Job":"ScreenRecorder",
                    "UseDefaultCaptureSettings":true,"CaptureSettings":settings}}
            ]});
            let (cfg, _) = local().merge(vec![keys]).unwrap();
            assert_eq!(cfg.keys.len(), 2);
            assert_eq!(cfg.audio.as_deref(), Some("Synthetic global"));
            assert!(cfg.snapshot(Some(&cfg.keys[0])).audio.is_none());
            assert_eq!(cfg.snapshot(Some(&cfg.keys[1])).audio, cfg.audio);
            assert!(
                !serde_json::to_string(&cfg)
                    .unwrap()
                    .contains("Foreign microphone")
            );
        }
    }

    #[test]
    fn recorder_limits_ignore_external_commands_and_inputs() {
        let doc = json!({"DefaultTaskSettings":{"CaptureSettings":{
            "ScreenRecordFPS":120,"GIFFPS":15,"ScreenRecordFixedDuration":true,
            "ScreenRecordDuration":2.5,"FFmpegOptions":{"AudioSource":"example","CustomCommands":"unused"}
        }}});
        let (c, _) = Config::default().merge(vec![doc]).unwrap();
        assert_eq!(
            (c.video_fps, c.gif_fps, c.record_ms, c.audio),
            (60, 15, 2500, None)
        );
    }
    #[test]
    fn indices_survive_empty_slots() {
        let cfg = Config::default();
        let docs = vec![
            json!({"CustomUploadersList":[{},{"RequestURL":"https://a.example"},{"RequestURL":"https://b.example"}],"CustomImageUploaderSelected":2,"CustomFileUploaderSelected":1}),
            json!({"DefaultTaskSettings":{"ImageSettings":{"ImageFormat":"JPEG","ImageJPEGQuality":82},"AfterCaptureJob":"UploadImageToHost"}}),
        ];
        let (c, _) = cfg.clone().merge(docs.clone()).unwrap();
        assert_eq!(
            (c.image, c.file, c.quality, c.auto),
            (Some(1), Some(0), 82, false)
        );
        assert_eq!(cfg.merge(docs).unwrap().0.profiles.len(), 2);
    }
    #[test]
    fn sxcu_export_is_readable_at_the_import_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.sxcu");
        let mut v = json!({"RequestURL":"https://demo.invalid", "Extra":""});
        v["Extra"] = Value::String("x".repeat(MAX as usize - v.to_string().len()));
        let p = parse_profile(&v.to_string()).unwrap();
        p.export(&path).unwrap();
        assert!(path.metadata().unwrap().len() <= MAX);
        assert_eq!(Config::default().import(&path).unwrap().0.profiles[0].0, v);
    }

    #[test]
    fn sxcu_invalid_indices_never_redirect_to_another_server() {
        let profiles = json!({
            "CustomUploadersList":[
                {"RequestURL":"https://first.invalid"},
                {"RequestURL":""},
                {"RequestURL":"https://second.invalid"},
                {"RequestURL":"https://second.invalid"}
            ],
            "CustomImageUploaderSelected":-1,
            "CustomFileUploaderSelected":1,
            "CustomTextUploaderSelected":3
        });
        let keys = json!({"Hotkeys":[
            {"TaskSettings":{"Job":"LastRegion","OverrideCustomUploader":true,"CustomUploaderIndex":2},
             "HotkeyInfo":{"Hotkey":"Control, F6"}},
            {"TaskSettings":{"Job":"ScreenRecorder","OverrideCustomUploader":true,"CustomUploaderIndex":1},
             "HotkeyInfo":{"Hotkey":"Control, F7"}}
        ]});
        let (cfg, _) = Config::default().merge(vec![keys, profiles]).unwrap();
        assert_eq!((cfg.image, cfg.file, cfg.text), (None, None, Some(1)));
        assert_eq!(cfg.profiles.len(), 2);
        assert_eq!(cfg.keys.len(), 2);
        assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).image, Some(1));
        let unresolved = cfg.snapshot(Some(&cfg.keys[1]));
        assert_eq!(
            (unresolved.image, unresolved.file, unresolved.text),
            (None, None, None)
        );
        assert!(!unresolved.auto);
    }

    #[test]
    fn sxcu_unknown_fields_stay_in_profile_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.sxcu");
        let original = json!({
            "RequestURL": "https://demo.invalid/private/path?key=fictional",
            "RequestMethod": "PATCH",
            "DestinationType": "ImageUploader, TextUploader",
            "Headers": {"Authorization": "demo-only"},
            "Arguments": {"caption": "{input}"},
            "URL": "https://demo.invalid/{json:id}",
            "Hotkeys": [],
            "DefaultTaskSettings": {"ImageSettings": {"ImageFormat": "JPEG"}},
            "Extra": {"a": [1, false]}
        });
        let p = parse_profile(&original.to_string()).unwrap();
        p.export(&path).unwrap();
        let saved = fs::read(&path).unwrap();
        let cfg = Config {
            auto: true,
            ..Config::default()
        };
        let key_count = cfg.keys.len();
        let (cfg, _) = cfg.import(&path).unwrap();
        assert_eq!(cfg.keys.len(), key_count);
        assert_eq!(cfg.format, "PNG");
        assert!(!cfg.auto);
        assert_eq!((cfg.image, cfg.file, cfg.text), (Some(0), None, Some(0)));
        assert_eq!(cfg.profiles[0].name(), "https://demo.invalid");
        assert_eq!(cfg.profiles[0].0, original);
        let (cfg, _) = cfg.import(&path).unwrap();
        assert_eq!(cfg.profiles.len(), 1);
        assert_eq!(fs::read(path).unwrap(), saved);
    }

    #[test]
    fn sxcu_rejects_settings_and_invalid_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.SXCU");
        for doc in [
            json!({"Hotkeys":[]}),
            json!({"RequestURL":"https://demo.invalid", "Headers":["bad"]}),
            json!({"RequestURL":"https://demo.invalid", "RequestMethod":"DELETE"}),
            json!({"RequestURL":"https://demo.invalid", "RequestMethod":123}),
            json!({"RequestURL":"file:///test"}),
            json!({"RequestURL":"https://user:test@demo.invalid"}),
        ] {
            fs::write(&path, doc.to_string()).unwrap();
            assert!(Config::default().import(&path).is_err());
        }
    }

    #[test]
    fn sxcu_does_not_guess_destinations_from_partial_names() {
        let cfg = Config::default().merge(vec![json!({
            "RequestURL":"https://demo.invalid","DestinationType":"NotImageUploader, TextUploader"
        })]).unwrap().0;
        assert_eq!((cfg.image, cfg.file, cfg.text), (None, None, Some(0)));
    }

    #[test]
    fn sxcu_roundtrip_does_not_replace_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sxcu");
        let p = Profile(
            json!({"RequestURL":"https://example.org","Name":"test","Headers":{"Token":"demo"},"UnknownField":42}),
        );
        p.export(&path).unwrap();
        assert!(p.export(&path).is_err());
        let (cfg, _) = Config::default().import(&path).unwrap();
        assert_eq!(cfg.profiles[0].0, p.0);
    }
    #[test]
    fn validates_profile() {
        assert!(parse_profile(r#"{"RequestURL":"file:///local"}"#).is_err());
        assert!(
            parse_profile(r#"{"RequestURL":"https://example.org","Headers":["bad"]}"#).is_err()
        );
        assert!(
            parse_profile(r#"{"RequestURL":"https://example.org","Headers":{"x-key":"ok"}}"#)
                .is_ok()
        );
    }
    #[test]
    fn vault() {
        let mut cipher = protect(b"example", true).unwrap();
        assert_eq!(protect(&cipher, false).unwrap(), b"example");
        cipher[0] ^= 1;
        assert!(protect(&cipher, false).is_err());
    }
    #[test]
    fn sharex_225_photo_and_video_overrides_do_not_bypass_confirmation() {
        let task = |key: &str, job: &str, flag: u64| {
            json!({
                "HotkeyInfo":{"Hotkey":key},
                "TaskSettings":{"Job":job,"UseDefaultAfterCaptureJob":false,
                    "AfterCaptureJob":flag | (1u64<<21)}
            })
        };
        let app =
            json!({"Version":"22.5","DefaultTaskSettings":{"AfterCaptureJob":"AnnotateImage"}});
        let hot = json!({"Version":"22.5","Hotkeys":[
            task("F6","PrintScreen",1<<5),
            task("F7","ScreenRecorderGIF",1<<20),
            task("F8","ScreenRecorder",1<<20)
        ]});
        let (mut cfg, _) = Config::default().merge(vec![app, hot]).unwrap();
        cfg.auto = true;
        assert!(cfg.review);
        assert_eq!(cfg.keys.len(), 3);
        let photo = cfg.snapshot(Some(&cfg.keys[0]));
        assert!(photo.output == Output::PhotoEditor && !photo.review && !photo.auto);
        for key in &cfg.keys[1..] {
            let video = cfg.snapshot(Some(key));
            assert_eq!(
                video.output.delivery(video.auto, true, false),
                crate::workflow::Delivery::ReviewRecording
            );
        }
    }

    #[test]
    fn repeated_sharex_imports_keep_typed_routes_and_local_settings_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("settings.SXB");
        let profile = dir.path().join("server.SXCU");
        let still = json!({"Name":"Work","RequestURL":"https://still.invalid","DestinationType":1});
        let video = json!({"Name":"Work","RequestURL":"https://video.invalid","DestinationType":"FileUploader","Body":"Binary"});
        let notes = json!({"RequestURL":"https://notes.invalid","DestinationType":"TextUploader","Body":"JSON"});
        let extra = json!({"Name":"Work","RequestURL":"https://extra.invalid","DestinationType":"ImageUploader"});
        let links = json!({"RequestURL":"https://links.invalid","DestinationType":"URLShortener, URLSharingService"});
        let accounts = json!({
            "CustomUploadersList":[{"RequestURL":""},still,video,notes,video,extra,links],
            "CustomImageUploaderSelected":1,"CustomFileUploaderSelected":4,"CustomTextUploaderSelected":3,
            "CustomURLShortenerSelected":6,"CustomURLSharingServiceSelected":6
        });
        let app = json!({"ApplicationVersion":"22.5.0","DefaultTaskSettings":{
            "ImageDestination":6,"FileDestination":30,"TextDestination":10,
            "URLShortenerDestination":13,"URLSharingServiceDestination":12
        }});
        let hotkeys = json!({"Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{"Job":"RectangleRegion",
                "UseDefaultDestinations":false,"ImageDestination":"FileUploader","ImageFileDestination":"CustomFileUploader"}},
            {"HotkeyInfo":{"Hotkey":"Control, F7"},"TaskSettings":{"Job":"RectangleRegion",
                "OverrideCustomUploader":true,"CustomUploaderIndex":5}},
            {"HotkeyInfo":{"Hotkey":"Control, F8"},"TaskSettings":{"Job":"ClipboardUpload"}}
        ]});
        let mut zip = zip::ZipWriter::new(fs::File::create(&backup).unwrap());
        for (name, data) in [
            ("settings/HotkeysConfig.json", hotkeys),
            ("settings/UploadersConfig.json", accounts),
            ("settings/ApplicationConfig.json", app),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"\xef\xbb\xbf").unwrap();
            serde_json::to_writer(&mut zip, &data).unwrap();
        }
        drop(zip.finish().unwrap());
        let restart = |cfg: &Config| -> Config {
            serde_json::from_slice(&serde_json::to_vec(cfg).unwrap()).unwrap()
        };
        let mut cfg = Config {
            close_to_tray: false,
            ..Config::default()
        };
        // A pre-existing profile shifts all later indices. An empty entry
        // and a duplicate in the archive must not shift ShareX selections.
        fs::write(&profile, extra.to_string()).unwrap();
        cfg = cfg.import(&profile).unwrap().0;
        for _ in 0..2 {
            cfg.auto = true;
            cfg.trust_shortener = true;
            cfg = restart(&cfg.import(&backup).unwrap().0);
            assert!(!cfg.auto && !cfg.trust_shortener && !cfg.close_to_tray);
            assert_eq!(cfg.keys.len(), 3);
            assert_eq!(cfg.profiles.len(), 5);
            let defaults = [Some(1), Some(2), Some(3)];
            assert_eq!(cfg.routes_for(None), defaults);
            assert_eq!(
                cfg.routes_for(Some(&cfg.keys[0])),
                [Some(2), Some(2), Some(3)]
            );
            assert_eq!(cfg.routes_for(Some(&cfg.keys[1])), [Some(0), None, None]);
            assert_eq!(cfg.routes_for(Some(&cfg.keys[2])), defaults);
            let plan = cfg.snapshot(Some(&cfg.keys[1]));
            assert_eq!(plan.strict_routes, [true; 3]);
            assert!(!plan.close_to_tray && plan.file.is_none() && plan.text.is_none());
            assert_eq!(
                plan.profiles[plan.image.unwrap()].host(),
                "https://extra.invalid"
            );
        }
        assert!(cfg.set_route(0, 0, Some(0)));
        assert!(cfg.set_route(0, 2, None));
        let another = json!({"RequestURL":"https://new.invalid","DestinationType":31});
        for raw in [&extra, &another, &another] {
            fs::write(&profile, raw.to_string()).unwrap();
            cfg = restart(&cfg.import(&profile).unwrap().0);
            let plan = cfg.snapshot(Some(&cfg.keys[0]));
            assert_eq!((plan.image, plan.file, plan.text), (Some(0), Some(2), None));
            assert_eq!(
                plan.profiles[plan.file.unwrap()].host(),
                "https://video.invalid"
            );
            let inherited = cfg.snapshot(Some(&cfg.keys[2]));
            assert_eq!(
                inherited.profiles[inherited.image.unwrap()].host(),
                "https://still.invalid"
            );
            assert_eq!(
                inherited.profiles[inherited.text.unwrap()].host(),
                "https://notes.invalid"
            );
            assert_eq!(inherited.shortener, Some(4));
            assert_eq!(inherited.sharer, Some(ShareVia::Profile(4)));
            assert!(!cfg.close_to_tray);
        }
        assert_eq!(cfg.profiles.len(), 6);
        assert_eq!(cfg.profiles[0].0, extra);
        assert_eq!(cfg.profiles[5].0, another);
    }

    #[test]
    fn a_partial_import_never_reuses_an_unrelated_destination() {
        let old = json!({"RequestURL":"https://old.invalid","DestinationType":31});
        let (cfg, _) = Config::default().merge(vec![old]).unwrap();
        let app = json!({"DefaultTaskSettings":{"ImageDestination":"CustomImageUploader"}});
        let (cfg, report) = cfg.merge(vec![app]).unwrap();
        assert!(report.contains("× 1"));
        assert_eq!(cfg.routes_for(None), [None, Some(0), Some(0)]);
        assert_eq!(cfg.strict_routes, [true, false, false]);
        let new = json!({"RequestURL":"https://other.invalid","DestinationType":"ImageUploader"});
        let (cfg, _) = cfg.merge(vec![new]).unwrap();
        assert!(cfg.image.is_none() && cfg.strict_routes[0]);
        let (cfg, _) = cfg
            .merge(vec![json!({"FTPAccountList":[
                {"Host":"ftp.invalid","Protocol":"FTPS"}
            ]})])
            .unwrap();
        assert_eq!(cfg.routes_for(None), [None, Some(0), Some(0)]);
        assert_eq!(cfg.shortener, Some(0));
        assert_eq!(cfg.sharer, Some(ShareVia::Profile(0)));
    }

    #[test]
    fn malformed_accounts_never_select_a_different_provider() {
        let ftp = json!({"Host":"ftp.invalid","Protocol":"FTPS"});
        let both = json!({"CustomUploadersList":[{"RequestURL":""}],"CustomImageUploaderSelected":0,
            "FTPAccountList":[ftp]});
        let (cfg, _) = Config::default().merge(vec![both.clone()]).unwrap();
        assert!(cfg.image.is_none() && cfg.strict_routes[0]);
        let partial = json!({"FTPAccountList":[{},ftp],"FTPSelectedImage":0,"FTPSelectedFile":1});
        let (cfg, _) = Config::default().merge(vec![partial.clone()]).unwrap();
        assert!(cfg.image.is_none() && cfg.strict_routes[0]);
        assert_eq!(cfg.file, Some(0));
        assert!(Config::default().merge(vec![both, partial]).is_err());
        let mixed = json!({
            "CustomUploadersList":[{"RequestURL":"https://custom.invalid"}],
            "FTPAccountList":[ftp],"FTPSelectedImage":0,"CustomFileUploaderSelected":0,
            "FTPSelectedText":0,"CustomTextUploaderSelected":0
        });
        let (cfg, _) = Config::default().merge(vec![mixed]).unwrap();
        assert_eq!(cfg.routes_for(None), [Some(1), Some(0), None]);
        assert!(cfg.strict_routes[2]);
    }

    #[test]
    fn archive_rejects_duplicate_config_names_before_resolving_routes() {
        for name in CONFIGS {
            let mut f = tempfile::Builder::new().suffix(".sxb").tempfile().unwrap();
            let mut zip = zip::ZipWriter::new(&mut f);
            for path in [
                format!("old/{name}"),
                format!("new\\{}", name.to_ascii_uppercase()),
            ] {
                zip.start_file(path, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(
                    br#"{"CustomUploadersList":[{"RequestURL":"https://demo.invalid"}]}"#,
                )
                .unwrap();
            }
            zip.finish().unwrap();
            let err = Config::default()
                .import(f.path())
                .err()
                .expect("two copies of the same configuration");
            assert!(err.to_string().contains(name));
        }
    }

    #[test]
    fn sharex_archive() {
        let mut f = tempfile::Builder::new().suffix(".sxb").tempfile().unwrap();
        let mut zip = zip::ZipWriter::new(&mut f);
        zip.start_file(
            "settings/UploadersConfig.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(br#"{"CustomUploadersList":[{"RequestURL":"https://example.org"}]}"#)
            .unwrap();
        zip.finish().unwrap();
        assert_eq!(Config::default().import(f.path()).unwrap().0.image, Some(0));
    }
}
#[cfg(test)]
#[test]
fn local_effect_preset() {
    let Some(dir) = std::env::var_os("RUSTX_TEST_SHAREX") else {
        return;
    };
    let config =
        parse(fs::File::open(Path::new(&dir).join("ApplicationConfig.json")).unwrap()).unwrap();
    let ops = crate::effects::selected(&config["DefaultTaskSettings"]["ImageSettings"]).unwrap();
    let mut chain = crate::effects::Chain::new((400, 200));
    chain.append(&ops).unwrap();
    let result = chain.apply(image::RgbaImage::new(400, 200));
    assert_eq!(result.dimensions(), chain.size());
    println!(
        "Preset · {} steps, {} × {}",
        chain.count(),
        result.width(),
        result.height()
    );
}
#[cfg(test)]
#[test]
fn local_sharex_import() {
    let Some(path) = std::env::var_os("RUSTX_TEST_SHAREX") else {
        return;
    };
    let (cfg, msg) = Config::default().import(Path::new(&path)).unwrap();
    println!("{msg}");
    assert!(!cfg.auto);
    for dest in [cfg.image, cfg.file] {
        let profile = &cfg.profiles[dest.expect("active destination")];
        assert!(profile.endpoint().is_ok());
        assert!(!profile.field("FileFormName").is_empty());
    }
    assert!(cfg.keys.iter().any(|k| k.job == "RectangleRegion"));
}
