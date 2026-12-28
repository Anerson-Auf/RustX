use super::*;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use ring::digest::{Context as Digest, SHA1_FOR_LEGACY_USE_ONLY};
use std::io;

pub(super) fn bucket(p: &Profile) -> Result<&str> {
    let name = p.field("Bucket");
    ensure!(
        (6..=50).contains(&name.len())
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        tr!("Check the B2 bucket name", "Проверьте имя бакета B2")
    );
    Ok(name)
}

// B2 supports a trailing 40-byte checksum, so large files only need one pass.
struct CheckedBody {
    source: io::Take<Box<dyn Read + Send>>,
    digest: Option<Digest>,
    tail: Cursor<Vec<u8>>,
}
impl CheckedBody {
    fn new(file: Content) -> Self {
        Self {
            source: file.reader.take(file.len),
            digest: Some(Digest::new(&SHA1_FOR_LEGACY_USE_ONLY)),
            tail: Cursor::default(),
        }
    }
}
impl Read for CheckedBody {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.source.limit() > 0 {
            let count = self.source.read(buf)?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.digest.as_mut().unwrap().update(&buf[..count]);
            return Ok(count);
        }
        if let Some(ctx) = self.digest.take() {
            let mut checksum = String::with_capacity(40);
            for b in ctx.finish().as_ref() {
                use std::fmt::Write;
                write!(checksum, "{b:02x}").unwrap();
            }
            self.tail = Cursor::new(checksum.into_bytes());
        }
        self.tail.read(buf)
    }
}

fn invalid() -> &'static str {
    tr!(
        "Invalid Backblaze B2 response",
        "Некорректный ответ Backblaze B2"
    )
}

#[derive(Clone, Copy)]
enum Host {
    Api,
    Upload,
    Download,
}

fn destination(value: &Value, role: Host) -> Result<Url> {
    let url = Url::parse(value.as_str().context(invalid())?).context(invalid())?;
    let host = url.host_str().context(invalid())?;
    let (label, suffix) = host.split_once('.').context(invalid())?;
    let trusted = match role {
        Host::Api => suffix == "backblazeb2.com" && label.starts_with("api"),
        Host::Download => suffix == "backblazeb2.com" && label.starts_with('f'),
        Host::Upload => {
            matches!(suffix, "backblazeb2.com" | "backblaze.com") && label.starts_with("pod-")
        }
    };
    let path = match role {
        Host::Upload => url.path().starts_with("/b2api/") && url.path().contains("/b2_upload_file"),
        _ => url.path() == "/" && url.query().is_none(),
    };
    ensure!(
        trusted
            && path
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.fragment().is_none(),
        invalid()
    );
    Ok(url)
}

fn token(record: &Value) -> Result<HeaderValue> {
    let raw = record["authorizationToken"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .context(invalid())?;
    let mut value = HeaderValue::from_str(raw).context(invalid())?;
    value.set_sensitive(true);
    Ok(value)
}

fn authorization(client: &Client, p: &Profile) -> Result<RequestBuilder> {
    let id = p.field("ApplicationKeyId");
    ensure!(
        !Service::BackblazeB2.missing_access(p) && id.bytes().all(|c| c.is_ascii_alphanumeric()),
        tr!(
            "Enter the B2 application key and ID",
            "Укажите ключ B2 и его ID"
        )
    );
    Ok(client
        .get(Service::BackblazeB2.endpoint())
        .basic_auth(id, Some(p.field("AccessToken"))))
}

fn allowed_bucket<'a>(allowed: &'a Value, name: &str, key: &str) -> Result<Option<&'a str>> {
    let denied = tr!(
        "Check B2 write permission, bucket and key prefix",
        "Проверьте права на запись в B2, бакет и префикс ключа"
    );
    ensure!(
        allowed["capabilities"]
            .as_array()
            .is_some_and(|caps| caps.iter().any(|c| c == "writeFiles"))
            && key.starts_with(allowed["namePrefix"].as_str().unwrap_or_default()),
        denied
    );
    match &allowed["buckets"] {
        Value::Null => Ok(None),
        Value::Array(list) if list.is_empty() => Ok(None),
        Value::Array(list) => {
            let item = list
                .iter()
                .find(|row| row["name"] == name)
                .context(denied)?;
            Ok(Some(id(item["id"].as_str().context(invalid())?)?))
        }
        _ => anyhow::bail!(invalid()),
    }
}

fn upload_request(
    client: &Client,
    route: &Value,
    bucket_id: &str,
    key: &str,
    file: Content,
) -> Result<RequestBuilder> {
    ensure!(route["bucketId"] == bucket_id, invalid());
    let upload = destination(&route["uploadUrl"], Host::Upload)?;
    let mut encoded = String::with_capacity(key.len());
    for c in key.bytes() {
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~' | b'/') {
            encoded.push(c as char);
        } else {
            use std::fmt::Write;
            write!(encoded, "%{c:02X}").unwrap();
        }
    }
    let size = file.len + 40;
    Ok(client
        .post(upload)
        .header(AUTHORIZATION, token(route)?)
        .header(CONTENT_TYPE, file.mime)
        .header("X-Bz-File-Name", encoded)
        .header("X-Bz-Content-Sha1", "hex_digits_at_end")
        .body(Body::sized(CheckedBody::new(file), size)))
}

pub(super) fn send(client: &Client, p: &Profile, file: Content) -> Result<Uploaded> {
    ensure!(
        file.len <= 5_000_000_000,
        tr!(
            "B2 supports files up to 5 GB in one upload",
            "Для одной загрузки B2 выберите файл до 5 ГБ"
        )
    );
    let name = bucket(p)?;
    let key = blobs::object(p, &file.name)?;
    let auth = json_reply(authorization(client, p)?)
        .context(tr!("Check the B2 key and ID", "Проверьте ключ B2 и его ID"))?;
    let api = &auth["apiInfo"]["storageApi"];
    let server = destination(&api["apiUrl"], Host::Api)?;
    let download = destination(&api["downloadUrl"], Host::Download)?;
    let url = blobs::link(p, blobs::append(download, &format!("file/{name}")), &key)?;
    let auth_token = token(&auth)?;
    let listing;
    let bucket_id = if let Some(value) = allowed_bucket(&api["allowed"], name, &key)? {
        value
    } else {
        let account = auth["accountId"].as_str().context(invalid())?;
        listing = json_reply(
            client
                .post(server.join("/b2api/v4/b2_list_buckets")?)
                .header(AUTHORIZATION, auth_token.clone())
                .json(&json!({"accountId":account,"bucketName":name})),
        )
        .context(tr!(
            "Check B2 bucket listing rights",
            "Проверьте права на список бакетов B2"
        ))?;
        let row = listing["buckets"]
            .as_array()
            .and_then(|list| list.iter().find(|row| row["bucketName"] == name))
            .context(tr!("B2 bucket not found", "Бакет B2 не найден"))?;
        id(row["bucketId"].as_str().context(invalid())?)?
    };
    let route = json_reply(
        client
            .get(server.join("/b2api/v4/b2_get_upload_url")?)
            .header(AUTHORIZATION, auth_token)
            .query(&[("bucketId", bucket_id)]),
    )
    .context(tr!(
        "Could not get a B2 upload URL",
        "Не удалось получить адрес загрузки B2"
    ))?;
    let record = json_reply(upload_request(client, &route, bucket_id, &key, file)?)
        .context(tr!("B2 upload failed", "Не удалось отправить в B2"))?;
    ensure!(
        record["fileName"] == key
            && record["bucketId"] == bucket_id
            && record["action"] == "upload",
        invalid()
    );
    Ok(Uploaded {
        url,
        related: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bucket_prefix_and_capability_are_required() {
        let mut allowed = json!({"capabilities":["writeFiles"],"buckets":[{"id":"one","name":"studio"},{"id":"two","name":"photos"}],"namePrefix":"shots/"});
        assert_eq!(
            allowed_bucket(&allowed, "photos", "shots/img.png").unwrap(),
            Some("two")
        );
        assert!(allowed_bucket(&allowed, "secret", "shots/img.png").is_err());
        assert!(allowed_bucket(&allowed, "photos", "img.png").is_err());
        allowed["buckets"] = Value::Null;
        assert_eq!(
            allowed_bucket(&allowed, "photos", "shots/img.png").unwrap(),
            None
        );
        allowed["capabilities"] = json!(["listFiles"]);
        assert!(allowed_bucket(&allowed, "photos", "shots/img.png").is_err());
    }
    #[test]
    fn rejects_api_and_upload_urls_outside_b2() {
        for value in [
            "https://api001.backblazeb2.com.evil.example",
            "http://api001.backblazeb2.com",
            "https://api001.backblazeb2.com:8443",
            "https://secret@api001.backblazeb2.com",
            "https://api.example.backblazeb2.com",
            "https://mybucket.s3.us-east-005.backblazeb2.com",
        ] {
            assert!(destination(&json!(value), Host::Api).is_err());
        }
        assert!(destination(&json!("https://api001.backblazeb2.com"), Host::Api).is_ok());
        assert!(destination(&json!("https://f001.backblazeb2.com"), Host::Download).is_ok());
        assert!(
            destination(
                &json!("https://pod-101.example.org/b2api/v4/b2_upload_file"),
                Host::Upload
            )
            .is_err()
        );
    }
    #[test]
    fn b2_upload_uses_short_lived_token_and_streams_sha1_trailer() {
        let p = Profile(
            json!({"ApplicationKeyId":"keyid","AccessToken":"appkey","Domain":"cdn.example.org"}),
        );
        let client = Client::new();
        let auth = authorization(&client, &p).unwrap().build().unwrap();
        assert_eq!(auth.url().host_str(), Some("api.backblazeb2.com"));
        assert!(
            auth.headers()[AUTHORIZATION]
                .to_str()
                .unwrap()
                .starts_with("Basic ")
        );
        let route = json!({"bucketId":"photos","uploadUrl":"https://pod-000-1005-03.backblaze.com/b2api/v4/b2_upload_file?bucket=photos","authorizationToken":"upload-only"});
        let file = Content::new(Source::Text("abc", Some("ф #.txt"))).unwrap();
        let mut request = upload_request(&client, &route, "photos", "shots/ф #.txt", file)
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(request.headers()[AUTHORIZATION], "upload-only");
        assert!(request.headers()[AUTHORIZATION].is_sensitive());
        assert_eq!(
            request.headers()["X-Bz-File-Name"],
            "shots/%D1%84%20%23.txt"
        );
        assert_eq!(request.headers()["X-Bz-Content-Sha1"], "hex_digits_at_end");
        let body = request.body_mut().as_mut().unwrap();
        assert!(body.as_bytes().is_none());
        assert_eq!(
            body.buffer().unwrap(),
            b"abca9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }
    #[test]
    fn truncated_source_never_produces_a_valid_checksum() {
        let mut file = Content::new(Source::Text("abc", None)).unwrap();
        file.len = 7;
        let mut body = CheckedBody::new(file);
        let mut data = Vec::new();
        assert_eq!(
            body.read_to_end(&mut data).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(data, b"abc");
    }
}
