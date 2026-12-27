use super::*;

pub(super) fn immich(client: &Client, p: &Profile, mut root: Url, file: Content) -> Result<Url> {
    ensure!(
        file.mime.starts_with("image/") || file.mime.starts_with("video/"),
        tr!(
            "Choose an image or video for Immich",
            "Для Immich выберите изображение или видео"
        )
    );
    let token = secret(p, "APIKey")?;
    let path = root.path().trim_end_matches('/');
    let normalized = path.to_ascii_lowercase();
    let prefix = ["/api/assets", "/api"]
        .into_iter()
        .find(|suffix| normalized.ends_with(suffix))
        .map_or(path, |suffix| &path[..path.len() - suffix.len()])
        .to_owned();
    root.set_path(&prefix);
    let post = |url: Url| {
        client
            .post(url)
            .header("x-api-key", token)
            .header("Accept", "application/json")
    };
    let stamp = chrono::Utc::now().to_rfc3339();
    let form = multipart::Form::new()
        .text(
            "deviceAssetId",
            format!("RustX-{}", uuid::Uuid::new_v4().simple()),
        )
        .text("deviceId", "RustX")
        .text("fileCreatedAt", stamp.clone())
        .text("fileModifiedAt", stamp)
        .text("isFavorite", "false")
        .text("filename", file.name.clone())
        .part("assetData", part(file)?);
    let result = json_response(post(append(&root, ["api", "assets"])?).multipart(form))?;
    let id = result["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(bad_reply())?;
    if p.0["Share"] != true {
        return append(&root, ["photos", id]);
    }
    let link = json_response(post(append(&root, ["api", "shared-links"])?).json(&json!({
        "type":"INDIVIDUAL","assetIds":[id],"allowUpload":false,
        "allowDownload":p.0["AllowDownload"]!=false,"showMetadata":p.0["ShowMetadata"]==true
    })))
    .context(share_failed())?;
    let key = link["key"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(share_failed())?;
    append(&root, ["share", key])
}

pub(super) fn plik_ttl(v: &Value) -> Result<i32> {
    let error = tr!(
        "Check Plik expiration and time unit",
        "Проверьте срок действия и единицы времени Plik"
    );
    let unit = match v.get("TTLUnit") {
        Some(n) => n.as_u64().context(error)?,
        None => 2,
    };
    let seconds = match unit {
        0 => 86400.,
        1 => 3600.,
        2 => 60.,
        3 => return Ok(-1),
        _ => anyhow::bail!(error),
    };
    let duration = match v.get("TTL") {
        Some(n) => n.as_f64().context(error)?,
        None => 30.,
    };
    let total = (seconds * duration).round_ties_even();
    ensure!((1.0..=i32::MAX as f64).contains(&total), error);
    Ok(total as i32)
}

pub(super) fn plik_profile(settings: &Value) -> Value {
    let mut profile = json!({
        "APIKey":credential(&settings["APIKey"]),
        "Login":settings["Login"].as_str().unwrap_or_default(),
        "Password":credential(&settings["Password"]),
        "Comment":if settings["HasComment"]==true {settings["Comment"].as_str().unwrap_or_default()}else {""}
    });
    for key in ["TTLUnit", "TTL", "Removable", "OneShot", "IsSecured"] {
        if let Some(value) = settings.get(key) {
            profile[key] = value.clone();
        }
    }
    profile
}

pub(super) fn plik(client: &Client, p: &Profile, root: Url, file: Content) -> Result<Url> {
    let token = secret(p, "APIKey")?;
    let mut metadata = json!({
        "ttl":plik_ttl(&p.0)?,
        "oneShot":p.0["OneShot"]==true,
        "removable":p.0["Removable"]==true,
        "files":{"0":{"fileName":file.name,"fileType":file.mime,"fileSize":file.len}}
    });
    if !p.field("Comment").is_empty() {
        metadata["comments"] = p.field("Comment").into();
    }
    if p.0["IsSecured"] == true {
        metadata["protectedByPassword"] = true.into();
        metadata["login"] = secret(p, "Login")?.into();
        metadata["password"] = secret(p, "Password")?.into();
    }
    let post = |url: Url| client.post(url).header("X-PlikToken", token);
    let upload = json_response(post(append(&root, ["upload"])?).json(&metadata))?;
    let id = upload["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(bad_reply())?;
    let ticket = upload["uploadToken"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
        .context(bad_reply())?;
    for (requested, confirmed) in [("IsSecured", "protectedByPassword"), ("OneShot", "oneShot")] {
        ensure!(
            p.0[requested] != true || upload[confirmed] == true,
            tr!(
                "Plik did not confirm the requested protection. No file sent",
                "Plik не подтвердил защиту. Файл не отправлен"
            )
        );
    }
    let assigned = match &upload["files"] {
        Value::Object(files) if files.len() == 1 => files.values().next(),
        Value::Array(files) if files.len() == 1 => files.first(),
        _ => None,
    }
    .context(bad_reply())?;
    let fid = assigned["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(bad_reply())?;
    let name = assigned["fileName"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context(bad_reply())?;
    let link = append(&root, ["file", id, fid, name])?;
    let target = append(&root, ["file", id, fid, &file.name])?;
    let form = multipart::Form::new().part("file", part(file)?);
    let mut request = post(target).header("x-uploadtoken", ticket);
    if p.0["IsSecured"] == true {
        request = request.basic_auth(secret(p, "Login")?, Some(secret(p, "Password")?));
    }
    response(request.multipart(form))?;
    Ok(link)
}
