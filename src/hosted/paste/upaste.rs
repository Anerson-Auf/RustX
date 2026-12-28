use super::*;
use PasteHost::Upaste;

pub(super) const MINUTES: [&str; 7] = ["0", "10", "60", "1440", "10080", "20160", "43200"];

pub(super) fn settings(raw: &Value) -> Value {
    let exposure = match raw.get("UpasteIsPublic") {
        Some(Value::Bool(true)) => "Public",
        Some(Value::Bool(false)) | None => "Unlisted",
        _ => "",
    };
    json!({
        "APIKey":credential(&raw["UpasteUserKey"]).trim(),
        "Exposure":exposure,
        "Expiration":"N",
        "Title":"",
        "Syntax":"text",
        "RawURL":false,
    })
}

pub(super) fn check(p: &Profile) -> Result<()> {
    ensure!(
        EXPOSURE.contains(&p.field("Exposure")) && p.0["RawURL"].is_boolean(),
        tr!(
            "Choose uPaste visibility and link type",
            "Выберите доступ и формат ссылки uPaste"
        )
    );
    ensure!(
        p.field("APIKey").bytes().all(|c| c.is_ascii_graphic()),
        tr!("Check the uPaste API key", "Проверьте API-ключ uPaste")
    );
    Ok(())
}

pub(super) fn request(request: RequestBuilder, p: &Profile, text: &str) -> Result<RequestBuilder> {
    let privacy = match p.field("Exposure") {
        "Public" => "0",
        "Unlisted" => "1",
        "Private" => "2",
        _ => anyhow::bail!(bad_url()),
    };
    let mut fields = vec![
        ("paste", text),
        ("privacy", privacy),
        ("expire", Upaste.expiration(p)?),
    ];
    for (field, value) in [("syntax", p.field("Syntax")), ("name", p.field("Title"))] {
        if !value.is_empty() {
            fields.push((field, value));
        }
    }
    Ok(request.bearer_auth(secret(p, "APIKey")?).form(&fields))
}

fn status(code: u16) -> Result<()> {
    match code {
        201 => Ok(()),
        401 | 403 => anyhow::bail!(tr!(
            "Check your uPaste API key",
            "Проверьте свой API-ключ uPaste"
        )),
        413 => anyhow::bail!(tr!(
            "Text exceeds your uPaste account limit",
            "Текст превышает лимит вашего аккаунта uPaste"
        )),
        429 => anyhow::bail!(tr!(
            "Wait 30 seconds before sending another paste",
            "Подождите 30 секунд перед следующей отправкой"
        )),
        _ => anyhow::bail!(tr_format!(
            "uPaste rejected the request (HTTP {code})",
            "uPaste отклонил запрос (HTTP {code})"
        )),
    }
}

pub(super) fn response(request: RequestBuilder) -> Result<Response> {
    let reply = request.send().map_err(|e| e.without_url()).context(tr!(
        "Cannot reach uPaste",
        "Не удалось подключиться к uPaste"
    ))?;
    status(reply.status().as_u16())?;
    Ok(reply)
}

pub(super) fn accepted(p: &Profile, reply: impl Read) -> Result<Url> {
    crate::upload::after_upload(|| {
        let mut data = Vec::new();
        reply.take(8193).read_to_end(&mut data)?;
        ensure!(data.len() <= 8192, bad_reply());
        result(p, &data)
    })
}

pub(super) fn result(p: &Profile, data: &[u8]) -> Result<Url> {
    let reply: Value = serde_json::from_slice(data).map_err(|_| anyhow::anyhow!(bad_reply()))?;
    let paste = &reply["paste"];
    ensure!(
        reply["status"] == "success"
            && paste.get("privacy").is_none_or(|v| v
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(p.field("Exposure"))))
            && paste
                .get("burn")
                .is_none_or(|v| v.as_u64() == Some(0) || v.as_bool() == Some(false)),
        bad_reply()
    );
    let key = paste["key"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(bad_reply())?;
    let link = format!("https://upaste.me/{key}");
    ensure!(paste["link"] == link.as_str(), bad_reply());
    if p.0["RawURL"] == true {
        let raw = format!("https://upaste.me/r/{key}");
        ensure!(paste["raw"] == raw.as_str(), bad_reply());
        return link_url(&raw);
    }
    link_url(&link)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Profile {
        Upaste.profile(&json!({"UpasteUserKey":"test-api-key","UpasteIsPublic":false}))
    }

    #[test]
    fn unconfirmed_link_after_created_is_not_retryable() {
        let p = account();
        for body in [
            "{}",
            "{\"status\":\"success\",\"paste\":{}}",
            "bad response",
        ] {
            assert!(
                accepted(&p, body.as_bytes())
                    .unwrap_err()
                    .is::<crate::upload::MissingLink>()
            );
        }
        assert!(!status(429).unwrap_err().is::<crate::upload::MissingLink>());
        let mut p = p;
        p.0["Exposure"] = "Public".into();
        assert_eq!(Upaste.template(&p).field("Exposure"), "Unlisted");
        p.0["Exposure"] = "Private".into();
        assert_eq!(Upaste.template(&p).field("Exposure"), "Private");
    }
    #[test]
    fn imports_sharex_visibility_but_never_exports_an_api_key_in_a_template() {
        let factory = json!({"UpasteIsPublic":false,"UpasteUserKey":""});
        assert!(Hosted::config(&factory));
        assert!(!Upaste.configured(&factory));
        let raw = json!({"UpasteIsPublic":true,"UpasteUserKey":"$DPAPIEncrypted$sample"});
        assert!(Upaste.configured(&raw));
        let imported = Upaste.profile(&raw);
        assert!(
            imported.supports("text") && !imported.supports("img") && !imported.supports("file")
        );
        assert_eq!(imported.field("RustXService"), "Upaste");
        assert_eq!(imported.field("Exposure"), "Public");
        assert_eq!(Upaste.expiration(&imported).unwrap(), "0");
        assert!(!imported.json().contains("DPAPI"));
        assert!(Upaste.missing(&imported).is_some());
        let mut p = account();
        p.0["Title"] = "private title".into();
        p.0["Headers"] = json!({"Authorization":"fake-header"});
        p.0["RawURL"] = true.into();
        p.0["Expiration"] = "W2".into();
        let exported = Upaste.template(&p);
        assert!(Upaste.missing(&exported).is_some());
        assert_eq!(exported.field("Exposure"), "Unlisted");
        assert_eq!(exported.field("Expiration"), "W2");
        assert_eq!(exported.0["RawURL"], true);
        for value in ["test-api-key", "private title", "fake-header"] {
            assert!(!exported.json().contains(value));
        }
        assert_eq!(Upaste.template(&exported).0, exported.0);
    }

    #[test]
    fn create_uses_fixed_https_endpoint_with_sensitive_header_and_expiry_in_minutes() {
        let mut p = account();
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        p.0["Title"] = "Build log".into();
        p.0["Syntax"] = "rust".into();
        for (access, code, expiry, minutes) in [
            ("Public", "0", "N", "0"),
            ("Unlisted", "1", "H1", "60"),
            ("Private", "2", "D1", "1440"),
        ] {
            p.0["Exposure"] = access.into();
            p.0["Expiration"] = expiry.into();
            Upaste.check(&p).unwrap();
            let req = Upaste
                .request(&client, &p, Upaste.endpoint(&p).unwrap(), "log & notes")
                .unwrap()
                .build()
                .unwrap();
            assert_eq!(req.url().as_str(), "https://upaste.me/api/v2/paste");
            let auth = &req.headers()["authorization"];
            assert!(auth.is_sensitive());
            assert_eq!(auth, "Bearer test-api-key");
            let body = std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap();
            assert_eq!(
                body,
                format!(
                    "paste=log+%26+notes&privacy={code}&expire={minutes}&syntax=rust&name=Build+log"
                )
            );
        }
        p.0["Server"] = "https://other.invalid".into();
        assert!(p.validate().is_err());
    }

    #[test]
    fn rejects_invalid_access_and_limit_errors_without_echoing_input() {
        assert!(status(201).is_ok());
        for code in [302, 401, 403, 413, 429, 500] {
            assert!(status(code).is_err());
        }
        let invalid = Upaste.profile(&json!({"UpasteIsPublic":"false"}));
        assert!(Upaste.check(&invalid).is_err());
        let mut p = account();
        p.0["Title"] = "я".repeat(64).into();
        Upaste.check(&p).unwrap();
        p.0["Title"] = "я".repeat(65).into();
        assert!(Upaste.check(&p).is_err());
        let error = Upaste
            .result(&p, br#"{"status":"error","error":"test-api-key"}"#)
            .unwrap_err();
        assert!(!error.to_string().contains("test-api-key"));
    }

    #[test]
    fn only_returns_links_matching_the_paste_key_and_visibility() {
        let mut p = account();
        let mut reply = json!({"status":"success","paste":{
            "key":"abc123","link":"https://upaste.me/abc123",
            "raw":"https://upaste.me/r/abc123","privacy":"unlisted","burn":0
        }});
        let read = |p: &Profile, doc: &Value| Upaste.result(p, doc.to_string().as_bytes());
        assert_eq!(
            read(&p, &reply).unwrap().as_str(),
            "https://upaste.me/abc123"
        );
        p.0["RawURL"] = true.into();
        assert_eq!(
            read(&p, &reply).unwrap().as_str(),
            "https://upaste.me/r/abc123"
        );
        for (field, value) in [
            ("key", "../../bad"),
            ("link", "https://upaste.me.example.org/abc123"),
            ("raw", "http://upaste.me/r/abc123"),
            ("raw", "https://upaste.me/r/other"),
            ("privacy", "public"),
        ] {
            let mut bad = reply.clone();
            bad["paste"][field] = value.into();
            assert!(read(&p, &bad).is_err());
        }
        reply["paste"]["burn"] = 1.into();
        assert!(read(&p, &reply).is_err());
    }
}
