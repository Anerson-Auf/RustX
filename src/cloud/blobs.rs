use super::*;

fn field<'a>(raw: &'a Value, key: &str) -> &'a str {
    raw[key]
        .as_str()
        .filter(|s| !s.starts_with("$DPAPIEncrypted$"))
        .unwrap_or("")
        .trim()
}

pub(super) fn configured(raw: &Value, service: Service) -> bool {
    match service {
        Service::BackblazeB2 => !field(raw, "B2BucketName").is_empty(),
        Service::AzureStorage => {
            !field(raw, "AzureStorageAccountName").is_empty()
                && !field(raw, "AzureStorageContainer").is_empty()
        }
        _ => false,
    }
}

pub(super) fn account(service: Service, raw: &Value) -> Option<Profile> {
    if !configured(raw, service) {
        return None;
    }
    let read = |k| field(raw, k);
    let mut profile = match service {
        Service::BackblazeB2 => json!({
            "ApplicationKeyId":read("B2ApplicationKeyId"),"AccessToken":read("B2ApplicationKey"),
            "Bucket":read("B2BucketName"),"ObjectPrefix":read("B2UploadPath"),
            "Domain":if raw["B2UseCustomUrl"]==true {read("B2CustomUrl")}else{""}
        }),
        Service::AzureStorage => json!({
            "AccountName":read("AzureStorageAccountName"),"AccessToken":read("AzureStorageAccountAccessKey"),
            "Container":read("AzureStorageContainer"),"Environment":read("AzureStorageEnvironment"),
            "Domain":read("AzureStorageCustomDomain"),"ObjectPrefix":read("AzureStorageUploadPath"),"CacheControl":read("AzureStorageCacheControl")
        }),
        _ => return None,
    };
    profile["RustXService"] = service.name().into();
    profile["Name"] = service.name().into();
    Some(Profile(profile))
}

pub(super) fn object(p: &Profile, name: &str) -> Result<String> {
    // Bound the expansion of %host even while a profile is still being edited.
    ensure!(
        p.field("Bucket").len() <= 50
            && p.field("ObjectPrefix").len() <= 1024
            && p.field("Domain").len() <= 8192
            && name.len() <= 1024,
        tr!(
            "Check the object name and link root",
            "Проверьте имя объекта и адрес для ссылок"
        )
    );
    if !p.field("Domain").is_empty() {
        files::https_root(p.field("Domain"))?;
    }
    ensure!(
        !name.contains('/'),
        tr!("Invalid file name", "Неверное имя файла")
    );
    let prefix = crate::storage::expand(
        p.field("ObjectPrefix"),
        p.field("Bucket"),
        &chrono::Local::now(),
    );
    let prefix = prefix.trim_matches('/');
    let path = if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    };
    files::check_name(&path)?;
    Ok(path)
}

pub(super) fn append(mut base: Url, key: &str) -> Url {
    base.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(key.split('/'));
    base
}

pub(super) fn link(p: &Profile, origin: Url, key: &str) -> Result<String> {
    let base = if p.field("Domain").is_empty() {
        origin
    } else {
        files::https_root(p.field("Domain"))?
    };
    let url = append(base, key);
    ensure!(
        url.as_str().len() <= 8192,
        tr!("Link is too long", "Слишком длинная ссылка")
    );
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sharex_blob_profiles_keep_paths_and_no_protected_credentials() {
        let raw = json!({"B2ApplicationKeyId":"demo-id","B2ApplicationKey":"$DPAPIEncrypted$unavailable","B2BucketName":"images","B2UploadPath":"test","B2UseCustomUrl":true,"B2CustomUrl":"https://assets.example.org/p",
            "AzureStorageAccountName":"studioimages","AzureStorageContainer":"shots","AzureStorageAccountAccessKey":"$DPAPIEncrypted$unavailable","AzureStorageUploadPath":"screens","AzureStorageCacheControl":"max-age=300"});
        assert!(Service::config(&raw));
        let accounts = Service::accounts(&raw).collect::<Vec<_>>();
        assert_eq!(accounts.len(), 2);
        for p in accounts {
            let service = Service::of(&p).unwrap();
            assert!(service.missing_access(&p));
            assert!(!p.json().contains("DPAPI"));
            let sample = service.sample_link(&p).unwrap();
            if service == Service::BackblazeB2 {
                assert_eq!(sample, "https://assets.example.org/p/test/sample.png");
                assert!(!service.template(&p).json().contains("demo-id"));
            } else {
                assert_eq!(
                    sample,
                    "https://studioimages.blob.core.windows.net/shots/screens/sample.png"
                );
                assert_eq!(p.field("CacheControl"), "max-age=300");
            }
        }
        let blank = json!({"B2UploadPath":"ShareX/%y/%mo","AzureStorageEnvironment":"blob.core.windows.net"});
        assert!(!Service::config(&blank));
        assert_eq!(Service::accounts(&blank).count(), 0);
    }
    #[test]
    fn rejects_signed_return_links_and_unsafe_object_names() {
        let mut p =
            Profile(json!({"Bucket":"archive","Domain":"https://cdn.example.org?token=hidden"}));
        assert!(object(&p, "foo").is_err());
        p.0["Domain"] = "".into();
        for key in ["../secret", "..", "x/y", "test\r\n"] {
            assert!(object(&p, key).is_err());
        }
        p.0["ObjectPrefix"] = "foo/../secret".into();
        assert!(object(&p, "ok.txt").is_err());
        p.0["ObjectPrefix"] = "%host".repeat(256).into();
        assert!(object(&p, "ok.txt").is_err());
    }
}
