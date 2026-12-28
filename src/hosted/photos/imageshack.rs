use super::*;

fn request(client: &Client, p: &Profile, file: Content, endpoint: Url) -> Result<RequestBuilder> {
    let form = multipart::Form::new()
        .text("api_key", secret(p, "APIKey")?.trim().to_owned())
        .text("auth_token", secret(p, "AuthToken")?.trim().to_owned())
        .text("public", if p.0["Public"] == true { "y" } else { "n" })
        .part("file", part(file)?);
    Ok(client.post(endpoint).multipart(form))
}

fn number(value: &Value) -> Result<u32> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| value.as_str()?.parse().ok())
        .context(bad_reply())
}

fn parse(p: &Profile, reply: &Value) -> Result<Uploaded> {
    ensure!(reply["success"] == true, bad_reply());
    crate::upload::after_upload(|| links(p, reply))
}

fn links(p: &Profile, reply: &Value) -> Result<Uploaded> {
    let image = &reply["result"]["images"][0];
    let server = number(&image["server"])?;
    let bucket = number(&image["bucket"])?;
    let file = image["filename"].as_str().context(bad_reply())?;
    ensure!(
        (1..=256).contains(&file.len())
            && !file.starts_with('.')
            && file
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')),
        bad_reply()
    );
    let url = format!("https://imagizer.imageshack.com/a/img{server}/{bucket}/{file}");
    let w = p.0["ThumbnailWidth"].as_u64().unwrap_or(256);
    let h = p.0["ThumbnailHeight"].as_u64().unwrap_or(0);
    let thumbnail = (w > 0 || h > 0)
        .then(|| format!("https://imagizer.imageshack.us/v2/{w}x{h}q90/{server}/{file}"));
    Ok(Uploaded {
        url,
        related: Related {
            thumbnail,
            ..Related::default()
        },
    })
}

pub(super) fn send(client: &Client, p: &Profile, file: Content, endpoint: Url) -> Result<Uploaded> {
    let reply = json_response(request(client, p, file, endpoint)?)?;
    parse(p, &reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn success_without_an_image_is_unconfirmed() {
        let profile = PublicHost::ImageShack.profile(&Value::Null);
        for accepted in [true, false] {
            let error = parse(
                &profile,
                &json!({"success":accepted,"result":{"images":[]}}),
            )
            .err()
            .unwrap();
            assert_eq!(error.is::<crate::upload::MissingLink>(), accepted);
        }
    }
    #[test]
    fn imageshack_origin_and_thumbnail_come_from_validated_fields() {
        let host = PublicHost::ImageShack;
        let mut p = host.profile(
            &json!({"ImageShackSettings":{"Auth_token":"test-user-token","ThumbnailHeight":128}}),
        );
        p.0["APIKey"] = "test-developer".into();
        let mut file = Content::new(Source::Text("sample", Some("test.jpg"))).unwrap();
        file.mime = "image/jpeg";
        let req = request(&Client::new(), &p, file, host.endpoint(&p).unwrap())
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.url().as_str(), "https://api.imageshack.com/v2/images");
        assert!(req.body().unwrap().as_bytes().is_none());
        let reply = json!({"success":true,"result":{"images":[{
            "server":924,"bucket":"7","filename":"abc_42.png","direct_link":"https://other.invalid/private"
        }]}});
        let answer = parse(&p, &reply).unwrap();
        assert_eq!(
            answer.url,
            "https://imagizer.imageshack.com/a/img924/7/abc_42.png"
        );
        assert_eq!(
            answer.related.thumbnail.as_deref(),
            Some("https://imagizer.imageshack.us/v2/256x128q90/924/abc_42.png")
        );
        for bad in ["?key=abc", "../abc", ".", "pic#tag", "a%2fb"] {
            let mut item = reply.clone();
            item["result"]["images"][0]["filename"] = bad.into();
            assert!(parse(&p, &item).is_err());
        }
        p.0["ThumbnailHeight"] = 4097.into();
        assert!(host.endpoint(&p).is_err());
    }
}
