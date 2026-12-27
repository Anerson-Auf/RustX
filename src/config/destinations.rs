use serde_json::Value;

// ShareX.UploadersLib/Enums.cs uses positional values. Keep unsupported entries
// in place so adding a provider cannot change the meaning of older backups.
fn table(major: u8, key: &str) -> Option<&'static str> {
    if !(14..=22).contains(&major) {
        return None;
    }
    Some(match key {
        "ImageDestination" => match major {
            14..=16 => {
                "Imgur ImageShack Flickr Photobucket Picasa Twitter Chevereto Vgyme CustomImageUploader FileUploader"
            }
            17 => {
                "Imgur ImageShack Flickr Photobucket Twitter Chevereto Vgyme CustomImageUploader FileUploader"
            }
            _ => {
                "Imgur ImageShack Flickr Photobucket Chevereto Vgyme CustomImageUploader FileUploader"
            }
        },
        "TextDestination" => match major {
            14 | 15 => {
                "Pastebin Paste2 Slexy Paste_ee Gist Teknik Upaste Hastebin OneTimeSecret Pastie CustomTextUploader FileUploader"
            }
            16..=19 => {
                "Pastebin Paste2 Slexy Paste_ee Gist Upaste Hastebin OneTimeSecret Pastie CustomTextUploader FileUploader"
            }
            _ => {
                "Pastebin Paste2 Slexy Paste_ee Gist Upaste Hastebin OneTimeSecret Pastie PrivateBin CustomTextUploader FileUploader"
            }
        },
        "URLShortenerDestination" => match major {
            14 | 15 => {
                "BITLY ISGD VGD TINYURL TURL YOURLS AdFly QRnet Teknik VURL TwoGP Polr FirebaseDynamicLinks Kutt ZeroWidthShortener CustomURLShortener"
            }
            16 => {
                "BITLY ISGD VGD TINYURL TURL YOURLS AdFly QRnet VURL TwoGP Polr FirebaseDynamicLinks Kutt ZeroWidthShortener CustomURLShortener"
            }
            _ => {
                "BITLY ISGD VGD TINYURL TURL YOURLS QRnet VURL TwoGP Polr FirebaseDynamicLinks Kutt ZeroWidthShortener CustomURLShortener"
            }
        },
        "FileDestination" | "ImageFileDestination" | "TextFileDestination" => match major {
            14 | 15 => {
                "Dropbox FTP OneDrive GoogleDrive Puush Box Mega AmazonS3 GoogleCloudStorage AzureStorage BackblazeB2 Gfycat OwnCloud MediaFire Pushbullet SendSpace Localhostr Jira Lambda Teknik Pomf Uguu Seafile Streamable Sul Lithiio Transfersh Plik YouTube Vault_ooo SharedFolder Email CustomFileUploader"
            }
            16 | 17 => {
                "Dropbox FTP OneDrive GoogleDrive Puush Box Mega AmazonS3 GoogleCloudStorage AzureStorage BackblazeB2 OwnCloud MediaFire Pushbullet SendSpace Localhostr Jira Lambda Pomf Uguu Seafile Streamable Sul Lithiio Transfersh Plik YouTube Vault_ooo SharedFolder Email CustomFileUploader"
            }
            18 | 19 => {
                "Dropbox FTP OneDrive GoogleDrive Puush Box Mega AmazonS3 GoogleCloudStorage AzureStorage BackblazeB2 OwnCloud MediaFire Pushbullet SendSpace Localhostr Lambda Pomf Uguu Seafile Streamable Sul Lithiio Transfersh Plik YouTube Vault_ooo SharedFolder Email CustomFileUploader"
            }
            20 | 21 => {
                "Dropbox FTP OneDrive GoogleDrive Puush Box AmazonS3 GoogleCloudStorage AzureStorage BackblazeB2 OwnCloud MediaFire Pushbullet SendSpace Localhostr Lambda Pomf Uguu Seafile Streamable Sul Lithiio Transfersh Plik YouTube Vault_ooo SharedFolder Email CustomFileUploader"
            }
            _ => {
                "Dropbox FTP OneDrive GoogleDrive Puush Box Mega AmazonS3 GoogleCloudStorage AzureStorage BackblazeB2 OwnCloud Immich MediaFire Pushbullet SendSpace Localhostr Lambda ImgFish Pomf Uguu Seafile Streamable Sul Lithiio Transfersh Plik YouTube SharedFolder Email CustomFileUploader"
            }
        },
        _ => return None,
    })
}

fn normalize_task(task: &mut Value, major: u8) {
    for key in [
        "ImageDestination",
        "TextDestination",
        "FileDestination",
        "ImageFileDestination",
        "TextFileDestination",
        "URLShortenerDestination",
    ] {
        let Some(value) = task.get_mut(key) else {
            continue;
        };
        let index = match value {
            Value::String(s) if !s.trim().is_empty() && !s.bytes().all(|c| c.is_ascii_digit()) => {
                continue;
            }
            Value::String(s) => s.parse::<usize>().ok(),
            other => other.as_u64().and_then(|n| usize::try_from(n).ok()),
        };
        // Missing and invalid fields have different semantics. Only a missing
        // destination may use the default account.
        let name = index.and_then(|i| table(major, key)?.split_ascii_whitespace().nth(i));
        task[key] = Value::from(name.unwrap_or("Unavailable"));
    }
}

pub(super) fn normalize(doc: &mut Value) {
    if doc.get("RequestURL").is_some() || doc.get("RustXService").is_some() {
        return;
    }
    let major = doc["ApplicationVersion"]
        .as_str()
        .or_else(|| doc["Version"].as_str())
        .and_then(|v| v.trim_start_matches('v').split('.').next()?.parse().ok())
        .unwrap_or_default();
    if let Some(task) = doc.get_mut("DefaultTaskSettings") {
        normalize_task(task, major);
    }
    if let Some(keys) = doc.get_mut("Hotkeys").and_then(Value::as_array_mut) {
        for item in keys {
            if let Some(task) = item.get_mut("TaskSettings") {
                normalize_task(task, major);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        upload::{Source, send},
    };
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    #[test]
    fn numeric_sxcu_flags_survive_export_without_enabling_other_upload_types() {
        for (flags, expected) in [
            (json!(1), [true, false, false, false]),
            (json!("2"), [false, false, true, false]),
            (json!(4), [false, true, false, false]),
            (json!(8), [false, false, false, true]),
            (json!(11), [true, false, true, true]),
            (json!(16), [false; 4]),
            (json!(99), [false; 4]),
        ] {
            let raw = json!({"RequestURL":"https://demo.invalid","DestinationType":flags});
            let (cfg, _) = Config::default().merge(vec![raw.clone()]).unwrap();
            assert_eq!(
                [cfg.image, cfg.file, cfg.text, cfg.shortener].map(|i| i.is_some()),
                expected
            );
            let p = &cfg.profiles[0];
            assert_eq!(p.shortens_urls(), expected[3]);
            assert_eq!(p.text_attachment(), flags == 4);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("demo.sxcu");
            p.export(&path).unwrap();
            let saved: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            assert_eq!(saved, raw);
        }
    }
    #[test]
    fn region_keeps_the_video_endpoint_and_uses_it_on_loopback() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        let profiles = json!({"CustomUploadersList":[
            {"Name":"still","RequestURL":format!("{base}/still")},
            {"Name":"video","RequestURL":format!("{base}/video")},
            {"Name":"notes","RequestURL":format!("{base}/notes"),"DestinationType":"TextUploader"}
        ],"CustomImageUploaderSelected":0,"CustomFileUploaderSelected":1,"CustomTextUploaderSelected":2});
        let shortcuts = json!({"ApplicationVersion":"22.5.0","Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},
            "TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":6,"FileDestination":30,"TextDestination":10}
        }]});
        let (source, _) = Config::default().merge(vec![shortcuts, profiles]).unwrap();
        let mut cfg: Config =
            serde_json::from_slice(&serde_json::to_vec(&source).unwrap()).unwrap();
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(
            (plan.image, plan.file, plan.text),
            (Some(0), Some(1), Some(2))
        );
        assert_eq!(plan.checked_destination(&cfg, false), Some(0));
        let target = plan.checked_destination(&cfg, true).unwrap();
        let server = std::thread::spawn(move || {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            while !request.windows(9).any(|s| s == b"test-take") {
                let mut chunk = [0; 1024];
                let n = client.read(&mut chunk).unwrap();
                assert!(n > 0 && request.len() < 32 * 1024);
                request.extend_from_slice(&chunk[..n]);
            }
            assert!(request.starts_with(b"POST /video "));
            client
                .write_all(
                    b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nhttps://video.invalid/file",
                )
                .unwrap();
        });
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"test-take").unwrap();
        assert_eq!(
            send(
                &cfg.profiles[target],
                Source::File(file.path(), Some("take.mp4"))
            )
            .unwrap()
            .url,
            "https://video.invalid/file"
        );
        server.join().unwrap();
        assert!(!cfg.set_route(0, 1, Some(2)));
        assert!(cfg.set_route(0, 0, None));
        cfg.profiles.remove(1);
        cfg.remove_shortcut_profile(1);
        let changed = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(
            (changed.image, changed.file, changed.text),
            (None, None, Some(1))
        );
        assert_eq!(plan.checked_destination(&cfg, true), None);
    }

    #[test]
    fn a_partial_task_inherits_the_default_file_provider() {
        let prefs = json!({"DefaultTaskSettings":{"FileDestination":"AmazonS3"}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"F8"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":"CustomImageUploader"}}]});
        let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://first.invalid"}],
            "AmazonS3Settings":{"Bucket":"demo","Endpoint":"s3.amazonaws.com"}});
        let (cfg, _) = Config::default()
            .merge(vec![keys, prefs, accounts])
            .unwrap();
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!((plan.image, plan.file), (Some(0), Some(1)));
    }

    #[test]
    fn unknown_numbers_and_delegated_routes_never_choose_the_first_profile() {
        for (version, code) in [("", 6), ("22.5.0", -1), ("23.0.0", 6), ("22.5.0", 7)] {
            let prefs = json!({"ApplicationVersion":version,"DefaultTaskSettings":{"ImageDestination":code,"FileDestination":"CustomFileUploader"}});
            let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://first.invalid"}]});
            let (cfg, _) = Config::default().merge(vec![accounts, prefs]).unwrap();
            assert_eq!(cfg.image, None);
            assert_eq!(cfg.file, Some(0));
            assert!(cfg.strict_routes[0]);
        }
        for (version, file) in [("20.2.0", Some(1)), ("22.5.0", None)] {
            let prefs = json!({"Version":version,"DefaultTaskSettings":{"FileDestination":6}});
            let accounts = json!({"CustomUploadersList":[{"RequestURL":"https://first.invalid"}],
                "AmazonS3Settings":{"Bucket":"demo","Endpoint":"s3.amazonaws.com"}});
            let (cfg, _) = Config::default().merge(vec![prefs, accounts]).unwrap();
            assert_eq!(cfg.file, file);
        }
    }
    #[test]
    fn versioned_destinations_include_delegated_uploaders() {
        for (major, image, file, text, short) in [
            (14, 8, 32, 10, 15),
            (15, 8, 32, 10, 15),
            (16, 8, 30, 9, 14),
            (17, 7, 30, 9, 13),
            (18, 6, 29, 9, 13),
            (19, 6, 29, 9, 13),
            (20, 6, 28, 10, 13),
            (21, 6, 28, 10, 13),
            (22, 6, 30, 10, 13),
        ] {
            let mut task = json!({"ImageDestination":image,"FileDestination":file,"TextFileDestination":file,"ImageFileDestination":file,"TextDestination":text,"URLShortenerDestination":short});
            normalize_task(&mut task, major);
            assert_eq!(task["ImageDestination"], "CustomImageUploader");
            assert_eq!(task["TextDestination"], "CustomTextUploader");
            assert_eq!(task["URLShortenerDestination"], "CustomURLShortener");
            for k in [
                "FileDestination",
                "ImageFileDestination",
                "TextFileDestination",
            ] {
                assert_eq!(task[k], "CustomFileUploader", "ShareX {major}");
            }
        }
    }
}
