use super::*;
use crate::hosted::PublicHost;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Template {
    Custom,
    Share,
    Paste(crate::hosted::PasteHost),
    Shortener,
    Links(crate::shorteners::Shortener),
    Public(PublicHost),
    Nextcloud,
    OwnCloud,
    Seafile,
    Chevereto,
    Pomf,
    Hastebin,
    Immich,
    Plik,
    Sftp,
    Ftps,
    Ftp,
    S3,
    SharedFolder,
    Dropbox,
    GoogleDrive,
    BoxStorage,
    GoogleCloudStorage,
    AzureStorage,
    BackblazeB2,
    Pushbullet,
    YouTube,
    OneDrive,
    Imgur,
    Gist,
}

use crate::shorteners::Shortener as Link;
use Template::*;
const GROUPS: [&[Template]; 7] = [
    &[Custom, Shortener, Share],
    &[
        Paste(crate::hosted::PasteHost::Pastebin),
        Paste(crate::hosted::PasteHost::PasteEe),
        Paste(crate::hosted::PasteHost::OneTimeSecret),
        Paste(crate::hosted::PasteHost::Paste2),
        Paste(crate::hosted::PasteHost::PrivateBin),
        Paste(crate::hosted::PasteHost::Upaste),
        Gist,
    ],
    &[
        Public(PublicHost::ImgFish),
        Public(PublicHost::ImageShack),
        Public(PublicHost::Flickr),
        Public(PublicHost::Puush),
        Public(PublicHost::Sul),
        Public(PublicHost::Lithiio),
        Public(PublicHost::Vgyme),
        Public(PublicHost::Uguu),
        Public(PublicHost::Transfersh),
    ],
    &[
        Nextcloud, OwnCloud, Seafile, Immich, Plik, Chevereto, Pomf, Hastebin,
    ],
    &[Sftp, Ftps, Ftp, S3, SharedFolder],
    &[
        Dropbox,
        GoogleDrive,
        OneDrive,
        BoxStorage,
        GoogleCloudStorage,
        AzureStorage,
        BackblazeB2,
        Pushbullet,
        YouTube,
        Imgur,
    ],
    &[
        Links(Link::Yourls),
        Links(Link::Kutt),
        Links(Link::Polr),
        Links(Link::Bitly),
        Links(Link::IsGd),
        Links(Link::Vgd),
        Links(Link::TinyUrl),
        Links(Link::ZeroWidth),
    ],
];

impl Template {
    fn title(self) -> &'static str {
        match self {
            Custom => tr!("Custom HTTP", "Свой HTTP"),
            Share => tr!("Share URL", "Отправка URL"),
            Paste(host) => host.title(),
            BackblazeB2 => "Backblaze B2",
            Pushbullet => "Pushbullet",
            YouTube => "YouTube",
            AzureStorage => "Azure Blob Storage",
            Links(provider) => provider.title(),
            Public(host) => host.title(),
            Shortener => tr!("URL shortener", "Короткие ссылки"),
            Nextcloud => "Nextcloud",
            OwnCloud => "ownCloud",
            Seafile => "Seafile",
            Chevereto => "Chevereto",
            Pomf => "Pomf",
            Hastebin => "Hastebin",
            Immich => "Immich",
            Plik => "Plik",
            Sftp => "SFTP",
            Ftps => "FTPS",
            Ftp => "FTP",
            S3 => "Amazon S3",
            SharedFolder => tr!("Shared folder", "Общая папка"),
            Dropbox => "Dropbox",
            GoogleDrive => "Google Drive",
            BoxStorage => "Box",
            GoogleCloudStorage => "Google Cloud Storage",
            OneDrive => "OneDrive",
            Imgur => "Imgur",
            Gist => "GitHub Gist",
        }
    }

    pub(super) fn profile(self) -> Value {
        let mut v = match self {
            Custom => {
                json!({"RequestMethod":"POST","RequestURL":"https://","Body":"MultipartFormData",
               "DestinationType":"ImageUploader, FileUploader","Headers":{},"Arguments":{},"FileFormName":"file","URL":"{json:url}"})
            }
            Links(provider) => return provider.profile(&Value::Null).0,
            Paste(host) => return host.profile(&Value::Null).0,
            Share => {
                json!({"RequestURL":"https://","RequestMethod":"POST","Body":"JSON","DestinationType":"URLSharingService","Data":r#"{"url":"{input}"}"#})
            }
            BackblazeB2 => {
                json!({"RustXService":"BackblazeB2","Bucket":"","ApplicationKeyId":"","AccessToken":"","ObjectPrefix":"screens/%y/%mo","Domain":""})
            }
            AzureStorage => {
                json!({"RustXService":"AzureStorage","AccountName":"","AccessToken":"","Container":"","Environment":"blob.core.windows.net","ObjectPrefix":"screens/%y/%mo","Domain":"","CacheControl":""})
            }
            Public(host) => return host.profile(&Value::Null).0,
            Shortener => {
                json!({"RequestURL":"https://","RequestMethod":"POST","Body":"FormUrlEncoded","DestinationType":"URLShortener","Arguments":{"url":"{input}"},"URL":"{json:url}"})
            }
            OwnCloud | Nextcloud => {
                json!({"RustXService":"OwnCloud","Server":"https://","Username":"","Password":"","Folder":"/","Share":false,"Direct":false,"Preview":false,"ExpireDays":0,"LegacyWebDAV":self==OwnCloud})
            }
            Seafile => {
                json!({"RustXService":"Seafile","Server":"https://","Library":"","Token":"","Folder":"/","Share":false,"Direct":false,"SharePassword":"","ExpireDays":0})
            }
            Chevereto => {
                json!({"RustXService":"Chevereto","Server":"https://","APIKey":"","Direct":true})
            }
            Pomf => json!({"RustXService":"Pomf","Server":"https://","ResultURL":""}),
            Immich => {
                json!({"RustXService":"Immich","Server":"https://","APIKey":"","Share":false,"ShowMetadata":false,"AllowDownload":true})
            }
            Plik => {
                json!({"RustXService":"Plik","Server":"https://","APIKey":"","IsSecured":false,"Login":"","Password":"","TTL":30,"TTLUnit":2,"Removable":false,"OneShot":false,"Comment":""})
            }
            Hastebin => {
                json!({"RustXService":"Hastebin","Server":"https://","Token":"","Syntax":"","UseExtension":true})
            }
            Sftp | Ftps | Ftp => {
                let mut v = json!({"Host":"","Protocol":self.title(),"Port":if self==Sftp{22}else{21},"Username":"","Password":"","SubFolderPath":"","BrowserProtocol":"https","HttpHomePath":"","HttpHomePathAutoAddSubFolderPath":true});
                match self {
                    Sftp => v["HostKeySHA256"] = "".into(),
                    Ftps => v["FTPSEncryption"] = "Explicit".into(),
                    _ => v["AllowPlainFTP"] = false.into(),
                }
                v
            }
            SharedFolder => {
                json!({"LocalhostRoot":"","RemoteProtocol":"file","SubFolderPath":"","HttpHomePath":"","Port":80,"HttpHomePathAutoAddSubFolderPath":true,"HttpHomePathNoExtension":false})
            }
            S3 => {
                json!({"Endpoint":"s3.amazonaws.com","Bucket":"","Region":"us-east-1","AccessKeyID":"","SecretAccessKey":"","ObjectPrefix":"","SetPublicACL":false})
            }
            Dropbox => {
                json!({"RustXService":"Dropbox","AccessToken":"","Folder":"","Share":false,"Direct":false})
            }
            GoogleDrive | OneDrive => {
                json!({"RustXService":if self==GoogleDrive{"GoogleDrive"}else{"OneDrive"},"AccessToken":"","FolderID":"","Share":false})
            }
            BoxStorage => {
                json!({"RustXService":"Box","AccessToken":"","FolderID":"0","Share":false,"Access":"collaborators"})
            }
            GoogleCloudStorage => {
                json!({"RustXService":"GoogleCloudStorage","AccessToken":"","Bucket":"","ObjectPrefix":"screens/%y/%mo","Domain":"","RemoveExtensionImage":false,"RemoveExtensionVideo":false,"RemoveExtensionText":false,"Share":false})
            }
            Imgur => {
                json!({"RustXService":"Imgur","AccessToken":"","ClientID":"","Album":"","Direct":true})
            }
            Gist => json!({"RustXService":"Gist","AccessToken":"","Share":false,"Direct":false}),
            Pushbullet => json!({"RustXService":"Pushbullet","AccessToken":"","DeviceID":""}),
            YouTube => {
                json!({"RustXService":"YouTube","AccessToken":"","Privacy":"private","Short":false})
            }
        };
        v["Name"] = if matches!(self, Custom | Shortener | Share) {
            ""
        } else {
            self.title()
        }
        .into();
        v
    }
}

pub(super) fn picker(cx: &Cx) -> Div {
    let labels = [
        tr!("HTTP profiles", "HTTP-профили"),
        tr!("Text sharing", "Публикация текста"),
        tr!("Public links", "Публичные ссылки"),
        tr!("Self-hosted", "Свой сервер"),
        tr!("Storage", "Хранилища"),
        tr!("Cloud accounts", "Облачные сервисы"),
        tr!("Short links", "Короткие ссылки"),
    ];
    let mut list = col()
        .id("new-provider")
        .overflow_y_scroll()
        .flex_1()
        .gap_3();
    for (group, items) in labels.into_iter().zip(GROUPS) {
        let mut choices = row().flex_wrap().gap_1();
        for &template in items {
            let name = template.title();
            let symbol = match template {
                Shortener | Links(_) | Share => I::Link2,
                Public(PublicHost::Vgyme | PublicHost::Flickr | PublicHost::ImageShack) => I::Image,
                Public(_) => I::FileUp,
                Chevereto | Imgur | Immich => I::Image,
                YouTube => I::Video,
                Hastebin | Gist | Paste(_) => I::Type,
                Sftp | Ftps | Ftp | S3 | SharedFolder => I::FolderOpen,
                Nextcloud | OwnCloud | Seafile | Dropbox | GoogleDrive | OneDrive | BoxStorage
                | GoogleCloudStorage | BackblazeB2 | AzureStorage | Pushbullet => I::CloudUpload,
                _ => I::Server,
            };
            choices = choices.child(
                btn(cx, name, name, symbol, move |s, cx| {
                    s.new_server = false;
                    s.new_template = Some(template);
                    s.open_profile = Some(s.config.profiles.len());
                    cx.notify()
                })
                .bg(rgb(PANEL))
                .text_color(rgb(TEXT)),
            );
        }
        list = list.child(
            col()
                .flex_shrink_0()
                .gap_1()
                .child(muted(group))
                .child(choices),
        );
    }
    col()
        .flex_1()
        .gap_2()
        .child(
            row()
                .child(btn(
                    cx,
                    "cancel-new",
                    tr!("Back", "Назад"),
                    I::ChevronUp,
                    |s, cx| {
                        s.new_server = false;
                        cx.notify()
                    },
                ))
                .child(title(tr!("Choose a server", "Выберите сервер"))),
        )
        .child(muted(tr!(
            "Choose a template and check its destination. Saving does not upload a file.",
            "Выберите шаблон и проверьте назначение. При сохранении файлы не отправляются."
        )))
        .child(list)
}

#[cfg(test)]
mod tests {
    use super::GROUPS;
    use crate::config;
    #[test]
    fn templates_can_be_saved_after_setting_the_host() {
        for &kind in GROUPS.into_iter().flatten() {
            let mut profile = kind.profile();
            for key in [
                "Server",
                "RequestURL",
                "Host",
                "Bucket",
                "LocalhostRoot",
                "Container",
                "AccountName",
            ] {
                if profile.get(key).is_some() {
                    profile[key] = match key {
                        "Bucket" | "Container" | "AccountName" => "sample",
                        "LocalhostRoot" => r"D:\Web",
                        "Host" => "example.org",
                        _ => "https://example.org",
                    }
                    .into();
                }
            }
            let parsed = config::parse_profile(&profile.to_string()).unwrap();
            assert!(parsed.endpoint().is_ok());
            if profile.get("Share").is_some() {
                assert_eq!(profile["Share"], false);
            }
        }
    }
}
