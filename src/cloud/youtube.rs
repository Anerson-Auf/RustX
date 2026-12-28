use super::*;
use std::time::Duration;

impl Service {
    /// Consent belongs to a local profile. Neither ShareX nor a full RustX export can grant it.
    pub(crate) fn reset_publication(profile: &mut Profile) {
        if Service::of(profile) == Some(Self::YouTube) {
            profile.0["Privacy"] = "private".into();
            profile.0["PublicationApproved"] = Value::Null;
        }
    }
}

pub(super) fn account(raw: &Value) -> Option<Profile> {
    let token = &raw["YouTubeOAuth2Info"]["Token"];
    let access = token["access_token"].as_str()?.trim();
    if access.is_empty() {
        return None;
    }
    let scope = token["scope"].as_str().unwrap_or("").trim();
    let allowed = scope.is_empty()
        || scope.split_ascii_whitespace().any(|scope| {
            matches!(
                scope.strip_prefix("https://www.googleapis.com/auth/"),
                Some("youtube.upload" | "youtube" | "youtube.force-ssl" | "youtubepartner")
            )
        });
    let access = if !allowed || access.starts_with("$DPAPIEncrypted$") {
        ""
    } else {
        access
    };
    Some(Profile(json!({
        "Name":"YouTube", "RustXService":"YouTube", "AccessToken":access,
        "Privacy":"private", "Short": raw["YouTubeUseShortenedLink"] == true
    })))
}

fn video_type(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => "video/mp4",
            "mov" => "video/quicktime",
            "avi" => "video/x-msvideo",
            "wmv" => "video/x-ms-wmv",
            "mkv" => "video/x-matroska",
            "webm" => "video/webm",
            "mpg" | "mpeg" => "video/mpeg",
            "flv" => "video/x-flv",
            "3gp" => "video/3gpp",
            _ => return None,
        },
    )
}

pub(crate) fn supports(path: &Path) -> bool {
    video_type(path).is_some()
}

pub(super) fn content(source: Source<'_>) -> Result<Content> {
    let mime = match source {
        Source::File(path, _) => video_type(path),
        Source::Text(..) => None,
    }
    .context(tr!(
        "Choose a video file, such as MP4 or WebM, for YouTube",
        "Для YouTube выберите видео, например MP4 или WebM"
    ))?;
    let mut file = Content::new(source)?;
    file.mime = mime;
    Ok(file)
}

pub(crate) fn privacy(p: &Profile) -> &'static str {
    match p.field("Privacy") {
        "public" => "public",
        "unlisted" => "unlisted",
        _ => "private",
    }
}

pub(crate) fn pending(p: &Profile) -> bool {
    privacy(p) != "private" && p.field("PublicationApproved") != privacy(p)
}

pub(super) fn label(p: &Profile) -> &'static str {
    match privacy(p) {
        _ if pending(p) => tr!("Confirm visibility", "Подтвердите доступ"),
        "public" => tr!("Public", "Открытый доступ"),
        "unlisted" => tr!("Unlisted", "Доступ по ссылке"),
        _ => tr!("Private", "Ограниченный доступ"),
    }
}

pub(crate) fn metadata(p: &Profile, filename: &str) -> Result<Value> {
    ensure!(
        !pending(p),
        tr!(
            "Confirm the YouTube visibility setting in this profile",
            "Подтвердите вид доступа к видео в профиле YouTube"
        )
    );
    let title = match p.field("Title").trim() {
        "" => Path::new(filename)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .chars()
            .filter(|c| !matches!(*c, '<' | '>' | '/' | '\\') && !c.is_control())
            .take(100)
            .collect::<String>(),
        s => {
            ensure!(
                s.chars().count() <= 100
                    && !s.contains(['<', '>'])
                    && !s.chars().any(char::is_control),
                tr!(
                    "Title must be at most 100 characters without < or >",
                    "Название до 100 символов, без < и >"
                )
            );
            s.into()
        }
    };
    let title = match title.trim() {
        "" => "Video",
        s => s,
    };
    let description = p.field("Description");
    ensure!(
        description.chars().count() <= 5000 && !description.contains(['<', '>']),
        tr!(
            "Description must be at most 5,000 characters without < or >",
            "Описание до 5000 символов, без < и >"
        )
    );
    let mut snippet = json!({"title":title,"description":description});
    let category = p.field("CategoryID").trim();
    if !category.is_empty() {
        ensure!(
            category.len() <= 4
                && category.bytes().all(|c| c.is_ascii_digit())
                && !category.starts_with('0'),
            tr!(
                "Enter a numeric YouTube category ID",
                "Укажите числовой ID категории YouTube"
            )
        );
        snippet["categoryId"] = category.into();
    }
    let mut tags = Vec::new();
    let mut count = 0;
    for tag in p
        .field("Tags")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let n = tag.chars().count();
        count += n + usize::from(!tags.is_empty()) + if tag.contains(' ') { 2 } else { 0 };
        ensure!(
            count <= 500
                && n <= 100
                && !tag.contains(['<', '>'])
                && !tag.chars().any(char::is_control),
            tr!(
                "Use tags up to 100 characters each, 500 total, without < or >",
                "Теги до 100 символов каждый, до 500 всего, без < и >"
            )
        );
        tags.push(tag);
    }
    if !tags.is_empty() {
        snippet["tags"] = json!(tags);
    }
    Ok(json!({"snippet":snippet,"status":{"privacyStatus":privacy(p)}}))
}

pub(super) fn request(client: &Client, p: &Profile, file: Content) -> Result<RequestBuilder> {
    ensure!(
        file.mime.starts_with("video/") && (1..=(256u64 << 30)).contains(&file.len),
        tr!(
            "Choose a nonempty video up to 256 GiB",
            "Выберите непустое видео до 256 ГиБ"
        )
    );
    let meta = metadata(p, &file.name)?;
    let (content_type, body) = related(meta, file);
    Ok(client
        .post(Service::YouTube.endpoint())
        .timeout(Duration::from_secs(1800))
        .header(CONTENT_TYPE, content_type)
        .body(body))
}

pub(crate) fn link(p: &Profile, id: &str) -> Result<String> {
    ensure!(
        id.len() == 11
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        tr!("Invalid YouTube video ID", "Недопустимый ID видео YouTube")
    );
    Ok(if p.0["Short"] == true {
        format!("https://youtu.be/{id}")
    } else {
        format!("https://www.youtube.com/watch?v={id}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Profile {
        Profile(json!({"RustXService":"YouTube", "Name":"Clips","AccessToken":"demo-access"}))
    }

    #[test]
    fn sharex_keeps_short_links_and_imports_only_upload_access() {
        let mut raw = json!({
            "YouTubeOAuth2Info":{"Client_Secret":"not-imported","Token":{
                "access_token":"demo-access","refresh_token":"not-imported",
                "scope":"https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/youtube.upload"
            }},
            "YouTubePrivacyType":"Public","YouTubeUseShortenedLink":true,"PublicationApproved":"public"
        });
        assert!(Service::config(&raw));
        let profile = Service::accounts(&raw).next().unwrap();
        assert_eq!(profile.field("AccessToken"), "demo-access");
        assert!(!profile.json().contains("not-imported"));
        assert_eq!(
            metadata(&profile, "clip.mp4").unwrap()["status"]["privacyStatus"],
            "private"
        );
        assert_eq!(
            link(&profile, "ab_cd-Ef123").unwrap(),
            "https://youtu.be/ab_cd-Ef123"
        );
        raw["YouTubeOAuth2Info"]["Token"]["scope"] =
            "https://www.googleapis.com/auth/youtube.readonly".into();
        assert!(Service::YouTube.missing_access(&account(&raw).unwrap()));
        raw["YouTubeOAuth2Info"]["Token"]["scope"] = Value::Null;
        raw["YouTubeOAuth2Info"]["Token"]["access_token"] = "$DPAPIEncrypted$encrypted".into();
        let profile = account(&raw).unwrap();
        assert_eq!(profile.field("AccessToken"), "");
        assert!(!profile.json().contains("encrypted"));
    }

    #[test]
    fn visibility_consent_is_local_and_bound_to_the_selected_audience() {
        let mut p = example();
        p.0["Share"] = true.into();
        p.0["Title"] = "demo-title".into();
        p.0["Short"] = true.into();
        assert_eq!(
            metadata(&p, "clip.mp4").unwrap()["status"]["privacyStatus"],
            "private"
        );
        for value in ["unlisted", "public"] {
            p.0["Privacy"] = value.into();
            assert!(metadata(&p, "clip.mp4").is_err());
            p.0["PublicationApproved"] = value.into();
            assert_eq!(
                metadata(&p, "clip.mp4").unwrap()["status"]["privacyStatus"],
                value
            );
        }
        let template = Service::YouTube.template(&p);
        assert!(!template.json().contains("demo-"));
        assert_eq!(template.0["Short"], true);
        assert_eq!(template.field("Privacy"), "private");
        Service::reset_publication(&mut p);
        assert_eq!(p.field("Privacy"), "private");
        assert!(p.field("PublicationApproved").is_empty());
        p.0["Privacy"] = "public".into();
        assert!(metadata(&p, "clip.mp4").is_err());
    }

    #[test]
    fn metadata_uses_video_stem_and_limits_text_and_tags() {
        let mut p = example();
        p.0["Description"] = "Проверка".into();
        p.0["CategoryID"] = "28".into();
        p.0["Tags"] = "rust, screen capture,,".into();
        let snippet = &metadata(&p, "Тест 5.2.mp4").unwrap()["snippet"];
        assert_eq!(snippet["title"], "Тест 5.2");
        assert_eq!(snippet["categoryId"], "28");
        assert_eq!(snippet["tags"], json!(["rust", "screen capture"]));
        assert_eq!(snippet["description"], "Проверка");
        for (key, bad) in [
            ("Title", "A".repeat(101)),
            ("Description", "x".repeat(5001)),
            ("Description", "<tag>".into()),
            ("Tags", "foo bar,".repeat(55)),
            ("CategoryID", "test".into()),
        ] {
            let mut profile = p.clone();
            profile.0[key] = bad.into();
            assert!(metadata(&profile, "file.mp4").is_err());
        }
    }

    #[test]
    fn only_real_video_paths_and_fixed_origins() {
        for ext in [
            "MP4", "m4v", "Mov", "avi", "WMV", "mkv", "webm", "mpg", "mpeg", "flv", "3gp",
        ] {
            assert!(supports(Path::new(&format!("file.{ext}"))));
        }
        assert!(content(Source::File(Path::new("notes.txt"), Some("clip.mp4"))).is_err());
        assert!(content(Source::Text("sample", Some("clip.mp4"))).is_err());
        let mut p = example();
        p.0["Endpoint"] = "https://other.invalid".into();
        let client = Client::new();
        let video = |len| Content {
            name: "video.mp4".into(),
            mime: "video/mp4",
            len,
            reader: std::boxed::Box::new(std::io::repeat(0).take(len)),
        };
        let build = |size| Service::YouTube.request(&client, &p, video(size));
        assert!(build(0).is_err());
        assert!(build((256u64 << 30) + 1).is_err());
        let req = build(8u64 << 30).unwrap().build().unwrap();
        assert_eq!(req.url().scheme(), "https");
        assert_eq!(req.url().host_str(), Some("www.googleapis.com"));
        assert_eq!(req.url().path(), "/upload/youtube/v3/videos");
        assert!(
            req.url()
                .query_pairs()
                .any(|(k, v)| k == "notifySubscribers" && v == "false")
        );
        assert_eq!(req.headers()["authorization"], "Bearer demo-access");
        assert!(
            req.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("multipart/related;")
        );
        assert!(req.body().unwrap().as_bytes().is_none());
        assert_eq!(
            link(&p, "ab_cd-Ef123").unwrap(),
            "https://www.youtube.com/watch?v=ab_cd-Ef123"
        );
        for id in [
            "",
            "abc",
            "ab_cd?Ef123",
            "ab_cd/Ef123",
            "https://other.invalid",
        ] {
            assert!(link(&p, id).is_err());
        }
    }
}
