use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::hmac;
use std::{collections::BTreeMap, fmt::Write as _, time::Duration};

const REST: &str = "https://api.flickr.com/services/rest/";
type Fields = BTreeMap<&'static str, String>;

pub(super) fn validate(p: &Profile) -> Result<()> {
    for key in ["Title", "Description", "Tags"] {
        let text = p.field(key);
        ensure!(
            text.len() <= 8192 && !text.contains('\0'),
            tr!(
                "Flickr metadata is too long or contains invalid text",
                "Слишком длинные или некорректные данные снимка Flickr"
            )
        );
    }
    for key in ["SafetyLevel", "ContentType"] {
        ensure!(
            matches!(p.field(key), "" | "1" | "2" | "3"),
            tr!(
                "Use 1, 2 or 3 for safety and content type, or leave them blank",
                "Для уровня безопасности и типа выберите 1, 2, 3 или оставьте поле пустым"
            )
        );
    }
    ensure!(
        p.0["Direct"] != true || p.0["Public"] == true,
        tr!(
            "Only public photos can use direct links",
            "Прямые ссылки доступны только для открытых снимков"
        )
    );
    Ok(())
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            write!(&mut out, "%{b:02X}").unwrap();
        }
    }
    out
}

// Flickr signs all multipart fields except the file. The field names are
// fixed ASCII identifiers, so their sort order is unchanged by escaping.
fn signature(method: &str, endpoint: &str, fields: &Fields, consumer: &str, user: &str) -> String {
    let parameters = fields
        .iter()
        .map(|(key, value)| format!("{key}={}", escape(value)))
        .collect::<Vec<_>>()
        .join("&");
    let base = format!("{method}&{}&{}", escape(endpoint), escape(&parameters));
    let key = format!("{}&{}", escape(consumer), escape(user));
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key.as_bytes());
    STANDARD.encode(hmac::sign(&key, base.as_bytes()).as_ref())
}

fn authorize(p: &Profile, endpoint: &str, mut fields: Fields) -> Result<Fields> {
    fields.extend([
        ("oauth_consumer_key", secret(p, "APIKey")?.trim().to_owned()),
        ("oauth_token", secret(p, "UserToken")?.trim().to_owned()),
        ("oauth_nonce", uuid::Uuid::new_v4().simple().to_string()),
        (
            "oauth_timestamp",
            chrono::Utc::now().timestamp().to_string(),
        ),
        ("oauth_signature_method", "HMAC-SHA1".into()),
        ("oauth_version", "1.0".into()),
    ]);
    let mac = signature(
        "POST",
        endpoint,
        &fields,
        secret(p, "ConsumerSecret")?.trim(),
        secret(p, "UserSecret")?.trim(),
    );
    fields.insert("oauth_signature", mac);
    Ok(fields)
}

fn upload_fields(p: &Profile) -> Fields {
    let mut fields = Fields::new();
    for (field, key) in [
        ("title", "Title"),
        ("description", "Description"),
        ("tags", "Tags"),
        ("safety_level", "SafetyLevel"),
        ("content_type", "ContentType"),
    ] {
        if !p.field(key).is_empty() {
            fields.insert(field, p.field(key).to_owned());
        }
    }
    for (field, key) in [
        ("is_public", "Public"),
        ("is_friend", "Friends"),
        ("is_family", "Family"),
    ] {
        fields.insert(field, if p.0[key] == true { "1" } else { "0" }.into());
    }
    fields.insert(
        "hidden",
        if p.0["Public"] == true && p.0["HideFromSearch"] == false {
            "1"
        } else {
            "2"
        }
        .into(),
    );
    fields
}

fn request(client: &Client, p: &Profile, file: Content, endpoint: Url) -> Result<RequestBuilder> {
    let fields = authorize(p, endpoint.as_str(), upload_fields(p))?;
    let mut form = multipart::Form::new();
    for (field, value) in fields {
        form = form.text(field, value);
    }
    Ok(client
        .post(endpoint)
        .multipart(form.part("photo", part(file)?)))
}

fn photo_id(text: &str) -> Result<String> {
    let xml = roxmltree::Document::parse(text).map_err(|_| anyhow::anyhow!(bad_reply()))?;
    let root = xml.root_element();
    ensure!(
        root.has_tag_name("rsp")
            && root.attribute("stat").or_else(|| root.attribute("status")) == Some("ok"),
        tr!(
            "Flickr rejected the upload. Check write access and account limits.",
            "Flickr отклонил загрузку. Проверьте право записи и лимиты аккаунта."
        )
    );
    crate::upload::after_upload(|| {
        let id = root
            .children()
            .find(|child| child.has_tag_name("photoid"))
            .and_then(|node| node.text())
            .context(bad_reply())?
            .trim();
        ensure!(
            (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()),
            bad_reply()
        );
        Ok(id.into())
    })
}

fn direct_source(reply: &Value, id: &str) -> Option<String> {
    if reply["stat"] != "ok" {
        return None;
    }
    let prefix = format!("{id}_");
    reply["sizes"]["size"]
        .as_array()?
        .iter()
        .rev()
        .find_map(|size| {
            let raw = size["source"].as_str()?;
            let url = link_url(raw).ok()?;
            let host = url.host_str()?;
            let server = host.strip_suffix(".staticflickr.com")?;
            if url.scheme() != "https"
                || url.port().is_some()
                || url.query().is_some()
                || !(server == "live"
                    || server
                        .strip_prefix("farm")
                        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
            {
                return None;
            }
            let path = raw
                .strip_prefix("https://")?
                .strip_prefix(host)?
                .strip_prefix('/')?;
            let (bucket, name) = path.split_once('/')?;
            if bucket.is_empty()
                || !bucket.bytes().all(|b| b.is_ascii_digit())
                || !name.starts_with(&prefix)
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            {
                return None;
            }
            Some(raw.to_owned())
        })
}

fn direct(client: &Client, p: &Profile, id: &str) -> Result<String> {
    let fields = authorize(
        p,
        REST,
        Fields::from([
            ("method", "flickr.photos.getSizes".into()),
            ("photo_id", id.into()),
            ("format", "json".into()),
            ("nojsoncallback", "1".into()),
        ]),
    )?;
    let result = json_response(
        client
            .post(REST)
            .timeout(Duration::from_secs(12))
            .form(&fields),
    )?;
    direct_source(&result, id).context(bad_reply())
}

pub(super) fn send(client: &Client, p: &Profile, file: Content, endpoint: Url) -> Result<Uploaded> {
    let reply = response(request(client, p, file, endpoint)?)?;
    let mut bytes = Vec::new();
    reply.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, bad_reply());
    let id = photo_id(std::str::from_utf8(&bytes).context(bad_reply())?)?;
    // The upload already succeeded. An unavailable original must not prompt
    // the user to retry and create a duplicate.
    let mut url = format!("https://www.flickr.com/photo.gne?id={id}");
    if p.0["Public"] == true
        && p.0["Direct"] == true
        && let Ok(source) = direct(client, p, &id)
    {
        url = source;
    }
    Ok(Uploaded {
        url,
        related: Related::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn success_without_photo_id_is_unconfirmed_but_explicit_failure_can_retry() {
        let accepted = photo_id("<rsp stat=\"ok\"><photoid>?</photoid></rsp>").unwrap_err();
        assert!(accepted.is::<crate::upload::MissingLink>());
        let refused = photo_id("<rsp stat=\"fail\"><err code=\"1\"/></rsp>").unwrap_err();
        assert!(!refused.is::<crate::upload::MissingLink>());
    }
    #[test]
    fn published_oauth_1_photo_example_matches() {
        // Public interoperability vector from OAuth Core 1.0, appendix A.5.
        let fields = Fields::from([
            ("size", "original".into()),
            ("file", "vacation.jpg".into()),
            ("oauth_consumer_key", "dpf43f3p2l4k3l03".into()),
            ("oauth_nonce", "kllo9940pd9333jh".into()),
            ("oauth_signature_method", "HMAC-SHA1".into()),
            ("oauth_timestamp", "1191242096".into()),
            ("oauth_token", "nnch734d00sl2jdk".into()),
            ("oauth_version", "1.0".into()),
        ]);
        assert_eq!(
            signature(
                "GET",
                "http://photos.example.net/photos",
                &fields,
                "kd94hf93k423kf44",
                "pfkkdhi9sl3r4s00"
            ),
            "tR3+Ty81lMeYAr/Fid0kMTYa/WM="
        );
        assert_eq!(escape("a +&= /ё~"), "a%20%2B%26%3D%20%2F%D1%91~");
    }

    #[test]
    fn flickr_defaults_override_account_visibility_and_secrets_never_become_fields() {
        let host = PublicHost::Flickr;
        let mut p = host.profile(
            &json!({"FlickrOAuthInfo":{"UserToken":"example-token","UserSecret":"example-secret"},
            "FlickrSettings":{"Title":"A + B","IsPublic":"1","SafetyLevel":"3","DirectLink":true}}),
        );
        p.0["APIKey"] = "example-key".into();
        p.0["ConsumerSecret"] = "demo-secret".into();
        let fields = authorize(&p, host.default_url(), upload_fields(&p)).unwrap();
        for key in ["is_public", "is_friend", "is_family"] {
            assert_eq!(fields[key], "0");
        }
        assert_eq!(fields["hidden"], "2");
        assert_eq!(fields["title"], "A + B");
        assert_eq!(fields["safety_level"], "3");
        assert!(fields.contains_key("oauth_signature"));
        assert!(!fields.values().any(|v| v.contains("secret")));
        let mut file = Content::new(Source::Text("sample", Some("sample.png"))).unwrap();
        file.mime = "image/png";
        let req = request(&Client::new(), &p, file, host.endpoint(&p).unwrap())
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.url().as_str(), "https://up.flickr.com/services/upload/");
        assert!(req.body().unwrap().as_bytes().is_none());
        p.0["Direct"] = true.into();
        assert!(host.endpoint(&p).is_err());
        p.0["Public"] = true.into();
        assert!(host.endpoint(&p).is_ok());
        p.0["SafetyLevel"] = "0".into();
        assert!(host.endpoint(&p).is_err());
    }

    #[test]
    fn only_a_valid_photo_id_and_matching_static_source_are_accepted() {
        assert_eq!(
            photo_id("<rsp stat=\"ok\"><photoid>123</photoid></rsp>").unwrap(),
            "123"
        );
        for bad in [
            "<rsp stat=\"fail\"><photoid>123</photoid></rsp>",
            "<rsp stat=\"ok\"><photoid>../evil</photoid></rsp>",
            "<photoid>1</photoid>",
        ] {
            assert!(photo_id(bad).is_err());
        }
        let result = |url: &str| json!({"stat":"ok","sizes":{"size":[{"source":url}]}});
        let good = "https://live.staticflickr.com/28/123_abc_o.jpg";
        assert_eq!(direct_source(&result(good), "123").as_deref(), Some(good));
        for bad in [
            "https://live.staticflickr.com/28/123_abc_o.jpg?secret=value",
            "https://live.staticflickr.com.evil.invalid/28/123_abc.jpg",
            "https://live.staticflickr.com/28/987_abc.jpg",
            "https://evil.invalid@farm1.staticflickr.com/28/123_abc.jpg",
            "https://live.staticflickr.com/../28/123_abc.jpg",
        ] {
            assert!(direct_source(&result(bad), "123").is_none());
        }
    }
}
