use super::*;
use std::path::Path;

fn extension_ok(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
}

fn request(
    host: PublicHost,
    client: &Client,
    p: &Profile,
    file: Content,
) -> Result<RequestBuilder> {
    let endpoint = host.endpoint(p)?;
    let key = secret(p, "APIKey")?.trim();
    ensure!(
        !host.needs_key(p) && key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic()),
        tr!("Check the API key", "Проверьте API-ключ")
    );
    let form = multipart::Form::new();
    let form = match host {
        PublicHost::Sul => form
            .text("wizard", "true")
            .text("key", key.to_owned())
            .text("client", "rustx"),
        PublicHost::Lithiio => {
            ensure!(
                file.len > 0
                    && Path::new(&file.name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(extension_ok),
                tr!(
                    "LobFile requires a nonempty file with a valid extension up to 32 characters",
                    "Для LobFile нужен непустой файл с расширением до 32 символов"
                )
            );
            form.text("api_key", key.to_owned())
        }
        _ => anyhow::bail!(bad_url()),
    };
    Ok(client
        .post(endpoint)
        .multipart(form.part("file", part(file)?)))
}

fn sul_link(v: &Value) -> Result<String> {
    ensure!(
        v["error"].is_null() || v["error"] == "" || v["error"] == false,
        bad_reply()
    );
    ensure!(v["protocol"] == "https://", bad_reply());
    let domain = v["domain"].as_str().context(bad_reply())?;
    ensure!(
        domain == "s-ul.eu"
            || domain.strip_suffix(".s-ul.eu").is_some_and(|label| {
                label.len() <= 63
                    && valid_id(label)
                    && !label.starts_with('-')
                    && !label.ends_with('-')
            }),
        tr!(
            "Uploaded, but the reply did not contain an s-ul.eu link. Check your account.",
            "Загружено, но в ответе нет ссылки s-ul.eu. Проверьте аккаунт."
        )
    );
    let id = v["filename"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(bad_reply())?;
    let extension = match &v["extension"] {
        Value::Null => "",
        Value::String(s) if s.is_empty() || s.strip_prefix('.').is_some_and(extension_ok) => {
            s.as_str()
        }
        _ => anyhow::bail!(bad_reply()),
    };
    Ok(format!("https://{domain}/{id}{extension}"))
}

fn lob_link(v: &Value) -> Result<String> {
    ensure!(v["success"] == true, bad_reply());
    let raw = v["url"].as_str().context(bad_reply())?;
    let path = raw
        .strip_prefix("https://lobfile.com/")
        .context(bad_reply())?;
    let (kind, name) = path.split_once('/').context(bad_reply())?;
    ensure!(
        matches!(kind, "file" | "image" | "video" | "text" | "audio")
            && (1..=512).contains(&name.len())
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+')),
        bad_reply()
    );
    Ok(raw.to_owned())
}

fn uploaded(host: PublicHost, p: &Profile, reply: &Value) -> Result<Uploaded> {
    let url = match host {
        PublicHost::Sul => sul_link(reply)?,
        PublicHost::Lithiio => lob_link(reply)?,
        _ => anyhow::bail!(bad_reply()),
    };
    ensure!(!url.contains(secret(p, "APIKey")?.trim()), bad_reply());
    // ShareX constructs a deletion URL containing the entire s-ul account key.
    // Keep that credential out of the clipboard, history and related links.
    Ok(Uploaded {
        url,
        related: Related::default(),
    })
}

pub(super) fn send(
    host: PublicHost,
    client: &Client,
    p: &Profile,
    file: Content,
) -> Result<Uploaded> {
    let reply = json_response(request(host, client, p, file)?)?;
    uploaded(host, p, &reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use PublicHost::{Lithiio, Sul};

    fn profiles(raw: &str) -> Value {
        json!({"SulAPIKey":raw,"LithiioSettings":{"UserAPIKey":raw}})
    }

    #[test]
    fn sharex_keys_preserve_accounts_but_never_enable_anonymous_uploads() {
        for host in [Sul, Lithiio] {
            let raw = profiles("example-key");
            assert!(Hosted::config(&raw));
            assert!(host.configured(&raw));
            let mut profile = host.profile(&raw);
            assert_eq!(profile.field("APIKey"), "example-key");
            assert_eq!(Hosted::of(&profile), Some(Hosted::Public(host)));
            assert!(!host.needs_key(&profile));
            assert!(
                ["img", "text", "file"]
                    .iter()
                    .all(|kind| host.accepts(kind))
            );
            profile.0["Server"] = "https://example.invalid/?key=example-key".into();
            assert!(profile.validate().is_err());
            let template = host.template(&profile);
            assert!(host.needs_key(&template));
            assert!(!template.json().contains("example-key"));
            assert!(template.validate().is_ok());
            for raw in [
                "",
                "$DPAPIEncrypted$protected",
                "  $DPAPIEncrypted$protected",
            ] {
                let mut p = host.profile(&profiles(raw));
                assert!(host.needs_key(&p));
                assert_eq!(p.field("APIKey"), "");
                p.0["Anonymous"] = true.into();
                assert!(host.needs_key(&p) && p.validate().is_err());
            }
        }
    }

    #[test]
    fn fixed_multipart_endpoints_and_lobfile_constraints() {
        let client = Client::new();
        for host in [Sul, Lithiio] {
            let p = host.profile(&profiles("example-key"));
            let file = Content::new(Source::Text("sample", Some("clip.txt"))).unwrap();
            let req = request(host, &client, &p, file).unwrap().build().unwrap();
            assert_eq!(req.url().as_str(), host.default_url());
            assert!(
                req.headers()["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with("multipart/form-data;")
            );
            assert!(req.body().unwrap().as_bytes().is_none());
        }
        let p = Lithiio.profile(&profiles("example-key"));
        for (contents, name) in [
            ("", "clip.txt"),
            ("text", "noExtension"),
            ("text", "invalid.#"),
            ("text", "file.123456789012345678901234567890123"),
        ] {
            let file = Content::new(Source::Text(contents, Some(name))).unwrap();
            assert!(request(Lithiio, &client, &p, file).is_err());
        }
    }

    #[test]
    fn sul_has_no_secret_deletion_link_or_untrusted_domain() {
        let p = Sul.profile(&profiles("example-key"));
        let reply = json!({"protocol":"https://","domain":"sample.s-ul.eu","filename":"abc_123","extension":".png","error":""});
        let file = uploaded(Sul, &p, &reply).unwrap();
        assert_eq!(file.url, "https://sample.s-ul.eu/abc_123.png");
        assert!(file.related.deletion.is_none());
        for (k, v) in [
            ("domain", "s-ul.eu.other.invalid"),
            ("domain", "evil.invalid@sample.s-ul.eu"),
            ("protocol", "http://"),
            ("filename", "../x"),
            ("extension", "?key=secret"),
            ("filename", "example-key"),
            ("error", "invalid key"),
        ] {
            let mut bad = reply.clone();
            bad[k] = v.into();
            assert!(uploaded(Sul, &p, &bad).is_err());
        }
    }

    #[test]
    fn lobfile_only_accepts_direct_https_links() {
        let p = Lithiio.profile(&profiles("example-key"));
        for kind in ["file", "image", "audio", "text", "video"] {
            let path = format!("https://lobfile.com/{kind}/file_A-42");
            let reply = json!({"success":true,"url":path});
            assert_eq!(uploaded(Lithiio, &p, &reply).unwrap().url, path);
        }
        for path in [
            "https://lobfile.com.evil.invalid/file/name",
            "https://lobfile.com/file/../account",
            "https://lobfile.com/file/example-key.png",
            "https://lobfile.com/file/name?key=test",
            "https://lobfile.com/api/delete",
            "https://evil.invalid/file/demo",
        ] {
            assert!(uploaded(Lithiio, &p, &json!({"success":true,"url":path})).is_err());
        }
        assert!(
            uploaded(
                Lithiio,
                &p,
                &json!({"success":false,"url":"https://lobfile.com/file/a.txt"})
            )
            .is_err()
        );
    }
}
