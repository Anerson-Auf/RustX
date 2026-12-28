use super::*;

mod flickr;
mod imageshack;

impl PublicHost {
    pub(crate) fn reset_publication(profile: &mut Profile) {
        if let Some(host) = Self::of(profile)
            && host.is_photo_account()
        {
            reset_visibility(host, &mut profile.0);
        }
    }
}

fn reset_visibility(host: PublicHost, p: &mut Value) {
    for field in ["Public", "Direct", "Friends", "Family"] {
        p[field] = false.into();
    }
    if host == PublicHost::Flickr {
        p["HideFromSearch"] = true.into();
    }
}

fn imported_key(value: &Value) -> &str {
    value
        .as_str()
        .map(str::trim)
        .filter(|v| !v.starts_with("$DPAPIEncrypted$"))
        .unwrap_or_default()
}

pub(super) fn import(host: PublicHost, p: &mut Value, raw: &Value) {
    // The application keys belong to the developer of the client. A user
    // account import must never bring over another client's credentials.
    p["APIKey"] = "".into();
    reset_visibility(host, p);
    if host == PublicHost::ImageShack {
        let options = &raw["ImageShackSettings"];
        p["AuthToken"] = imported_key(&options["Auth_token"]).into();
        for (field, default) in [("ThumbnailWidth", 256u64), ("ThumbnailHeight", 0)] {
            p[field] = options[field]
                .as_u64()
                .filter(|n| *n <= 4096)
                .unwrap_or(default)
                .into();
        }
    } else {
        let oauth = &raw["FlickrOAuthInfo"];
        p["ConsumerSecret"] = "".into();
        for field in ["UserToken", "UserSecret"] {
            p[field] = imported_key(&oauth[field]).into();
        }
        let options = &raw["FlickrSettings"];
        for field in ["Title", "Description", "Tags"] {
            p[field] = options[field].as_str().unwrap_or_default().into();
        }
        for field in ["SafetyLevel", "ContentType"] {
            p[field] = match &options[field] {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.trim().into(),
                _ => String::new(),
            }
            .into();
        }
    }
}

fn secrets(host: PublicHost) -> &'static [&'static str] {
    if host == PublicHost::ImageShack {
        &["APIKey", "AuthToken"]
    } else {
        &["APIKey", "ConsumerSecret", "UserToken", "UserSecret"]
    }
}

pub(super) fn missing(host: PublicHost, p: &Profile) -> bool {
    secrets(host)
        .iter()
        .any(|key| imported_key(&p.0[*key]).is_empty())
}

pub(super) fn label(host: PublicHost, p: &Profile) -> &'static str {
    if missing(host, p) {
        return if host == PublicHost::ImageShack {
            tr!(
                "Enter developer key and token",
                "Нужны ключ разработчика и токен"
            )
        } else {
            tr!(
                "Enter Flickr OAuth credentials",
                "Нужны данные OAuth Flickr"
            )
        };
    }
    if p.0["Public"] == true {
        tr!("Public photo", "Открытый снимок")
    } else if host == PublicHost::ImageShack {
        tr!("Unlisted · direct link", "Скрыто · прямая ссылка")
    } else if p.0["Friends"] == true || p.0["Family"] == true {
        tr!("Selected contacts", "Выбранные контакты")
    } else {
        tr!("Private", "Ограниченный доступ")
    }
}

pub(super) fn validate(host: PublicHost, p: &Profile) -> Result<()> {
    for key in ["Public", "Direct", "Friends", "Family", "HideFromSearch"] {
        ensure!(
            p.0.get(key).is_none_or(Value::is_boolean),
            tr!(
                "Check photo visibility options",
                "Проверьте доступ к снимку"
            )
        );
    }
    for key in secrets(host) {
        let key = p.field(key).trim();
        ensure!(
            key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic()),
            tr!(
                "Check the API credentials",
                "Проверьте данные доступа к API"
            )
        );
    }
    if host == PublicHost::Flickr {
        flickr::validate(p)?;
    } else {
        for key in ["ThumbnailWidth", "ThumbnailHeight"] {
            ensure!(
                p.0.get(key)
                    .is_none_or(|v| v.as_u64().is_some_and(|n| n <= 4096)),
                tr!(
                    "Use 0–4096 pixels per side",
                    "Укажите от 0 до 4096 пикселей по каждой стороне"
                )
            );
        }
    }
    Ok(())
}

pub(super) fn send(
    host: PublicHost,
    client: &Client,
    p: &Profile,
    file: Content,
) -> Result<Uploaded> {
    ensure!(!missing(host, p), label(host, p));
    let endpoint = host.endpoint(p)?;
    ensure!(
        file.len > 0 && file.mime.starts_with("image/"),
        tr!("Choose a nonempty image", "Выберите непустое изображение")
    );
    let upload = if host == PublicHost::Flickr {
        flickr::send(client, p, file, endpoint)?
    } else {
        imageshack::send(client, p, file, endpoint)?
    };
    crate::upload::after_upload(|| {
        for key in secrets(host) {
            let secret = p.field(key).trim();
            if secret.len() >= 4 {
                ensure!(
                    !upload.url.contains(secret)
                        && upload
                            .related
                            .thumbnail
                            .as_deref()
                            .is_none_or(|url| !url.contains(secret)),
                    bad_reply()
                );
            }
        }
        Ok(upload)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use PublicHost::{Flickr, ImageShack};

    #[test]
    fn sharex_keeps_user_credentials_only_and_never_grants_public_access() {
        let raw = json!({
            "ImageShackSettings":{"Username":"discard","Password":"discard","Auth_token":"test-auth",
                "ThumbnailWidth":144,"ThumbnailHeight":96,"IsPublic":true},
            "FlickrOAuthInfo":{"ConsumerKey":"discard","ConsumerSecret":"discard","UserToken":"test-token",
                "UserSecret":"test-secret","AuthVerifier":"discard"},
            "FlickrSettings":{"Title":"Walk","Tags":"trees","SafetyLevel":"2","ContentType":2,
                "IsPublic":"1","IsFriend":"1","IsFamily":"1","DirectLink":true}
        });
        assert!(Hosted::config(&raw));
        for host in [ImageShack, Flickr] {
            assert!(host.configured(&raw));
            let mut p = host.profile(&raw);
            assert!(!p.json().contains("discard"));
            assert!(host.needs_key(&p));
            assert!(p.validate().is_ok());
            assert!(p.supports("img") && !p.supports("file") && !p.supports("text"));
            assert_eq!(p.0["Public"], false);
            if host == ImageShack {
                assert_eq!(p.field("AuthToken"), "test-auth");
                assert_eq!(p.0["ThumbnailWidth"], 144);
            } else {
                assert_eq!(p.field("UserToken"), "test-token");
                assert_eq!(p.field("UserSecret"), "test-secret");
                assert_eq!(p.field("ContentType"), "2");
                assert_eq!(p.field("Title"), "Walk");
                for key in ["Friends", "Family", "Direct"] {
                    assert_eq!(p.0[key], false);
                    p.0[key] = true.into();
                }
                p.0["ConsumerSecret"] = "test-consumer".into();
            }
            p.0["APIKey"] = "test-developer".into();
            p.0["Public"] = true.into();
            p.0["Direct"] = true.into();
            assert!(!host.needs_key(&p));
            let template = host.template(&p);
            assert!(!template.json().contains("test-"));
            assert!(host.needs_key(&template));
            assert_eq!(template.0["Public"], false);
            PublicHost::reset_publication(&mut p);
            for flag in ["Friends", "Family", "Public", "Direct"] {
                assert_ne!(p.0[flag], true);
            }
            p.0["Server"] = "https://other.invalid".into();
            assert!(p.validate().is_err());
        }
    }

    #[test]
    fn encrypted_or_absent_material_never_goes_to_the_network() {
        let raw = json!({"ImageShackSettings":{"Auth_token":"$DPAPIEncrypted$hidden"},
            "FlickrOAuthInfo":{"UserToken":"$DPAPIEncrypted$hidden","UserSecret":"$DPAPIEncrypted$hidden"}});
        for host in [ImageShack, Flickr] {
            let p = host.profile(&raw);
            assert!(host.needs_key(&p));
            assert!(!p.json().contains("hidden"));
            assert!(Hosted::Public(host).missing_access(&p).is_some());
        }
    }
}
