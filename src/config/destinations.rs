use serde_json::Value;

// ShareX.UploadersLib/Enums.cs uses positional values. Keep unsupported entries
// in place so adding a provider cannot change the meaning of older backups.
fn table(major: u8, key: &str) -> Option<&'static str> {
    if !(14..=22).contains(&major) {
        return None;
    }
    Some(match key {
        "URLSharingServiceDestination" if major <= 17 => {
            "Email Twitter Facebook Reddit Pinterest Tumblr LinkedIn StumbleUpon Delicious VK Pushbullet GoogleImageSearch BingVisualSearch CustomURLSharingService"
        }
        "URLSharingServiceDestination" => {
            "Email Facebook Reddit Pinterest Tumblr LinkedIn StumbleUpon Delicious VK Pushbullet GoogleImageSearch BingVisualSearch CustomURLSharingService"
        }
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
    crate::recording::encoding::normalize_nvenc(task, major);
    for key in [
        "ImageDestination",
        "TextDestination",
        "FileDestination",
        "ImageFileDestination",
        "TextFileDestination",
        "URLShortenerDestination",
        "URLSharingServiceDestination",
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
    fn share_services_resolve_numeric_and_named_overrides_without_rerouting_files() {
        use crate::links::ShareVia;
        use crate::sharing::{ALL, Service};
        for version in [14u8, 17, 18, 22] {
            let names = table(version, "URLSharingServiceDestination").unwrap();
            for service in ALL {
                let i = names
                    .split_ascii_whitespace()
                    .position(|k| k == service.key())
                    .unwrap();
                let prefs = json!({"Version":format!("{version}.0"),"DefaultTaskSettings":{
                    "URLSharingServiceDestination":i,"AfterUploadJob":"ShareURL"
                }});
                let keys = json!({"Hotkeys":[
                    {"HotkeyInfo":{"Hotkey":"F5"},"TaskSettings":{"Job":"ClipboardUpload","UseDefaultDestinations":false,"URLSharingServiceDestination":"Reddit","UseDefaultUploadSettings":false,"UploadSettings":{"ClipboardUploadShareURL":true}}},
                    {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"URLSharingServiceDestination":"Delicious"}},
                    {"HotkeyInfo":{"Hotkey":"F7"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":true,"URLSharingServiceDestination":"Email"}}
                ]});
                let (mut cfg, _) = Config::default().merge(vec![prefs, keys]).unwrap();
                let active = Some(ShareVia::Service(service));
                assert_eq!(cfg.sharer, active);
                assert!(cfg.profiles.is_empty() && !cfg.auto);
                assert_eq!(cfg.after.panel, Some(true));
                assert_eq!(cfg.keys.len(), 3);
                cfg.remove_shortcut_profile(0);
                let cfg: Config =
                    serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
                let plan = cfg.snapshot(Some(&cfg.keys[0]));
                assert_eq!(plan.sharer, Some(ShareVia::Service(Service::Reddit)));
                assert!(matches!(
                    plan.clipboard_url,
                    crate::download::ClipboardUrl::Share
                ));
                assert!(cfg.snapshot(Some(&cfg.keys[1])).sharer.is_none());
                assert_eq!(cfg.snapshot(Some(&cfg.keys[2])).sharer, active);
            }
        }
    }

    #[test]
    fn legacy_webhook_indices_still_shift_and_do_not_fall_back_after_removal() {
        use crate::links::ShareVia;
        let mut cfg: Config = serde_json::from_value(json!({"sharer":1,"keys":[{
            "keys":"F7","job":"RectangleRegion","workflow":{"sharer":{"profile":2}}
        }]}))
        .unwrap();
        assert_eq!(cfg.sharer, Some(ShareVia::Profile(1)));
        assert_eq!(
            cfg.snapshot(Some(&cfg.keys[0])).sharer,
            Some(ShareVia::Profile(2))
        );
        cfg.remove_shortcut_profile(0);
        assert_eq!(
            cfg.snapshot(Some(&cfg.keys[0])).sharer,
            Some(ShareVia::Profile(1))
        );
        cfg.remove_shortcut_profile(1);
        assert!(cfg.snapshot(Some(&cfg.keys[0])).sharer.is_none());
        assert_eq!(serde_json::to_value(&cfg).unwrap()["sharer"], 1);
    }

    #[test]
    fn text_services_preserve_credentials_policy_and_shortcut_routes() {
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"TextDestination":7}});
        let keys = json!({"Version":"22.5","Hotkeys":[{"HotkeyInfo":{"Hotkey":"F5"},"TaskSettings":{
            "Job":"UploadText","UseDefaultDestinations":false,"TextDestination":1
        }}]});
        let raw = json!({"OneTimeSecretAPIUsername":"example@example.org","OneTimeSecretAPIKey":"$DPAPIEncrypted$secret"});
        let (cfg, report) = Config::default().merge(vec![prefs, keys, raw]).unwrap();
        let secret = &cfg.profiles[cfg.text.unwrap()];
        assert_eq!(secret.field("RustXService"), "OneTimeSecret");
        assert!(secret.field("APIKey").is_empty() && secret.0["RequireUser"] == true);
        assert!(
            !report.contains("example@example.org") && !report.contains("$DPAPIEncrypted$secret")
        );
        let paste = &cfg.profiles[cfg.keys[0].profile.unwrap()];
        assert_eq!(paste.field("RustXService"), "Paste2");
        for profile in [secret, paste] {
            assert!(
                profile.supports("text") && !profile.supports("file") && !profile.supports("img")
            );
        }
        assert!(!cfg.auto);
    }

    #[test]
    fn youtube_imports_select_only_files_and_require_local_consent_to_publish() {
        use crate::config::parse_profile;
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"FileDestination":"YouTube"}});
        let accounts = json!({"YouTubeOAuth2Info":{"Token":{"access_token":"$DPAPIEncrypted$not-a-token"}},"YouTubeUseShortenedLink":true,"YouTubePrivacyType":"public"});
        let (cfg, _) = Config::default().merge(vec![prefs, accounts]).unwrap();
        let video = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(video.field("RustXService"), "YouTube");
        assert_eq!(video.field("Privacy"), "private");
        assert!(video.field("AccessToken").is_empty());
        assert!(video.supports("file") && !video.supports("img") && !video.supports("text"));
        assert!(video.0["Short"] == true && !cfg.auto);
        let unsafe_profile = json!({"RustXService":"YouTube","AccessToken":"sample","Privacy":"public","PublicationApproved":"public"});
        let direct = parse_profile(&unsafe_profile.to_string()).unwrap();
        let (cfg, _) = Config::default().merge(vec![unsafe_profile]).unwrap();
        for profile in [&direct, &*cfg.profiles[0]] {
            assert_eq!(profile.field("Privacy"), "private");
            assert!(profile.0["PublicationApproved"].is_null());
        }
    }

    #[test]
    fn pushbullet_uses_one_account_for_share_and_file_routes() {
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"URLSharingServiceDestination":9,"FileDestination":"Pushbullet","ImageDestination":"FileUploader","ImageFileDestination":"Pushbullet"}});
        let accounts = json!({"PushbulletSettings":{"UserAPIKey":"sample-token","DeviceList":[{"Key":"device123"}],"SelectedDevice":0}});
        let (cfg, _) = Config::default().merge(vec![prefs, accounts]).unwrap();
        let via = cfg.sharer.unwrap().index().unwrap();
        let p = &cfg.profiles[via];
        assert_eq!(p.field("RustXService"), "Pushbullet");
        assert_eq!(p.field("DeviceID"), "device123");
        assert!(p.shares_urls() && !p.links_only() && !p.shortens_urls());
        assert_eq!(cfg.image, Some(via));
        assert_eq!(cfg.file, Some(via));
        assert!(!cfg.auto);
    }

    #[test]
    fn custom_sharing_resolves_versioned_indices_and_never_uses_an_upload_account() {
        for (ver, flag) in [("14.0", 13), ("17.0", 13), ("18.0", 12), ("22.5", 12)] {
            let prefs = json!({"Version":ver,"DefaultTaskSettings":{"URLSharingServiceDestination":flag,"AfterUploadJob":"ShareURL","ImageDestination":"CustomImageUploader"}});
            let accounts = json!({"B2BucketName":"screens","B2ApplicationKeyId":"demo-id","CustomURLSharingServiceSelected":2,"CustomUploadersList":[
                {"RequestURL":"https://images.invalid","DestinationType":1},
                {"RequestURL":"","DestinationType":16},
                {"RequestURL":"https://first.invalid","DestinationType":"URLSharingService"},
                {"RequestURL":"https://second.invalid","DestinationType":"16","RequestMethod":2,"Body":"3"}
            ]});
            let keys = json!({"Version":ver,"Hotkeys":[
                {"HotkeyInfo":{"Hotkey":"F5"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":"CustomImageUploader","URLSharingServiceDestination":flag}},
                {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{"Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":"CustomImageUploader","URLSharingServiceDestination":"Email"}},
                {"HotkeyInfo":{"Hotkey":"F7"},"TaskSettings":{"Job":"RectangleRegion","OverrideCustomUploader":true,"CustomUploaderIndex":3,"UseDefaultDestinations":false,"ImageDestination":"FileUploader","ImageFileDestination":"BackblazeB2","URLSharingServiceDestination":flag}}
            ]});
            let (cfg, _) = Config::default()
                .merge(vec![keys, prefs, accounts])
                .unwrap();
            assert!(!cfg.auto);
            assert_eq!(cfg.after.panel, Some(true));
            let p = &cfg.profiles[cfg.sharer.unwrap().index().unwrap()];
            assert_eq!(p.host(), "https://first.invalid");
            assert!(p.links_only() && p.shares_urls() && !p.shortens_urls());
            assert!(!p.supports("img") && !p.supports("file") && !p.supports("text"));
            assert_eq!(cfg.keys.len(), 3);
            assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).sharer, cfg.sharer);
            assert_eq!(
                cfg.snapshot(Some(&cfg.keys[2])).sharer,
                Some(crate::links::ShareVia::Profile(2))
            );
            assert_eq!(
                cfg.snapshot(Some(&cfg.keys[1])).sharer,
                Some(crate::links::ShareVia::Service(
                    crate::sharing::Service::Email
                ))
            );
            let last = &cfg.profiles[2];
            assert_eq!(
                (last.field("RequestMethod"), last.field("Body")),
                ("PUT", "JSON")
            );
            assert_eq!(last.0["RequestMethod"], 2);
            assert_eq!(last.0["Body"], "3");
            // The custom index points at a sharing-only service. Never upload an image there.
            assert!(
                cfg.keys
                    .iter()
                    .all(|key| cfg.snapshot(Some(key)).image != Some(2))
            );
        }
    }

    #[test]
    fn cloud_and_paste_bindings_survive_sharex_import_and_profile_export() {
        let prefs = json!({"DefaultTaskSettings":{"TextDestination":"Pastebin","ImageDestination":"FileUploader","ImageFileDestination":"BackblazeB2","FileDestination":"AzureStorage"}});
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{
            "Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"Paste_ee"
        }}]});
        let accounts = json!({"B2ApplicationKeyId":"demo-id","B2ApplicationKey":"$DPAPIEncrypted$secret","B2BucketName":"screens","B2UploadPath":"test",
            "AzureStorageAccountName":"studioimages","AzureStorageContainer":"shots","AzureStorageAccountAccessKey":"$DPAPIEncrypted$secret",
            "PastebinSettings":{"Exposure":"Private","TextFormat":"rust","UserKey":"$DPAPIEncrypted$secret"},
            "Paste_eeEncryptPaste":true,"Paste_eeUserKey":"$DPAPIEncrypted$secret"});
        let (cfg, report) = Config::default()
            .merge(vec![keys, accounts, prefs])
            .unwrap();
        assert_eq!(cfg.keys.len(), 1);
        assert!(!cfg.auto && !report.contains("secret"));
        let dir = tempfile::tempdir().unwrap();
        for (i, expected) in [
            (cfg.image, "BackblazeB2"),
            (cfg.file, "AzureStorage"),
            (cfg.text, "Pastebin"),
            (cfg.keys[0].profile, "Paste_ee"),
        ] {
            let p = &cfg.profiles[i.unwrap()];
            assert_eq!(p.field("RustXService"), expected);
            assert!(!p.json().contains("secret"));
            if expected.starts_with("Paste") {
                assert!(p.supports("text") && !p.supports("img") && !p.supports("file"));
            }
            let path = dir.path().join(format!("{expected}.json"));
            p.export(&path).unwrap();
            let (copy, _) = Config::default().import(&path).unwrap();
            assert_eq!(copy.profiles[0].0, p.0);
        }
    }
    #[test]
    fn upaste_requires_replacing_protected_credentials() {
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"TextDestination":5}});
        let accounts = json!({"UpasteUserKey":"$DPAPIEncrypted$test-paste","UpasteIsPublic":false});
        let (cfg, report) = Config::default().merge(vec![prefs, accounts]).unwrap();
        let profile = &cfg.profiles[cfg.text.unwrap()];
        assert_eq!(profile.field("RustXService"), "Upaste");
        assert!(profile.field("APIKey").is_empty() && !report.contains("test-paste"));
        assert!(!cfg.auto && profile.supports("text") && !profile.supports("file"));
    }

    #[test]
    fn private_bin_preserves_expiry_and_never_uses_an_empty_password_for_protected_text() {
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"TextDestination":9}});
        let accounts = json!({"PrivateBinSettings":{"CustomUrl":"https://paste.example.org/","BurnAfterReading":true,"Format":1,"Expiration":3,"PastePassword":"$DPAPIEncrypted$test-paste"}});
        let (cfg, report) = Config::default().merge(vec![prefs, accounts]).unwrap();
        let profile = &cfg.profiles[cfg.text.unwrap()];
        assert_eq!(profile.field("RustXService"), "PrivateBin");
        assert_eq!(profile.field("Expiration"), "D1");
        assert_eq!(profile.field("Format"), "SyntaxHighlighting");
        assert!(profile.0["RequirePassword"] == true && profile.0["BurnAfterReading"] == true);
        assert!(!report.contains("test-paste") && profile.field("SharePassword").is_empty());
        assert!(!cfg.auto && profile.supports("text") && !profile.supports("img"));
    }

    #[test]
    fn zero_width_shortener_does_not_inherit_automatic_permission() {
        let cfg = json!({"Version":"22.5","DefaultTaskSettings":{"URLShortenerDestination":12}});
        let raw = json!({"ZeroWidthShortenerToken":"$DPAPIEncrypted$test","ZeroWidthShortenerURL":"https://short.example.org/go"});
        let (cfg, _) = Config::default().merge(vec![cfg, raw]).unwrap();
        let p = &cfg.profiles[cfg.shortener.unwrap()];
        assert_eq!(p.host(), "short.example.org");
        assert!(!cfg.trust_shortener && p.field("AccessToken").is_empty());
        assert!(p.0["RequiresKey"] == true);
    }

    #[test]
    fn puush_only_uses_the_imported_account() {
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"FileDestination":"Puush"}});
        let accounts = json!({"PuushAPIKey":"demo-puush"});
        let (cfg, report) = Config::default().merge(vec![prefs, accounts]).unwrap();
        let profile = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(profile.field("RustXService"), "Puush");
        assert_eq!(profile.field("APIKey"), "demo-puush");
        assert!(!report.contains("demo-puush") && !cfg.auto);
    }

    #[test]
    fn imported_image_accounts_start_private() {
        for (index, name) in [(1, "ImageShack"), (2, "Flickr")] {
            let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"ImageDestination":index}});
            let accounts = json!({"ImageShackSettings":{"Auth_token":"test-identity"},"FlickrOAuthInfo":{"UserToken":"test-flickr","UserSecret":"test-secret"}});
            let (cfg, report) = Config::default().merge(vec![prefs, accounts]).unwrap();
            let profile = &cfg.profiles[cfg.image.unwrap()];
            assert_eq!(profile.field("RustXService"), name);
            assert!(profile.field("APIKey").is_empty() && !report.contains("test-"));
            assert!(!cfg.auto && !profile.supports("file") && !profile.supports("text"));
            let mut raw = profile.0.clone();
            raw["Public"] = true.into();
            raw["Direct"] = true.into();
            let direct = crate::config::parse_profile(&raw.to_string()).unwrap();
            assert!(direct.0["Public"] != true && direct.0["Direct"] != true);
        }
    }

    #[test]
    fn file_host_keys_follow_versioned_destinations_and_stay_out_of_reports() {
        let prefs = json!({"Version":"22.5","DefaultTaskSettings":{"FileDestination":24,
            "ImageDestination":"FileUploader","ImageFileDestination":23}});
        let accounts = json!({"SulAPIKey":"demo-sul","LithiioSettings":{"UserAPIKey":"$DPAPIEncrypted$demo-lobfile"}});
        let (cfg, report) = Config::default().merge(vec![prefs, accounts]).unwrap();
        let sul = &cfg.profiles[cfg.image.unwrap()];
        let lobfile = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(sul.field("RustXService"), "Sul");
        assert_eq!(sul.field("APIKey"), "demo-sul");
        assert_eq!(lobfile.field("RustXService"), "Lithiio");
        assert!(lobfile.field("APIKey").is_empty());
        assert!(!report.contains("demo-") && !cfg.auto);
    }

    #[test]
    fn public_hosts_preserve_default_and_override_routes_without_leaking_keys() {
        let prefs = json!({"Version":"22.5.0","DefaultTaskSettings":{
            "ImageDestination":5,"FileDestination":18,"TextDestination":11,"TextFileDestination":20}});
        let hotkeys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F6"},"TaskSettings":{
            "Job":"RectangleRegion","UseDefaultDestinations":false,"ImageDestination":"FileUploader",
            "ImageFileDestination":"ImgFish","FileDestination":"Transfersh"
        }}]});
        let raw = json!({"VgymeUserKey":"$DPAPIEncrypted$secret","ImgFishSettings":{"FileIDLength":22,"APIKey":"demo"}});
        let (cfg, report) = Config::default().merge(vec![hotkeys, raw, prefs]).unwrap();
        let service = |i: Option<usize>| cfg.profiles[i.unwrap()].field("RustXService");
        assert_eq!(
            [cfg.image, cfg.file, cfg.text].map(service),
            ["Vgyme", "ImgFish", "Uguu"]
        );
        assert_eq!(cfg.profiles.len(), 4);
        assert!(!cfg.auto && !report.contains("secret") && !report.contains("demo"));
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert_eq!(
            [plan.image, plan.file, plan.text].map(service),
            ["ImgFish", "Transfersh", "Uguu"]
        );
        let image = &cfg.profiles[cfg.image.unwrap()];
        assert_eq!(image.0["Anonymous"], false);
        assert!(
            image.field("APIKey").is_empty() && !image.supports("file") && !image.supports("text")
        );
        let file = &cfg.profiles[cfg.file.unwrap()];
        assert_eq!(file.0["FileIDLength"], 22);
        assert_eq!(file.field("APIKey"), "demo");
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("imgfish.json");
        file.export(&path).unwrap();
        let (restored, _) = Config::default().import(&path).unwrap();
        assert_eq!(restored.profiles[0].0, file.0);
    }

    #[test]
    fn public_hosts_skip_factory_settings_and_support_standalone_shortcuts() {
        let raw = json!({"VgymeUserKey":"","ImgFishSettings":{"FileIDLength":8,"APIKey":""}});
        let (cfg, _) = Config::default().merge(vec![raw.clone()]).unwrap();
        assert!(cfg.profiles.is_empty());
        let keys = json!({"Hotkeys":[{"HotkeyInfo":{"Hotkey":"Control, F2"},"TaskSettings":{
            "Job":"UploadText","UseDefaultDestinations":false,"TextDestination":"FileUploader","TextFileDestination":"Uguu"
        }}]});
        let (cfg, _) = Config::default().merge(vec![keys]).unwrap();
        assert_eq!(cfg.keys[0].profile, Some(0));
        assert_eq!(cfg.profiles[0].field("RustXService"), "Uguu");
        let prefs =
            json!({"DefaultTaskSettings":{"ImageDestination":"Vgyme","FileDestination":"ImgFish"}});
        let (cfg, _) = Config::default().merge(vec![prefs.clone()]).unwrap();
        assert!(cfg.profiles.iter().all(|p| p.0["Anonymous"] == false));
        let (cfg, _) = Config::default().merge(vec![raw, prefs]).unwrap();
        assert_eq!(cfg.profiles.len(), 2);
        assert!(cfg.profiles.iter().all(|p| p.0["Anonymous"] == true));
    }

    #[test]
    fn invalid_imgfish_length_does_not_fall_back_to_another_account() {
        let prefs = json!({"DefaultTaskSettings":{"FileDestination":"ImgFish"}});
        let raw = json!({"ImgFishSettings":{"FileIDLength":33},"CustomUploadersList":[{"RequestURL":"https://other.invalid"}]});
        let (cfg, _) = Config::default().merge(vec![raw, prefs]).unwrap();
        assert_eq!(cfg.file, None);
        assert!(cfg.strict_routes[1]);
        assert_eq!(cfg.profiles.len(), 1);
    }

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
