use super::*;

pub(super) fn box_access(value: &Value) -> Option<&'static str> {
    ["open", "company", "collaborators"]
        .into_iter()
        .enumerate()
        .find_map(|(i, name)| {
            (value.as_u64() == Some(i as u64)
                || value
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(name) || s == i.to_string()))
            .then_some(name)
        })
}
fn box_id(id: &str) -> Result<&str> {
    ensure!(
        !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_digit()),
        tr!(
            "Check the Box folder or file ID",
            "Проверьте ID папки или файла Box"
        )
    );
    Ok(id)
}

fn box_folder(p: &Profile) -> Result<&str> {
    let id = box_id(p.field("FolderID"))?;
    if p.0["Share"] == true {
        box_access(&p.0["Access"]).context(tr!(
            "Choose who can open the Box link",
            "Выберите доступ по ссылке Box"
        ))?;
    }
    Ok(id)
}

pub(super) fn box_request(client: &Client, p: &Profile, file: Content) -> Result<RequestBuilder> {
    let folder = box_folder(p)?;
    ensure!(
        file.len <= 50_000_000,
        tr!(
            "Choose a file up to 50 MB for Box",
            "Выберите файл до 50 МБ для Box"
        )
    );
    let attributes = json!({"name":file.name,"parent":{"id":folder}});
    let part = multipart::Part::reader_with_length(file.reader, file.len)
        .file_name(file.name)
        .mime_str(file.mime)?;
    let form = multipart::Form::new()
        .text("attributes", attributes.to_string())
        .part("file", part);
    Ok(client.post(Service::Box.endpoint()).multipart(form))
}

fn box_share(client: &Client, p: &Profile, file_id: &str) -> Result<RequestBuilder> {
    let file_id = box_id(file_id)?;
    let access = box_access(&p.0["Access"]).context("Box access")?;
    Ok(client
        .put(format!(
            "https://api.box.com/2.0/files/{file_id}?fields=shared_link"
        ))
        .bearer_auth(p.field("AccessToken"))
        .json(&json!({"shared_link":{"access":access}})))
}

pub(super) fn box_link(client: &Client, p: &Profile, record: &Value) -> Result<String> {
    let error = tr!("Invalid Box response", "Некорректный ответ Box");
    let entries = record["entries"]
        .as_array()
        .filter(|v| v.len() == 1)
        .context(error)?;
    let file_id = box_id(entries[0]["id"].as_str().context(error)?)?;
    if p.0["Share"] != true {
        return Ok(format!("https://app.box.com/file/{file_id}"));
    }
    let link = json_reply(box_share(client, p, file_id)?)?;
    Ok(link["shared_link"]["url"].as_str().context(error)?.into())
}

fn bucket(p: &Profile) -> Result<&str> {
    let name = p.field("Bucket");
    let valid = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    ensure!(
        (3..=222).contains(&name.len())
            && name.split('.').all(|part| {
                (1..=63).contains(&part.len())
                    && valid(part.as_bytes()[0])
                    && valid(part.as_bytes()[part.len() - 1])
                    && part.bytes().all(|c| valid(c) || matches!(c, b'-' | b'_'))
            })
            && name.parse::<std::net::Ipv4Addr>().is_err(),
        tr!("Check the bucket name", "Проверьте имя бакета")
    );
    Ok(name)
}

fn base(p: &Profile) -> Result<Url> {
    let bucket = bucket(p)?;
    let domain = p.field("Domain").trim();
    if domain.is_empty() {
        let host = if p.0["Share"] == true {
            "storage.googleapis.com"
        } else {
            "storage.cloud.google.com"
        };
        return Ok(Url::parse(&format!("https://{host}/{bucket}"))?);
    }
    https_root(domain)
}

pub(super) fn https_root(domain: &str) -> Result<Url> {
    let error = tr!(
        "Enter an HTTPS link root without credentials, query or fragment",
        "Укажите HTTPS-адрес без логина, параметров и фрагмента"
    );
    let url = if domain.contains("://") {
        Url::parse(domain)
    } else {
        Url::parse(&format!("https://{domain}"))
    }
    .context(error)?;
    ensure!(
        url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && !domain.contains('\\')
            && !domain.chars().any(char::is_control),
        error
    );
    Ok(url)
}

pub(super) fn check_name(name: &str) -> Result<()> {
    ensure!(
        name.len() <= 1024
            && !name.contains('\\')
            && !name.chars().any(char::is_control)
            && name
                .split('/')
                .all(|segment| !matches!(segment, "" | "." | "..")),
        tr!(
            "Check the object name and prefix",
            "Проверьте имя и префикс объекта"
        )
    );
    Ok(())
}

fn object_name(p: &Profile, name: &str, mime: &str) -> Result<String> {
    ensure!(
        !name.contains('/'),
        tr!("Invalid file name", "Неверное имя файла")
    );
    let remove = match mime.split_once('/').map(|(kind, _)| kind) {
        Some("image") => p.0["RemoveExtensionImage"] == true,
        Some("text") => p.0["RemoveExtensionText"] == true,
        Some("video") => p.0["RemoveExtensionVideo"] == true,
        _ => false,
    };
    let name = if remove {
        name.rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty())
            .map_or(name, |(stem, _)| stem)
    } else {
        name
    };
    let prefix = crate::storage::expand(p.field("ObjectPrefix"), bucket(p)?, &chrono::Local::now());
    let prefix = prefix.trim_matches('/');
    let key = if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    };
    check_name(&key)?;
    Ok(key)
}

pub(super) fn gcs_request(client: &Client, p: &Profile, file: Content) -> Result<RequestBuilder> {
    base(p)?;
    let key = object_name(p, &file.name, file.mime)?;
    let mut url = Url::parse(Service::GoogleCloudStorage.endpoint())?;
    url.path_segments_mut().unwrap().push(bucket(p)?).push("o");
    url.query_pairs_mut()
        .append_pair("uploadType", "media")
        .append_pair("name", &key)
        .append_pair("fields", "bucket,name")
        .append_pair("ifGenerationMatch", "0");
    if p.0["Share"] == true {
        url.query_pairs_mut()
            .append_pair("predefinedAcl", "publicRead");
    }
    Ok(client
        .post(url)
        .header(CONTENT_TYPE, file.mime)
        .body(Body::sized(file.reader, file.len)))
}

pub(super) fn gcs_link(p: &Profile, record: &Value) -> Result<String> {
    let error = tr!(
        "Invalid Cloud Storage response",
        "Некорректный ответ Cloud Storage"
    );
    ensure!(record["bucket"] == bucket(p)?, error);
    let name = record["name"].as_str().context(error)?;
    check_name(name)?;
    let mut url = base(p)?;
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(name.split('/'));
    Ok(url.into())
}

impl Service {
    pub fn profile_url(self, p: &Profile) -> Result<Url> {
        match self {
            Self::BackblazeB2 => {
                blobs::object(p, "sample.png")?;
                b2::bucket(p)?;
            }
            Self::AzureStorage => {
                blobs::object(p, "sample.png")?;
                return azure::base(p);
            }
            Self::Box => {
                box_folder(p)?;
            }
            Self::GoogleCloudStorage => {
                base(p)?;
                object_name(p, "sample.png", "image/png")?;
            }
            _ => {}
        }
        Ok(Url::parse(self.endpoint())?)
    }

    pub fn sample_link(self, p: &Profile) -> Result<String> {
        match self {
            Self::BackblazeB2 => {
                let key = blobs::object(p, "sample.png")?;
                let bucket = b2::bucket(p)?;
                if p.field("Domain").is_empty() {
                    Ok(format!("b2://{bucket}/{key}"))
                } else {
                    blobs::link(p, Url::parse(self.endpoint())?, &key)
                }
            }
            Self::AzureStorage => blobs::link(p, azure::base(p)?, &blobs::object(p, "sample.png")?),
            Self::GoogleCloudStorage => gcs_link(
                p,
                &json!({"bucket":bucket(p)?,"name":object_name(p,"sample.png","image/png")?}),
            ),
            Self::Box => Ok(format!("https://app.box.com/folder/{}", box_folder(p)?)),
            _ => Ok(self.endpoint().into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn profile(service: Service) -> Profile {
        Profile(
            json!({"RustXService":service.name(),"FolderID":"42","AccessToken":"sample","Access":"company","Bucket":"screens.test","ObjectPrefix":"captures","Share":false}),
        )
    }
    #[test]
    fn box_attributes_precede_content_and_private_link_is_local() {
        let client = Client::new();
        let p = profile(Service::Box);
        let file = Content::new(Source::Text("sample body", Some("report 3.txt"))).unwrap();
        let mut req = Service::Box
            .request(&client, &p, file)
            .unwrap()
            .build()
            .unwrap();
        let body = std::str::from_utf8(req.body_mut().as_mut().unwrap().buffer().unwrap()).unwrap();
        let attrs = body.find("name=\"attributes\"").unwrap();
        let file = body.find("name=\"file\"").unwrap();
        assert!(attrs < file);
        assert!(body[attrs..file].contains(r#""id":"42""#));
        assert!(body[attrs..file].contains("report 3.txt"));
        assert!(body[file..].contains("sample body"));
        assert!(!body.to_ascii_lowercase().contains("authorization:"));
        let response = json!({"entries":[{"id":"245"}]});
        assert_eq!(
            box_link(&client, &p, &response).unwrap(),
            "https://app.box.com/file/245"
        );
        for bad in [
            json!({"entries":[]}),
            json!({"entries":[{"id":"../x"}]}),
            json!({"entries":[{"id":"2"},{"id":"4"}]}),
        ] {
            assert!(box_link(&client, &p, &bad).is_err());
        }
    }

    #[test]
    fn box_access_levels_are_explicit_and_never_derived_from_urls() {
        let client = Client::new();
        let mut p = profile(Service::Box);
        p.0["Share"] = true.into();
        for (access, expected) in [
            (json!("Open"), "open"),
            (json!("COMPANY"), "company"),
            (json!(2), "collaborators"),
        ] {
            p.0["Access"] = access;
            let req = box_share(&client, &p, "345").unwrap().build().unwrap();
            assert_eq!(
                req.url().as_str(),
                "https://api.box.com/2.0/files/345?fields=shared_link"
            );
            assert_eq!(req.method(), "PUT");
            assert_eq!(req.headers()["authorization"], "Bearer sample");
            let body: Value =
                serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
            assert_eq!(body["shared_link"]["access"], expected);
        }
        assert!(box_share(&client, &p, "file?fields=name").is_err());
        p.0["Access"] = "unknown".into();
        assert!(p.endpoint().is_err());
        p.0["Share"] = false.into();
        p.0["FolderID"] = "../root".into();
        assert!(p.endpoint().is_err());
        p.0["FolderID"] = "0".into();
        let mut file = Content::new(Source::Text("test", None)).unwrap();
        file.len = 50_000_001;
        assert!(box_request(&client, &p, file).is_err());
    }

    #[test]
    fn gcs_separates_upload_and_link_hosts_and_preserves_escaped_names() {
        let mut p = profile(Service::GoogleCloudStorage);
        p.0["Domain"] = "https://cdn.example.org/public/".into();
        let client = Client::new();
        for share in [true, false] {
            p.0["Share"] = share.into();
            let file = Content::new(Source::Text("text", Some("тест #3%?.txt"))).unwrap();
            let mut req = Service::GoogleCloudStorage
                .request(&client, &p, file)
                .unwrap()
                .build()
                .unwrap();
            assert_eq!(req.url().host_str(), Some("storage.googleapis.com"));
            assert_eq!(req.headers()["authorization"], "Bearer sample");
            assert_eq!(req.headers()["content-type"], "text/plain");
            let params: HashMap<_, _> = req.url().query_pairs().into_owned().collect();
            assert_eq!(params["name"], "captures/тест #3%?.txt");
            assert_eq!(params["ifGenerationMatch"], "0");
            assert_eq!(params["uploadType"], "media");
            assert_eq!(
                params.get("predefinedAcl").map(String::as_str),
                share.then_some("publicRead")
            );
            assert_eq!(req.body_mut().as_mut().unwrap().buffer().unwrap(), b"text");
            let link =
                gcs_link(&p, &json!({"name":params["name"],"bucket":"screens.test"})).unwrap();
            assert_eq!(
                link,
                "https://cdn.example.org/public/captures/%D1%82%D0%B5%D1%81%D1%82%20%233%25%3F.txt"
            );
        }
    }
    #[test]
    fn gcs_validates_buckets_domains_and_paths_before_sending() {
        let mut p = profile(Service::GoogleCloudStorage);
        for bad in [
            "",
            "a",
            "../../b",
            "bad?token",
            "..",
            "127.0.0.1",
            "BadName",
            "-invalid",
        ] {
            p.0["Bucket"] = bad.into();
            assert!(p.endpoint().is_err());
        }
        p.0["Bucket"] = "sample".into();
        for bad in [
            "http://odd.invalid",
            "https://u@bad.invalid",
            "cdn.invalid?auth=bad",
            "cdn.invalid/#id",
            "https://x.invalid\\path",
        ] {
            p.0["Domain"] = bad.into();
            assert!(p.endpoint().is_err());
        }
        p.0["Domain"] = "".into();
        assert_eq!(
            Service::GoogleCloudStorage.sample_link(&p).unwrap(),
            "https://storage.cloud.google.com/sample/captures/sample.png"
        );
        p.0["Share"] = true.into();
        assert_eq!(
            Service::GoogleCloudStorage.sample_link(&p).unwrap(),
            "https://storage.googleapis.com/sample/captures/sample.png"
        );
        for name in ["../bad", "bad//name", "../", "bad\\name", "./name"] {
            assert!(gcs_link(&p, &json!({"bucket":"sample","name":name})).is_err());
        }
        assert!(gcs_link(&p, &json!({"bucket":"other","name":"report.png"})).is_err());
        p.0["ObjectPrefix"] = "foo/../secret".into();
        assert!(p.endpoint().is_err());
    }
    #[test]
    fn gcs_extension_rules_are_independent_and_keep_the_content_type() {
        let mut p = profile(Service::GoogleCloudStorage);
        p.0["ObjectPrefix"] = "screens/%y/%mo".into();
        for (flag, mime) in [
            ("RemoveExtensionImage", "image/png"),
            ("RemoveExtensionVideo", "video/mp4"),
            ("RemoveExtensionText", "text/plain"),
        ] {
            p.0[flag] = true.into();
            let key = object_name(&p, "two.parts.ext", mime).unwrap();
            assert!(key.starts_with("screens/20") && key.ends_with("/two.parts"));
            assert!(
                object_name(&p, "two.parts.ext", "application/octet-stream")
                    .unwrap()
                    .ends_with(".ext")
            );
            p.0[flag] = false.into();
            assert!(
                object_name(&p, "two.parts.ext", mime)
                    .unwrap()
                    .ends_with(".ext")
            );
        }
    }
}
