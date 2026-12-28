use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::header::{AUTHORIZATION, HeaderValue, IF_NONE_MATCH};
use ring::hmac;

const VERSION: &str = "2023-11-03";
pub(super) fn base(p: &Profile) -> Result<Url> {
    let account = p.field("AccountName");
    let valid = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    ensure!(
        (3..=24).contains(&account.len()) && account.bytes().all(valid),
        tr!(
            "Check the Azure storage account name",
            "Проверьте имя аккаунта Azure Storage"
        )
    );
    let name = p.field("Container");
    ensure!(
        name == "$root"
            || name == "$web"
            || (3..=63).contains(&name.len())
                && !name.starts_with('-')
                && !name.ends_with('-')
                && !name.contains("--")
                && name.bytes().all(|c| valid(c) || c == b'-'),
        tr!(
            "Check the Azure container name",
            "Проверьте имя контейнера Azure"
        )
    );
    let suffix = match p.field("Environment") {
        "" => "blob.core.windows.net",
        s @ ("blob.core.windows.net"
        | "blob.core.usgovcloudapi.net"
        | "blob.core.chinacloudapi.cn") => s,
        _ => anyhow::bail!(tr!(
            "Use an Azure public, US Government or China Blob endpoint",
            "Укажите адрес Azure Blob для общего облака, US Government или Китая"
        )),
    };
    let cache = p.field("CacheControl");
    ensure!(
        cache.len() <= 1024 && cache.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
        tr!("Check Cache-Control", "Проверьте Cache-Control")
    );
    Ok(Url::parse(&format!("https://{account}.{suffix}/{name}"))?)
}

fn request(
    client: &Client,
    p: &Profile,
    file: Content,
    date: &str,
) -> Result<(RequestBuilder, String)> {
    ensure!(
        file.len <= 5000 * 1024 * 1024_u64,
        tr!(
            "Choose a file up to 5,000 MiB for Azure",
            "Выберите файл до 5000 МиБ для Azure"
        )
    );
    let origin = base(p)?;
    let key = blobs::object(p, &file.name)?;
    let target = blobs::append(origin.clone(), &key);
    let link = blobs::link(p, origin, &key)?;
    let secret = STANDARD
        .decode(p.field("AccessToken"))
        .ok()
        .filter(|v| v.len() == 64)
        .context(tr!(
            "Enter a valid Azure account key",
            "Укажите действительный ключ аккаунта Azure"
        ))?;
    let account = p.field("AccountName");
    let mut headers = vec![
        ("x-ms-blob-type", "BlockBlob"),
        ("x-ms-date", date),
        ("x-ms-version", VERSION),
    ];
    let cache = p
        .field("CacheControl")
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !cache.is_empty() {
        headers.insert(0, ("x-ms-blob-cache-control", &cache));
    }
    let length = if file.len == 0 {
        String::new()
    } else {
        file.len.to_string()
    };
    // Put Blob creates a new name. The signed If-None-Match also prevents overwrites.
    let mut signed = [
        "PUT", "", "", &length, "", file.mime, "", "", "", "*", "", "", "",
    ]
    .join("\n");
    let mut builder = client
        .put(target.clone())
        .header(CONTENT_TYPE, file.mime)
        .header(IF_NONE_MATCH, "*");
    for (name, value) in headers {
        builder = builder.header(name, value);
        signed.push_str(&format!("{name}:{value}\n"));
    }
    signed.push_str(&format!("/{account}{}", target.path()));
    let signature = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &secret),
        signed.as_bytes(),
    );
    let mut auth = HeaderValue::from_str(&format!(
        "SharedKey {account}:{}",
        STANDARD.encode(signature.as_ref())
    ))?;
    auth.set_sensitive(true);
    Ok((
        builder
            .header(AUTHORIZATION, auth)
            .body(Body::sized(file.reader, file.len)),
        link,
    ))
}

pub(super) fn send(client: &Client, p: &Profile, file: Content) -> Result<Uploaded> {
    let date = chrono::Utc::now()
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();
    let (builder, url) = request(client, p, file, &date)?;
    let response = builder.send().map_err(|e| e.without_url())?;
    ensure!(
        response.status() != reqwest::StatusCode::PRECONDITION_FAILED,
        tr!(
            "That blob exists. Choose a new name.",
            "Объект уже существует. Выберите другое имя."
        )
    );
    ensure!(
        response.status() == reqwest::StatusCode::CREATED,
        tr_format!(
            "Azure upload failed (HTTP {})",
            "Ошибка загрузки Azure (HTTP {})",
            response.status()
        )
    );
    Ok(Uploaded {
        url,
        related: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> Profile {
        Profile(
            json!({"RustXService":"AzureStorage","AccountName":"studio","Container":"shots","ObjectPrefix":"archive","AccessToken":STANDARD.encode((0..64u8).collect::<Vec<_>>()),"CacheControl":"max-age=300","Domain":"https://cdn.example.org/public"}),
        )
    }
    #[test]
    fn signs_encoded_resource_with_create_only_condition() {
        let file = Content::new(Source::Text("abc", Some("c# file.txt"))).unwrap();
        let p = profile();
        let (builder, url) =
            request(&Client::new(), &p, file, "Wed, 01 Jan 2025 00:00:00 GMT").unwrap();
        let req = builder.build().unwrap();
        assert_eq!(
            req.url().as_str(),
            "https://studio.blob.core.windows.net/shots/archive/c%23%20file.txt"
        );
        assert_eq!(
            url,
            "https://cdn.example.org/public/archive/c%23%20file.txt"
        );
        assert_eq!(req.headers()[IF_NONE_MATCH], "*");
        assert!(req.headers()[AUTHORIZATION].is_sensitive());
        assert_eq!(
            req.headers()[AUTHORIZATION],
            "SharedKey studio:MhHMW7kpJqZDa6kaP0yU6PLkcPnbO5yuazg15BKixTg="
        );
        assert!(req.body().unwrap().as_bytes().is_none());
    }
    #[test]
    fn credentials_are_not_sent_to_custom_endpoints() {
        for (field, bad) in [
            ("AccountName", "user@bad"),
            ("Container", "bad/name"),
            ("Environment", "blob.core.windows.net.other.org"),
            ("CacheControl", "ok\r\nX-Bad: value"),
        ] {
            let mut p = profile();
            p.0[field] = bad.into();
            assert!(base(&p).is_err());
        }
        let mut p = profile();
        p.0["AccessToken"] = "not-a-key".into();
        assert!(
            request(
                &Client::new(),
                &p,
                Content::new(Source::Text("txt", None)).unwrap(),
                ""
            )
            .is_err()
        );
    }
}
