use crate::{config::Profile, storage::Storage};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

pub(crate) fn kind(p: &Profile) -> Option<Storage> {
    Storage::from(p)
        .ok()
        .flatten()
        .filter(|s| *s != Storage::SharedFolder)
}

pub(crate) fn template(store: Storage, p: &Profile) -> Profile {
    let mut profile = json!({});
    let keys: &[&str] = if store == Storage::S3 {
        &[
            "Endpoint",
            "Bucket",
            "ObjectPrefix",
            "Region",
            "StorageClass",
            "UsePathStyle",
            "SignedPayload",
            "RemoveExtensionImage",
            "RemoveExtensionVideo",
            "RemoveExtensionText",
            "UseCustomCNAME",
            "CustomDomain",
        ]
    } else {
        &[
            "Host",
            "Port",
            "Protocol",
            "FTPSEncryption",
            "IsActive",
            "SubFolderPath",
            "BrowserProtocol",
            "HttpHomePath",
            "HttpHomePathAutoAddSubFolderPath",
            "HttpHomePathNoExtension",
        ]
    };
    for &key in keys {
        match &p.0[key] {
            Value::String(s) if matches!(key, "HttpHomePath" | "CustomDomain" | "Endpoint") => {
                let base = s.split(['?', '#']).next().unwrap_or_default();
                if !base.contains('@') {
                    profile[key] = base.into();
                }
            }
            Value::String(_) | Value::Bool(_) | Value::Number(_) => profile[key] = p.0[key].clone(),
            _ => (),
        }
    }
    Profile(profile)
}

pub(crate) fn check(store: Storage, p: &Profile) -> Result<()> {
    p.validate()?;
    ensure!(
        kind(p) == Some(store),
        tr!("Check the storage type", "Проверьте тип хранилища")
    );
    let user = if store == Storage::S3 {
        "AccessKeyID"
    } else {
        "Username"
    };
    ensure!(
        !p.field(user).contains(':'),
        tr!(
            "Remove the colon from the login or access key",
            "Уберите двоеточие из логина или ключа доступа"
        )
    );
    store.check_profile(p)
}

pub(crate) fn warning(store: Storage, p: &Profile) -> Option<&'static str> {
    match store {
        Storage::Sftp if p.field("HostKeySHA256").is_empty() => {
            Some(tr!("Verify the SSH fingerprint", "Проверьте SSH-отпечаток"))
        }
        Storage::Ftp if p.0["AllowPlainFTP"] != true => {
            Some(tr!("Plain FTP disabled", "Обычный FTP отключён"))
        }
        Storage::S3
            if p.field("SecretAccessKey").is_empty() || p.field("AccessKeyID").is_empty() =>
        {
            Some(tr!("Enter both access keys", "Введите оба ключа"))
        }
        Storage::S3 => None,
        _ if p.field("Username").is_empty() || p.field("Password").is_empty() => {
            Some(tr!("Enter credentials", "Нужны логин и пароль"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ftp_template_only_contains_routing_options() {
        let p = Profile(
            json!({"Host":"ftp.example.org","Protocol":"FTP","Port":21,"Username":"secret","Password":"secret","AllowPlainFTP":true,"HostKeySHA256":"secret","HttpHomePath":"img.example.org/view?token=secret","Code":"secret","Cookie":{"v":"secret"},"SubFolderPath":"%y/%mo"}),
        );
        check(Storage::Ftp, &p).unwrap();
        let safe = template(Storage::Ftp, &p);
        assert!(!safe.json().contains("secret"));
        assert_eq!(safe.field("HttpHomePath"), "img.example.org/view");
        assert_eq!(safe.field("SubFolderPath"), "%y/%mo");
        assert!(safe.0.get("AllowPlainFTP").is_none());
        check(Storage::Ftp, &safe).unwrap();
        assert!(warning(Storage::Ftp, &safe).is_some());
    }

    #[test]
    fn storage_checks_match_the_upload_plan_without_network_access() {
        let mut p = Profile(
            json!({"Host":"demo.example.org","Protocol":"SFTP","Username":"name","Password":"pass"}),
        );
        check(Storage::Sftp, &p).unwrap();
        assert!(warning(Storage::Sftp, &p).is_some());
        p.0["HostKeySHA256"] = "wrong".into();
        assert!(check(Storage::Sftp, &p).is_err());
        p.0["HostKeySHA256"] = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into();
        check(Storage::Sftp, &p).unwrap();
        assert_eq!(warning(Storage::Sftp, &p), None);
        p.0["SubFolderPath"] = "../secret".into();
        assert!(check(Storage::Sftp, &p).is_err());
        p.0["Protocol"] = "FTPS".into();
        p.0["SubFolderPath"] = "/%y".into();
        p.0["FTPSEncryption"] = "Implicit".into();
        check(Storage::ImplicitTls, &p).unwrap();
        assert!(check(Storage::ExplicitTls, &p).is_err());
    }

    #[test]
    fn s3_template_drops_keys_and_public_acl() {
        let mut p = Profile(
            json!({"Endpoint":"storage.example.org","Bucket":"images","UsePathStyle":true,
            "SecretAccessKey":"secret","AccessKeyID":"secret","SetPublicACL":true,"UseCustomCNAME":true,
            "CustomDomain":"https://cdn.example.org/path?key=secret","Token":"secret","StorageClass":"STANDARD"}),
        );
        check(Storage::S3, &p).unwrap();
        let safe = template(Storage::S3, &p);
        check(Storage::S3, &safe).unwrap();
        assert_eq!(safe.0["UsePathStyle"], true);
        assert!(safe.0.get("SetPublicACL").is_none());
        assert!(!safe.json().contains("secret"));
        assert!(warning(Storage::S3, &safe).is_some());
        for (key, bad) in [
            ("StorageClass", "bad"),
            ("Region", "bad region"),
            ("Endpoint", "http://example.org"),
        ] {
            let old = p.0[key].take();
            p.0[key] = bad.into();
            assert!(check(Storage::S3, &p).is_err());
            p.0[key] = old;
        }
    }
}
