use super::*;
use reqwest::{header::HeaderValue, redirect::Policy};
use std::time::Duration;

const UPLOAD_REQUEST: &str = "https://api.pushbullet.com/v2/upload-request";
const HISTORY: &str = "https://www.pushbullet.com/pushes";
const NOTE_LIMIT: usize = 32 * 1024;

pub(crate) fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub(super) fn account(raw: &Value) -> Option<Profile> {
    let settings = &raw["PushbulletSettings"];
    let key = settings["UserAPIKey"].as_str().unwrap_or_default().trim();
    let devices = settings["DeviceList"].as_array();
    if key.is_empty() && devices.is_none_or(Vec::is_empty) {
        return None;
    }
    // An invalid selection must not silently target another device.
    let index = match settings.get("SelectedDevice") {
        None => Some(0),
        Some(value) => value.as_u64().and_then(|n| usize::try_from(n).ok()),
    };
    let device = devices
        .and_then(|list| list.get(index?))
        .and_then(|item| item["Key"].as_str())
        .filter(|s| valid_id(s))
        .unwrap_or_default();
    let token = if key.starts_with("$DPAPIEncrypted$") {
        ""
    } else {
        key
    };
    Some(Profile(
        json!({"Name":"Pushbullet","RustXService":"Pushbullet","DeviceID":device,"AccessToken":token}),
    ))
}

fn invalid() -> &'static str {
    tr!(
        "Invalid Pushbullet response",
        "Некорректный ответ Pushbullet"
    )
}

fn token(p: &Profile) -> Result<HeaderValue> {
    ensure!(
        Service::of(p) == Some(Service::Pushbullet) && !Service::Pushbullet.missing_access(p),
        tr!(
            "Set the Pushbullet token and device ID",
            "Укажите токен и ID устройства Pushbullet"
        )
    );
    let raw = p.field("AccessToken");
    let bad = tr!(
        "Check the Pushbullet access token",
        "Проверьте токен Pushbullet"
    );
    ensure!(
        raw.len() <= 4096 && raw.bytes().all(|c| c.is_ascii_graphic()),
        bad
    );
    let mut value = HeaderValue::from_str(raw).context(bad)?;
    value.set_sensitive(true);
    Ok(value)
}

fn storage_url(value: &Value, host: &str) -> Result<Url> {
    let raw = value
        .as_str()
        .filter(|s| s.len() <= 8192 && !s.contains('\\') && !s.chars().any(char::is_control))
        .context(invalid())?;
    let url = Url::parse(raw).context(invalid())?;
    ensure!(
        url.scheme() == "https"
            && url.host_str() == Some(host)
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.path() != "/",
        invalid()
    );
    Ok(url)
}

fn attachment(client: &Client, route: &Value, file: Content) -> Result<(RequestBuilder, Value)> {
    let upload = storage_url(&route["upload_url"], "upload.pushbullet.com")?;
    let download = storage_url(&route["file_url"], "dl.pushbulletusercontent.com")?;
    let name = route["file_name"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 1024
                && !s.contains(['/', '\\'])
                && !s.chars().any(char::is_control)
        })
        .context(invalid())?;
    let mime = route["file_type"]
        .as_str()
        .filter(|s| {
            s.len() <= 256 && s.contains('/') && s.is_ascii() && !s.chars().any(char::is_control)
        })
        .context(invalid())?;
    let part = multipart::Part::reader_with_length(file.reader, file.len)
        .file_name(name.to_owned())
        .mime_str(mime)
        .context(invalid())?;
    // Only the multipart file goes to storage. Access-Token is API-only.
    let request = client
        .post(upload)
        .multipart(multipart::Form::new().part("file", part));
    Ok((
        request,
        json!({"type":"file","file_name":name,"file_type":mime,"file_url":download.as_str()}),
    ))
}

fn upload_file(client: &Client, p: &Profile, file: Content) -> Result<Value> {
    let route = json_reply(
        client
            .post(UPLOAD_REQUEST)
            .header("Access-Token", token(p)?)
            .json(&json!({"file_name":file.name,"file_type":file.mime})),
    )
    .context(tr!(
        "Check Pushbullet access and file limits",
        "Проверьте доступ и лимиты Pushbullet"
    ))?;
    let (request, payload) = attachment(client, &route, file)?;
    let result = request.send().map_err(|error| error.without_url())?;
    ensure!(
        result.status().is_success(),
        tr_format!(
            "Pushbullet storage failed (HTTP {})",
            "Ошибка загрузки в Pushbullet (HTTP {})",
            result.status()
        )
    );
    Ok(payload)
}

fn build_push(client: &Client, p: &Profile, mut payload: Value) -> Result<RequestBuilder> {
    let access = token(p)?;
    payload["device_iden"] = p.field("DeviceID").into();
    Ok(client
        .post(Service::Pushbullet.endpoint())
        .header("Access-Token", access)
        .json(&payload))
}

fn push_link(response: &Value, device: &str) -> Result<String> {
    ensure!(
        response
            .get("target_device_iden")
            .is_none_or(|v| v == device),
        invalid()
    );
    let push = response["iden"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(invalid())?;
    let mut url = Url::parse(HISTORY)?;
    url.query_pairs_mut().append_pair("push_iden", push);
    Ok(url.into())
}

fn push(client: &Client, p: &Profile, payload: Value) -> Result<Uploaded> {
    let result = json_reply(build_push(client, p, payload)?).context(tr!(
        "Check Pushbullet access and device",
        "Проверьте доступ и устройство Pushbullet"
    ))?;
    Ok(Uploaded {
        url: push_link(&result, p.field("DeviceID"))?,
        related: Default::default(),
    })
}

pub(super) fn send(client: &Client, p: &Profile, source: Source<'_>) -> Result<Uploaded> {
    let payload = match source {
        Source::Text(text, _) => {
            ensure!(
                !text.trim().is_empty() && text.len() <= NOTE_LIMIT,
                tr!("Enter a note up to 32 KiB", "Введите заметку до 32 КиБ")
            );
            json!({"type":"note","body":text})
        }
        Source::File(..) => upload_file(client, p, Content::new(source)?)?,
    };
    push(client, p, payload)
}

pub(crate) fn share(p: &Profile, input: &str) -> Result<()> {
    crate::upload::check_url(input)?;
    let client = Client::builder()
        .user_agent("RustX")
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(60))
        .build()?;
    push(&client, p, json!({"type":"link","url":input}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::AUTHORIZATION;

    fn profile() -> Profile {
        Profile(
            json!({"RustXService":"Pushbullet","AccessToken":"demo-key","DeviceID":"device2","Server":"https://other.invalid"}),
        )
    }
    fn route() -> Value {
        json!({"file_name":"sample.txt","file_type":"text/plain",
            "upload_url":"https://upload.pushbullet.com/upload-legacy/session",
            "file_url":"https://dl.pushbulletusercontent.com/file/sample.txt"})
    }
    #[test]
    fn only_selected_device_is_imported_and_templates_drop_secrets() {
        let mut raw = json!({"PushbulletSettings":{"DeviceList":[{"Key":"first","Name":"unselected"},{"Key":"second","Name":"private"}],"SelectedDevice":1,"UserAPIKey":"demo-key"}});
        assert!(Service::config(&raw));
        let p = Service::accounts(&raw).next().unwrap();
        assert!(Service::of(&p) == Some(Service::Pushbullet));
        assert_eq!(p.field("DeviceID"), "second");
        assert!(!p.json().contains("first") && !p.json().contains("private"));
        assert!(!Service::Pushbullet.missing_access(&p));
        let template = Service::Pushbullet.template(&p);
        assert!(template.field("DeviceID").is_empty() && !template.json().contains("demo-key"));
        raw["PushbulletSettings"]["UserAPIKey"] = "$DPAPIEncrypted$unavailable".into();
        let p = account(&raw).unwrap();
        assert!(p.field("AccessToken").is_empty() && token(&p).is_err());
        assert!(
            account(
                &json!({"PushbulletSettings":{"DeviceList":[],"SelectedDevice":0,"UserAPIKey":""}})
            )
            .is_none()
        );
    }
    #[test]
    fn missing_device_never_means_broadcast() {
        for n in [json!(-1), json!(1), json!("invalid"), json!(null)] {
            let p=account(&json!({"PushbulletSettings":{"DeviceList":[{"Key":"first"}],"SelectedDevice":n,"UserAPIKey":"demo-key"}})).unwrap();
            assert!(p.field("DeviceID").is_empty());
            assert!(build_push(&Client::new(), &p, json!({"type":"note","body":"hello"})).is_err());
        }
        let mut p = profile();
        p.0["DeviceID"] = "foo\nbar".into();
        assert!(token(&p).is_err());
        p.0["DeviceID"] = "ok".into();
        p.0["AccessToken"] = "demo\r\nX-Other:foo".into();
        assert!(token(&p).is_err());
    }
    #[test]
    fn note_and_link_requests_have_one_recipient_and_a_fixed_api() {
        let p = profile();
        for payload in [
            json!({"type":"note","body":"hello"}),
            json!({"type":"link","url":"https://example.org/a?b=c"}),
        ] {
            let request = build_push(&Client::new(), &p, payload.clone())
                .unwrap()
                .build()
                .unwrap();
            assert_eq!(
                request.url().as_str(),
                "https://api.pushbullet.com/v2/pushes"
            );
            assert!(request.headers()["access-token"].is_sensitive());
            let body: Value =
                serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
            assert_eq!(body["type"], payload["type"]);
            assert_eq!(body["device_iden"], "device2");
            assert!(!body.to_string().contains("demo-key"));
        }
        assert!(share(&p, "file:///C:/test").is_err());
        assert_eq!(
            push_link(
                &json!({"iden":"push1","target_device_iden":"device2"}),
                "device2"
            )
            .unwrap(),
            "https://www.pushbullet.com/pushes?push_iden=push1"
        );
        assert!(
            push_link(
                &json!({"iden":"push1","target_device_iden":"other"}),
                "device2"
            )
            .is_err()
        );
        assert!(push_link(&json!({"iden":"push1&x=y"}), "device2").is_err());
    }
    #[test]
    fn storage_only_receives_the_file_and_no_auth_headers() {
        let client = Client::new();
        let file = || Content::new(Source::Text("sample body", Some("sample.txt"))).unwrap();
        let (request, payload) = attachment(&client, &route(), file()).unwrap();
        let mut request = request.build().unwrap();
        assert_eq!(request.url().host_str(), Some("upload.pushbullet.com"));
        assert!(!request.headers().contains_key("access-token"));
        assert!(!request.headers().contains_key(AUTHORIZATION));
        let body = request.body_mut().as_mut().unwrap();
        assert!(body.as_bytes().is_none());
        let data = std::str::from_utf8(body.buffer().unwrap()).unwrap();
        assert!(data.contains("sample body") && data.contains("name=\"file\""));
        assert_eq!(payload["type"], "file");
        assert_eq!(payload["file_url"], route()["file_url"]);
        assert!(payload.get("upload_url").is_none());
        for (field, bad) in [
            ("upload_url", "http://upload.pushbullet.com/path"),
            (
                "upload_url",
                "https://upload.pushbullet.com.evil.example/path",
            ),
            ("upload_url", "https://user@upload.pushbullet.com/path"),
            ("upload_url", "https://upload.pushbullet.com:8080/path"),
            ("file_url", "https://other.example/file"),
            ("file_name", "../report.pdf"),
            ("file_type", "image/png\r\nextra"),
        ] {
            let mut r = route();
            r[field] = bad.into();
            assert!(attachment(&client, &r, file()).is_err());
        }
    }
}
