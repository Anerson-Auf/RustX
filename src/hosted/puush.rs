use super::*;

fn request(client: &Client, p: &Profile, file: Content) -> Result<RequestBuilder> {
    let host = PublicHost::Puush;
    let endpoint = host.endpoint(p)?;
    let key = secret(p, "APIKey")?.trim();
    ensure!(
        !host.needs_key(p) && key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic()),
        tr!("Check the puush API key", "Проверьте API-ключ puush")
    );
    ensure!(
        file.len <= 250 << 20,
        tr!(
            "puush accepts files up to 250 MB, depending on the account",
            "puush принимает файлы до 250 МБ в зависимости от аккаунта"
        )
    );
    let form = multipart::Form::new()
        .text("k", key.to_owned())
        .text("z", "RustX")
        .part("f", part(file)?);
    Ok(client.post(endpoint).multipart(form))
}

fn parse(p: &Profile, text: &str) -> Result<String> {
    let mut fields = text.trim().split(',');
    let status = fields
        .next()
        .and_then(|v| v.parse::<i32>().ok())
        .context(bad_reply())?;
    match status {
        -1 => anyhow::bail!(tr!("Check the puush API key", "Проверьте API-ключ puush")),
        -4 => anyhow::bail!(tr!("No space left in puush", "Недостаточно места в puush")),
        n if n < 0 => anyhow::bail!(tr!("puush rejected the file", "puush отклонил файл")),
        _ => (),
    }
    crate::upload::after_upload(|| {
        // Older replies use http://puu.sh. Only return the HTTPS counterpart.
        let raw = fields.next().context(bad_reply())?;
        let path = raw
            .strip_prefix("https://puu.sh/")
            .or_else(|| raw.strip_prefix("http://puu.sh/"))
            .context(bad_reply())?;
        ensure!(
            (1..=2048).contains(&path.len())
                && path.split('/').all(|segment| !segment.is_empty()
                    && !segment.starts_with('.')
                    && segment
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')))
                && !path.contains(secret(p, "APIKey")?.trim()),
            bad_reply()
        );
        Ok(format!("https://puu.sh/{path}"))
    })
}

pub(super) fn send(client: &Client, p: &Profile, file: Content) -> Result<Uploaded> {
    let reply = response(request(client, p, file)?)?;
    let mut bytes = vec![];
    reply.take(8193).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, bad_reply());
    let url = parse(p, std::str::from_utf8(&bytes).context(bad_reply())?)?;
    Ok(Uploaded {
        url,
        related: Related::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_accounts_use_a_fixed_https_api_and_stream_the_body() {
        let host = PublicHost::Puush;
        let mut p = host.profile(&json!({"PuushAPIKey":"demo-key"}));
        assert_eq!(p.field("APIKey"), "demo-key");
        assert!(!host.needs_key(&p));
        assert!(!host.template(&p).json().contains("demo-key"));
        assert!(host.needs_key(&host.profile(&json!({"PuushAPIKey":"$DPAPIEncrypted$secret"}))));
        let client = Client::new();
        let file = || Content::new(Source::Text("sample", None)).unwrap();
        let req = request(&client, &p, file()).unwrap().build().unwrap();
        assert_eq!(req.url().as_str(), "https://puush.me/api/up");
        assert!(req.body().unwrap().as_bytes().is_none());
        p.0["Anonymous"] = true.into();
        assert!(request(&client, &p, file()).is_err());
        p.0["Anonymous"] = false.into();
        p.0["Server"] = "https://example.invalid".into();
        assert!(request(&client, &p, file()).is_err());
    }

    #[test]
    fn puush_only_returns_recognized_https_links() {
        let p = PublicHost::Puush.profile(&json!({"PuushAPIKey":"demo-key"}));
        let url = "https://puu.sh/aBcD/clip.png";
        assert!(
            parse(&p, "0,")
                .unwrap_err()
                .is::<crate::upload::MissingLink>()
        );
        assert!(
            !parse(&p, "-1")
                .unwrap_err()
                .is::<crate::upload::MissingLink>()
        );
        assert_eq!(parse(&p, &format!("0,{url},53,764\r\n")).unwrap(), url);
        assert_eq!(parse(&p, "1,http://puu.sh/aBcD/clip.png").unwrap(), url);
        for bad in [
            "-1",
            "-4",
            "-3,https://puu.sh/ABC",
            "0,https://puu.sh.evil.invalid/demo",
            "0,https://puu.sh/a/../b",
            "0,https://puu.sh/demo-key",
            "0,https://puu.sh/a?key=1",
            "0,https://puu.sh/@name",
            "0,https://puu.sh/",
            "fail,https://puu.sh/a",
        ] {
            assert!(parse(&p, bad).is_err());
        }
    }
}
