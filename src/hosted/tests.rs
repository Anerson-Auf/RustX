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
fn protected_fields_and_invalid_server_paths() {
    let input = json!({"OwnCloudHost":"https://server.example.org","OwnCloudUsername":"demo","OwnCloudPassword":"$DPAPIEncrypted$abc",
        "OwnCloudAutoExpire":true,"OwnCloudExpiryTime":0,
        "SeafileAPIURL":"files.example.org","SeafileAuthToken":"$DPAPIEncrypted$def","SeafileSharePassword":"$DPAPIEncrypted$ghi",
        "SeafileIsLibraryEncrypted":true,"SeafileEncryptedLibraryPassword":"sensitive",
        "HastebinCustomDomain":"https://hastebin.com"});
    let accounts = Hosted::accounts(&input, &Value::Null).collect::<Vec<_>>();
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
