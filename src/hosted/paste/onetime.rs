use super::*;

pub(super) const MAX_CHARS: usize = 10_000;

pub(super) fn size_error() -> &'static str {
    tr!(
        "Use up to 10,000 characters of UTF-8 text for Onetime Secret",
        "Для Onetime Secret выберите текст UTF-8 до 10 000 символов"
    )
}

impl PasteHost {
    pub fn contains_private_link(text: &str) -> bool {
        use std::sync::LazyLock;
        static URL: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r#"(?i-u:https?)://[^\s<>"'`{}|\[\](),;]+"#).unwrap()
        });
        text.contains("://")
            && URL.find_iter(text).any(|hit| {
                let raw = hit
                    .as_str()
                    .trim_end_matches(['.', '!', '?', ':', '*', '_', '~', '»', '”', '。']);
                raw.len() <= 8192 && Self::private_link(raw)
            })
    }

    pub fn private_link(raw: &str) -> bool {
        Url::parse(raw.trim()).is_ok_and(|url| {
            privatebin::recipient(&url)
                || url.host_str().is_some_and(|host| {
                    let name = host.trim_end_matches('.');
                    name == "onetimesecret.com"
                        || name.ends_with(".onetimesecret.com")
                        || (matches!(name, "paste.ee" | "pastee.dev")
                            && url.path().starts_with("/p/")
                            && url.fragment().is_some_and(|key| !key.is_empty()))
                })
        })
    }
}

pub(super) fn authenticated(p: &Profile) -> bool {
    p.0["RequireUser"] == true || present(&p.0["Username"]) || present(&p.0["APIKey"])
}

pub(super) fn endpoint(p: &Profile) -> Result<Url> {
    let host = match p.field("Region") {
        "auto" => "onetimesecret.com".to_owned(),
        region @ ("ca" | "eu" | "nz" | "uk" | "us") => format!("{region}.onetimesecret.com"),
        _ => anyhow::bail!(tr!("Choose a region", "Выберите регион")),
    };
    web(&format!("https://{host}/api/v2/secret/conceal"))
}

fn ttl(p: &Profile) -> Result<u32> {
    Ok(match p.field("Expiration") {
        "M10" => 600,
        "H1" => 3600,
        "D1" => 86400,
        _ => anyhow::bail!(tr!("Choose an expiry", "Выберите срок хранения")),
    })
}

pub(super) fn check(p: &Profile) -> Result<()> {
    ttl(p)?;
    let user = p.field("Username");
    ensure!(
        p.0["RequireUser"].is_boolean()
            && (user.is_empty()
                || (user.contains('@')
                    && !user.contains(':')
                    && !user.chars().any(|c| c.is_control() || c.is_whitespace()))),
        tr!("Check account email", "Проверьте почту аккаунта")
    );
    Ok(())
}

pub(super) fn request(request: RequestBuilder, p: &Profile, text: &str) -> Result<RequestBuilder> {
    #[derive(Serialize)]
    struct Secret<'a> {
        secret: &'a str,
        ttl: u32,
    }
    #[derive(Serialize)]
    struct Conceal<'a> {
        secret: Secret<'a>,
    }
    ensure!(text.chars().nth(MAX_CHARS).is_none(), size_error());
    let request = if authenticated(p) {
        request.basic_auth(secret(p, "Username")?, Some(secret(p, "APIKey")?))
    } else {
        request
    };
    Ok(request.json(&Conceal {
        secret: Secret {
            secret: text,
            ttl: ttl(p)?,
        },
    }))
}

pub(super) fn result(p: &Profile, data: &[u8]) -> Result<Url> {
    let reply: Value = serde_json::from_slice(data).map_err(|_| anyhow::anyhow!(bad_reply()))?;
    let record = &reply["record"];
    // A receipt key grants management access and must never become the recipient link.
    let id = record["secret"]["identifier"]
        .as_str()
        .filter(|s| valid_id(s))
        .context(bad_reply())?;
    ensure!(
        reply["success"] != false
            && record["receipt"]["identifier"] != id
            && record["secret"]["is_truncated"] != true
            && record["receipt"]["is_truncated"] != true,
        bad_reply()
    );
    let mut url = endpoint(p)?;
    url.set_path(&format!("/secret/{id}"));
    Ok(url)
}
