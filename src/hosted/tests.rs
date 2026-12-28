use super::*;
use crate::upload::{self, Source};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

fn mock(socket: TcpListener, replies: Vec<String>) -> thread::JoinHandle<Vec<String>> {
    socket.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        replies.into_iter().map(|reply|{
            let start = Instant::now();
            let mut socket=loop{
                match socket.accept(){
                    Ok((conn,_))=>break conn,
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock => {},
                    Err(e)=>panic!("Local accept failed: {e}"),
                }
                assert!(start.elapsed()<Duration::from_secs(8),"No local request");
                thread::sleep(Duration::from_millis(10));
            };
            // Windows can inherit nonblocking mode from the listener.
            socket.set_nonblocking(false).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            socket.set_write_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut bytes=Vec::new();
            let mut chunk=[0;4096];
            loop{
                let len=socket.read(&mut chunk).unwrap();
                assert!(len>0 && bytes.len()<65536);
                bytes.extend_from_slice(&chunk[..len]);
                if let Some(end)=bytes.windows(4).position(|w|w==b"\r\n\r\n"){
                    let head=String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                    let length:usize=head.lines().find_map(|s|s.strip_prefix("content-length: ")).unwrap_or("0").parse().unwrap();
                    if bytes.len()>=end+4+length{break;}
                }
            }
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{}",reply.len(),reply).unwrap();
            String::from_utf8(bytes).unwrap()
        }).collect()
    })
}

fn local() -> (TcpListener, String) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    (socket, base)
}

#[test]
fn public_key_providers_send_the_expected_form_and_keep_deletion_separate() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("original.png");
    std::fs::write(&path, "demo picture").unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    for host in [PublicHost::ImgFish, PublicHost::Vgyme] {
        let cfg = json!({"ImgFishSettings":{"FileIDLength":19,"APIKey":"demo-secret"},"VgymeUserKey":"demo-secret"});
        let mut p = host.profile(&cfg);
        assert_eq!(p.endpoint().unwrap().as_str(), host.default_url());
        p.0["Other"] = "private".into();
        let template = host.template(&p);
        assert!(host.needs_key(&template) && !template.json().contains("private"));
        assert!(!template.json().contains("demo-secret"));
        for anonymous in [false, true] {
            p.0["Anonymous"] = anonymous.into();
            let (socket, base) = local();
            let reply = match host {
                PublicHost::ImgFish => {
                    json!({"link":"https://files.invalid/demo","destroy":"https://files.invalid/delete"})
                }
                _ => {
                    json!({"error":false,"image":"https://files.invalid/demo","url":"https://files.invalid/page","delete":"https://files.invalid/delete"})
                }
            };
            let server = mock(socket, vec![reply.to_string()]);
            let file = Content::new(Source::File(&path, Some("demo.png"))).unwrap();
            let answer = host
                .send(&client, &p, Url::parse(&base).unwrap(), file)
                .unwrap();
            assert_eq!(answer.url, "https://files.invalid/demo");
            assert_eq!(
                answer.related.deletion.as_deref(),
                Some("https://files.invalid/delete")
            );
            let request = server.join().unwrap().remove(0);
            assert!(
                request.contains("name=\"file\"; filename=\"demo.png\"")
                    && request.contains("demo picture")
            );
            assert!(!request.contains("original.png"));
            assert_eq!(request.contains("demo-secret"), !anonymous);
            if host == PublicHost::ImgFish {
                assert!(request.contains("name=\"length\"\r\n\r\n19\r\n"));
                assert_eq!(
                    request
                        .to_ascii_lowercase()
                        .contains("x-api-key: demo-secret"),
                    !anonymous
                );
            } else {
                assert_eq!(
                    request.contains("name=\"userkey\"\r\n\r\ndemo-secret"),
                    !anonymous
                );
            }
        }
    }
}

#[test]
fn protected_keys_do_not_silently_switch_to_anonymous_upload() {
    for host in [PublicHost::ImgFish, PublicHost::Vgyme] {
        let mut p=host.profile(&json!({"ImgFishSettings":{"APIKey":"$DPAPIEncrypted$abc"},"VgymeUserKey":"$DPAPIEncrypted$abc"}));
        assert!(!p.json().contains("abc"));
        assert!(host.needs_key(&p));
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("demo.png");
        std::fs::write(&path, "local only").unwrap();
        let (socket, base) = local();
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let file = Content::new(Source::File(&path, None)).unwrap();
        assert!(
            host.send(&client, &p, Url::parse(&base).unwrap(), file)
                .is_err()
        );
        socket.set_nonblocking(true).unwrap();
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        p.0["Server"] = "https://example.invalid/other".into();
        assert!(p.validate().is_err());
    }
}

#[test]
fn anonymous_file_hosts_stream_text_and_parse_plain_or_json_links() {
    for (host, reply) in [
        (PublicHost::Uguu, "https://cdn.invalid/file\n"),
        (
            PublicHost::Uguu,
            r#"{"success":true,"files":[{"url":"https://cdn.invalid/file"}]}"#,
        ),
        (PublicHost::Transfersh, "https://cdn.invalid/file\r\n"),
    ] {
        let (socket, base) = local();
        let server = mock(socket, vec![reply.into()]);
        let mut p = host.profile(&Value::Null);
        if host == PublicHost::Transfersh {
            p.0["Server"] = base.into();
            p.0["MaxDownloads"] = 4.into();
            p.0["MaxDays"] = 3.into();
        } else {
            p.0["Server"] = format!("{base}/upload.php?output=text").into();
        }
        let sent = upload::send(&p, Source::Text("demo text", Some("draft.txt"))).unwrap();
        assert_eq!(sent.url, "https://cdn.invalid/file");
        let request = server.join().unwrap().remove(0).to_ascii_lowercase();
        assert!(request.contains("demo text") && request.contains("filename=\"draft.txt\""));
        if host == PublicHost::Transfersh {
            assert!(request.contains("max-downloads: 4") && request.contains("max-days: 3"));
            assert!(request.contains("name=\"file\""));
        } else {
            assert!(request.starts_with("post /upload.php?output=text "));
            assert!(request.contains("name=\"files[]\""));
        }
    }
}

#[test]
fn anonymous_hosts_reject_malformed_links_and_unsafe_servers() {
    let mut profile = PublicHost::Transfersh.profile(&Value::Null);
    for bad in [
        "http://example.org",
        "https://user:token@example.org",
        "https://example.org/?key=abcd",
    ] {
        profile.0["Server"] = bad.into();
        assert!(profile.validate().is_err());
    }
    for reply in [
        "https://a.invalid/1\nhttps://b.invalid/2",
        "file:///D:/private",
        "not a URL",
    ] {
        let (socket, base) = local();
        let server = mock(socket, vec![reply.to_owned()]);
        profile.0["Server"] = base.into();
        assert!(upload::send(&profile, Source::Text("demo", None)).is_err());
        server.join().unwrap();
    }
    profile.0["MaxDays"] = 0.into();
    assert!(profile.validate().is_err());
}

#[test]
fn mock_waits_for_a_split_request_body() {
    let (listener, _) = local();
    let address = listener.local_addr().unwrap();
    let server = mock(listener, vec!["ok".into()]);
    let mut client = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    client
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client
        .write_all(b"POST /documents HTTP/1.1\r\nContent-Length: 5\r\n\r\npl")
        .unwrap();
    thread::sleep(Duration::from_millis(60));
    client.write_all(b"ain").unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    assert!(reply.ends_with("\r\n\r\nok"));
    assert!(server.join().unwrap()[0].ends_with("\r\n\r\nplain"));
}

#[test]
fn webdav_upload_is_private_unless_sharing_is_on() {
    for share in [true, false] {
        let (socket, base) = local();
        let mut replies = vec![String::new()];
        if share {
            replies.push(json!({"ocs":{"meta":{"statuscode":100},"data":{"url":"https://cloud.example.org/s/abc"}}}).to_string());
        }
        let server = mock(socket, replies);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private.png");
        std::fs::write(&path, "image data").unwrap();
        let p = Profile(
            json!({"RustXService":"OwnCloud","Server":format!("{base}/nextcloud"),"Username":"a@b","Password":"dummy","Folder":"/test folder/","Share":share,"Direct":true,"ExpireDays":7}),
        );
        let sent = upload::send(&p, Source::File(&path, Some("a #1.png"))).unwrap();
        assert_eq!(sent.related.remote.as_deref(), Some("a #1.png"));
        let requests = server.join().unwrap();
        assert!(requests.iter().all(|r| !r.contains("private.png")));
        let target = "/nextcloud/remote.php/dav/files/a@b/test%20folder/a%20%231.png";
        assert!(requests[0].starts_with(&format!("PUT {target} ")));
        assert!(requests[0].ends_with("image data"));
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .contains("if-none-match: *")
        );
        assert!(
            requests
                .iter()
                .all(|s| s.to_ascii_lowercase().contains("authorization: basic "))
        );
        if share {
            assert_eq!(sent.url, "https://cloud.example.org/s/abc/download");
            assert!(requests[1].starts_with(
                "POST /nextcloud/ocs/v1.php/apps/files_sharing/api/v1/shares?format=json "
            ));
            assert!(requests[1].contains(
                "path=%2Ftest+folder%2Fa+%231.png&shareType=3&permissions=1&expireDate="
            ));
        } else {
            assert_eq!(sent.url, format!("{base}{target}"));
        }
    }
}

#[test]
fn seafile_uses_returned_name_and_sends_token_only_to_api() {
    let (socket, base) = local();
    let server = mock(
        socket,
        vec![
            json!(format!("{base}/seafhttp/upload-api/one")).to_string(),
            json!([{"name":"new name.txt"}]).to_string(),
            json!({"link":"https://files.example.org/f/x/"}).to_string(),
        ],
    );
    let p = Profile(
        json!({"RustXService":"Seafile","Server":format!("{base}/cloud/api2/"),"Library":"library-1","Folder":"/files",
        "Token":"dummy","Share":true,"Direct":true,"ExpireDays":5,"SharePassword":"example"}),
    );
    let result = upload::send(&p, Source::Text("sample body", None)).unwrap();
    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("GET /cloud/api2/repos/library-1/upload-link/?p=%2Ffiles "));
    assert!(requests[0].contains("Token dummy"));
    assert!(requests[1].starts_with("POST /seafhttp/upload-api/one?ret-json=1 "));
    assert!(requests[1].contains("sample body"));
    assert!(!requests[1].contains("dummy"));
    assert!(requests[2].starts_with("POST /cloud/api/v2.1/share-links/ "));
    assert!(requests[2].contains("Token dummy"));
    assert!(requests[2].contains("path=%2Ffiles%2Fnew+name.txt&expire_days=5&password=example"));
    assert_eq!(result.url, "https://files.example.org/f/x/?raw=1");
}

#[test]
fn rejects_cross_origin_seafile_uploads_and_missing_share_password() {
    let (socket, base) = local();
    let (other, other_base) = local();
    let server = mock(socket, vec![json!(other_base).to_string()]);
    let mut profile = Profile(
        json!({"RustXService":"Seafile","Server":base,"Token":"dummy","Library":"abc","Share":true,"RequirePassword":true}),
    );
    let try_upload = |p: &Profile| upload::send(p, Source::Text("private", None));
    assert!(try_upload(&profile).is_err());
    profile.0["SharePassword"] = "example".into();
    assert!(try_upload(&profile).is_err());
    assert_eq!(server.join().unwrap().len(), 1);
    other.set_nonblocking(true).unwrap();
    assert!(other.accept().is_err());
}

#[test]
fn pomf_chevereto_and_hastebin_use_distinct_wire_formats() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.png");
    std::fs::write(&path, "image data").unwrap();
    let (socket, base) = local();
    let server=mock(socket,vec![
        json!({"success":true,"files":[{"url":"key.png"}]}).to_string(),
        json!({"image":{"url":"https://images.example.org/p.png","url_viewer":"https://images.example.org/p","thumb":{"url":"https://images.example.org/t.png"}}}).to_string(),
        json!({"key":"abc"}).to_string(),
    ]);
    let pomf = Profile(
        json!({"RustXService":"Pomf","Server":format!("{base}/upload.php"),"ResultURL":"https://cdn.example.org/img"}),
    );
    assert_eq!(
        upload::send(&pomf, Source::File(&path, None)).unwrap().url,
        "https://cdn.example.org/img/key.png"
    );
    let chevereto = Profile(
        json!({"RustXService":"Chevereto","Server":format!("{base}/api/1/upload"),"APIKey":"dummy","Direct":false}),
    );
    let sent = upload::send(&chevereto, Source::File(&path, None)).unwrap();
    assert_eq!(sent.url, "https://images.example.org/p");
    assert_eq!(
        sent.related.thumbnail.as_deref(),
        Some("https://images.example.org/t.png")
    );
    let haste = Profile(json!({"RustXService":"Hastebin","Server":base,"Syntax":"rs"}));
    assert_eq!(
        upload::send(&haste, Source::Text("plain", None))
            .unwrap()
            .url,
        format!("{base}/abc.rs")
    );
    let requests = server.join().unwrap();
    assert!(requests[0].contains("name=\"files[]\"") && requests[0].ends_with("--\r\n"));
    assert!(requests[1].contains("name=\"source\"") && requests[1].contains("name=\"key\""));
    assert!(requests[2].starts_with("POST /documents ") && requests[2].ends_with("plain"));
}

#[test]
fn pomf_keeps_upload_and_result_parameters_separate() {
    let (listener, base) = local();
    let cases = [
        (false, "a.png", "https://cdn.invalid/images/a.png"),
        (true, "a.png", "https://cdn.invalid/images/a.png?size=large"),
        (
            true,
            "a.png?signed=123",
            "https://cdn.invalid/images/a.png?signed=123",
        ),
        (
            true,
            "https://other.invalid/a.png",
            "https://other.invalid/a.png",
        ),
        (true, "../a.png", "https://cdn.invalid/a.png"),
    ];
    let server = mock(
        listener,
        cases
            .iter()
            .map(|(_, url, _)| json!({"success":true,"files":[{"url":url}]}).to_string())
            .collect(),
    );
    for (enabled, _, expected) in cases {
        let p = Profile(
            json!({"RustXService":"Pomf","Server":format!("{base}/upload?key=demo"),"RequireQuery":true,
            "ResultURL":"https://cdn.invalid/images?size=large","AppendResultQuery":enabled}),
        );
        assert_eq!(
            upload::send(&p, Source::Text("demo", None)).unwrap().url,
            expected
        );
        assert!(
            Hosted::Pomf
                .template(&p)
                .0
                .get("AppendResultQuery")
                .is_none()
        );
    }
    for request in server.join().unwrap() {
        assert!(request.starts_with("POST /upload?key=demo "));
        assert!(!request.contains("size=large"));
    }
}

#[test]
fn templates_remove_credentials_without_removing_required_protection() {
    let dir = tempfile::tempdir().unwrap();
    for service in PROVIDERS {
        let query = matches!(service, Hosted::Chevereto | Hosted::Pomf);
        let server = if query {
            "https://example.org/api?key=private"
        } else {
            "https://example.org/api"
        };
        let p = Profile(json!({
            "Name":"Demo","RustXService":service.name(),"Server":server,"Share":true,
            "Username":"private","Token":"private","Password":"private","Login":"private",
            "SharePassword":"private","APIKey":"private","Comment":"private","IsSecured":true,
            "Headers":{"Authorization":"private"},"Unexpected":"private","ResultURL":"https://cdn.invalid/p?key=private",
            "Library":"abc","TTL":1.5,"TTLUnit":1,"Folder":"screenshots","OneShot":true,
            "Direct":true,"ShowMetadata":false,"LegacyWebDAV":true,"UseExtension":true
        }));
        let template = service.template(&p);
        assert_eq!(template.field("Server"), "https://example.org/api");
        assert!(!template.json().contains("private"));
        assert!(p.json().contains("private"));
        assert!(service.missing_access(&template).is_some());
        assert_eq!(service.template(&template).0, template.0);
        match service {
            Hosted::Hastebin => assert_eq!(template.0["RequireToken"], true),
            Hosted::Seafile => assert_eq!(template.0["RequirePassword"], true),
            Hosted::Plik => {
                assert_eq!(template.0["IsSecured"], true);
                assert_eq!(media::plik_ttl(&template.0).unwrap(), 5400)
            }
            Hosted::OwnCloud => assert_eq!(template.0["LegacyWebDAV"], true),
            Hosted::Pomf => assert_eq!(template.field("ResultURL"), "https://cdn.invalid/p"),
            Hosted::Chevereto => assert_eq!(template.0["RequireQuery"], true),
            Hosted::Immich => assert_eq!(template.0["ShowMetadata"], false),
            _ => unreachable!(),
        }
        let file = dir.path().join(format!("{}.json", service.name()));
        template.export(&file).unwrap();
        let (cfg, _) = crate::config::Config::default().import(&file).unwrap();
        assert_eq!(cfg.profiles[0].0, template.0);
        assert!(!cfg.auto);
    }
}

#[test]
fn incomplete_templates_and_invalid_syntax_do_not_start_uploads() {
    let (listener, server) = local();
    listener.set_nonblocking(true).unwrap();
    for (host, settings) in [
        (Hosted::Hastebin, json!({"RequireToken":true})),
        (Hosted::Hastebin, json!({"Syntax":"rs/other"})),
        (Hosted::Pomf, json!({"RequireQuery":true})),
        (
            Hosted::Chevereto,
            json!({"APIKey":"demo","RequireQuery":true}),
        ),
        (Hosted::Plik, json!({"IsSecured":true,"APIKey":"demo"})),
        (
            Hosted::Seafile,
            json!({"Library":"abc","Token":"demo","Share":true,"RequirePassword":true}),
        ),
    ] {
        let mut p = Profile(settings);
        p.0["Server"] = server.as_str().into();
        p.0["RustXService"] = host.name().into();
        assert!(
            host.send(
                &Client::builder()
                    .timeout(std::time::Duration::from_secs(2))
                    .build()
                    .unwrap(),
                &p,
                Source::Text("sample", None)
            )
            .is_err()
        );
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn protected_fields_and_invalid_server_paths() {
    let input = json!({"OwnCloudHost":"https://server.example.org","OwnCloudUsername":"demo","OwnCloudPassword":"$DPAPIEncrypted$abc",
        "OwnCloudAutoExpire":true,"OwnCloudExpiryTime":0,
        "SeafileAPIURL":"files.example.org","SeafileAuthToken":"$DPAPIEncrypted$def","SeafileSharePassword":"$DPAPIEncrypted$ghi",
        "SeafileIsLibraryEncrypted":true,"SeafileEncryptedLibraryPassword":"sensitive",
        "HastebinCustomDomain":"https://hastebin.com"});
    let accounts = Hosted::accounts(&input, false).collect::<Vec<_>>();
    assert_eq!(accounts.len(), 2);
    for (_, profile) in &accounts {
        assert!(!profile.json().contains("DPAPIEncrypted"));
        assert!(!profile.json().contains("sensitive"));
    }
    assert!(expiry(&accounts[0].1).is_err());
    assert_eq!(accounts[1].1.0["RequirePassword"], true);
    for server in [
        "http://cloud.example.org",
        "https://u@cloud.example.org",
        "file:///tmp",
        "https://cloud.example.org/?token=x",
    ] {
        assert!(
            Hosted::OwnCloud
                .endpoint(&Profile(json!({"Server":server})))
                .is_err()
        );
    }
    assert!(folder(&Profile(json!({"Folder":"a/../b"}))).is_err());
}

#[test]
fn immich_uses_the_same_origin_for_media_and_optional_share() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("test.png");
    std::fs::write(&path, b"image data").unwrap();
    for suffix in ["", "/api", "/api/assets/"] {
        let (socket, base) = local();
        let share = suffix == "/api";
        let server = mock(
            socket,
            if share {
                vec![
                    r#"{"id":"asset-1"}"#.into(),
                    r#"{"key":"example_link"}"#.into(),
                ]
            } else {
                vec![r#"{"id":"asset-1"}"#.into()]
            },
        );
        let p = Profile(
            json!({"RustXService":"Immich","Server":format!("{base}/photos-app{suffix}"),"APIKey":"sample","Share":share,"AllowDownload":false}),
        );
        let sent = upload::send(&p, Source::File(&path, Some("demo.png"))).unwrap();
        let calls = server.join().unwrap();
        assert!(calls[0].starts_with("POST /photos-app/api/assets "));
        assert!(calls[0].contains("name=\"assetData\"; filename=\"demo.png\""));
        assert!(calls[0].contains("image data"));
        for req in &calls {
            assert!(req.to_ascii_lowercase().contains("x-api-key: sample"));
        }
        if share {
            assert_eq!(sent.url, format!("{base}/photos-app/share/example_link"));
            assert!(calls[1].starts_with("POST /photos-app/api/shared-links "));
            let body: Value =
                serde_json::from_str(calls[1].split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(body["assetIds"], json!(["asset-1"]));
            for field in ["allowUpload", "allowDownload", "showMetadata"] {
                assert_eq!(body[field], false);
            }
        } else {
            assert_eq!(sent.url, format!("{base}/photos-app/photos/asset-1"));
        }
    }
}

#[test]
fn plik_sends_metadata_before_content_and_uses_assigned_file_name() {
    let (socket, base) = local();
    let server=mock(socket,vec![r#"{"id":"session-1","protectedByPassword":true,"oneShot":true,"uploadToken":"once","files":{"0":{"id":"result_1","fileName":"note two.txt"}}}"#.into(),"{}".into()]);
    let p = Profile(
        json!({"RustXService":"Plik","Server":format!("{base}/plik/"),"APIKey":"sample","IsSecured":true,"Login":"demo","Password":"testing","Comment":"short","TTL":1.5,"TTLUnit":1,"OneShot":true,"Removable":true}),
    );
    let sent = upload::send(&p, Source::Text("sample body", Some("a #.txt"))).unwrap();
    assert_eq!(
        sent.url,
        format!("{base}/plik/file/session-1/result_1/note%20two.txt")
    );
    let calls = server.join().unwrap();
    assert!(calls[0].starts_with("POST /plik/upload "));
    assert!(!calls[0].to_ascii_lowercase().contains("x-uploadtoken"));
    let meta: Value = serde_json::from_str(calls[0].split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(
        meta["files"]["0"],
        json!({"fileName":"a #.txt","fileType":"text/plain","fileSize":11})
    );
    assert_eq!(meta["ttl"], 5400);
    assert_eq!(meta["oneShot"], true);
    assert_eq!(meta["login"], "demo");
    assert_eq!(meta["comments"], "short");
    assert!(calls[1].starts_with("POST /plik/file/session-1/result_1/a%20%23.txt "));
    assert!(
        calls[1]
            .to_ascii_lowercase()
            .contains("x-uploadtoken: once")
    );
    assert!(calls[1].contains("sample body"));
    assert!(!calls[1].contains("testing"));
    assert!(
        calls[1]
            .to_ascii_lowercase()
            .contains("authorization: basic ")
    );
    for req in calls {
        assert!(req.to_ascii_lowercase().contains("x-pliktoken: sample"));
    }
}
#[test]
fn plik_does_not_drop_link_protection_or_follow_untrusted_ids() {
    let settings = json!({"PlikSettings":{"URL":"https://test.invalid","APIKey":"token","IsSecured":true,"Login":"demo","Password":"$DPAPIEncrypted$abc","TTLUnit":3},"ImmichURL":"https://media.invalid/api","ImmichAPIKey":"$DPAPIEncrypted$abc","ImmichAutoCreateShareableLink":true});
    let accounts = Hosted::accounts(&settings, false).collect::<Vec<_>>();
    assert_eq!(accounts.len(), 2);
    for (provider, p) in accounts {
        assert!(!p.json().contains("DPAPIEncrypted"));
        match provider {
            Hosted::Immich => {
                assert!(!p.supports("text"));
                assert_eq!(p.0["Share"], true);
                assert_eq!(p.field("APIKey"), "");
            }
            Hosted::Plik => {
                assert!(upload::send(&p, Source::Text("test", None)).is_err());
                assert_eq!(p.field("Password"), "");
                assert_eq!(p.0["IsSecured"], true);
            }
            _ => panic!("Unexpected provider"),
        }
    }
    let (socket, base) = local();
    let server=mock(socket,vec![r#"{"id":"../unsafe","uploadToken":"once","files":{"0":{"id":"file","fileName":"a.txt"}}}"#.into()]);
    let p = Profile(json!({"RustXService":"Plik","Server":base,"APIKey":"token"}));
    assert!(upload::send(&p, Source::Text("test", None)).is_err());
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn plik_expiry_matches_the_sharex_time_units() {
    for (provider, key) in [
        (Hosted::Plik, "IsSecured"),
        (Hosted::Plik, "OneShot"),
        (Hosted::Immich, "AllowDownload"),
    ] {
        let profile = Profile(json!({"Server":"https://example.invalid", (key):"false"}));
        assert!(provider.endpoint(&profile).is_err());
        let insecure = Profile(json!({"Server":"http://example.invalid"}));
        assert!(provider.endpoint(&insecure).is_err());
    }
    for (unit, seconds) in [(0, 172800), (1, 7200), (2, 120), (3, -1)] {
        assert_eq!(
            media::plik_ttl(&json!({"TTLUnit":unit,"TTL":2})).unwrap(),
            seconds
        );
    }
    assert_eq!(media::plik_ttl(&json!({})).unwrap(), 1800);
    for settings in [
        json!({"TTLUnit":4}),
        json!({"TTLUnit":"days"}),
        json!({"TTL":0}),
        json!({"TTL":-1}),
        json!({"TTL":1e15}),
    ] {
        assert!(media::plik_ttl(&settings).is_err());
    }
}

#[test]
fn plik_requires_confirmation_before_sending_protected_content() {
    for (password, once) in [(true, false), (false, true), (false, false)] {
        let (socket, base) = local();
        let reply =
            r#"{"id":"id","uploadToken":"once","files":[{"id":"file","fileName":"demo.txt"}]}"#;
        let mut replies = vec![reply.into()];
        let allowed = !password && !once;
        if allowed {
            replies.push("{}".into());
        }
        let server = mock(socket, replies);
        let p = Profile(
            json!({"RustXService":"Plik","Server":base,"APIKey":"token","IsSecured":password,"Login":"demo","Password":"testing","OneShot":once}),
        );
        let sent = upload::send(&p, Source::Text("private content", Some("demo.txt")));
        let calls = server.join().unwrap();
        assert_eq!(sent.is_ok(), allowed);
        assert_eq!(calls.len(), if allowed { 2 } else { 1 });
        assert!(!calls[0].contains("private content"));
        if !password {
            assert!(!calls[0].contains("testing"));
        }
    }
}

#[test]
fn immich_distinguishes_a_missing_share_key_from_a_failed_upload() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("clip.mp4");
    std::fs::write(&path, b"video data").unwrap();
    let (socket, base) = local();
    let server = mock(
        socket,
        vec![
            r#"{"id":"asset-1"}"#.into(),
            r#"{"key":"../unsafe"}"#.into(),
        ],
    );
    let p = Profile(
        json!({"RustXService":"Immich","Server":base,"APIKey":"demo","Share":true,"ShowMetadata":true}),
    );
    let error = upload::send(&p, Source::File(&path, None)).err().unwrap();
    assert_eq!(error.to_string(), share_failed());
    let calls = server.join().unwrap();
    assert!(calls[0].contains("video/mp4"));
    assert!(calls[1].contains(r#""showMetadata":true"#));
}
