use super::*;
pub fn run(open: Task<Result<(AnyWindowHandle, Entity<Shell>)>>, cx: &mut App) {
    cx.spawn(async move|cx|{
        let (window,shell)=open.await.unwrap();
        shell.update(cx,|s,_|{
            s.config.folder="Pictures/RustX".into();
            if !std::env::args().any(|a|a=="--system"){
                s.config.language=if i18n::russian(){i18n::Language::Russian}else{i18n::Language::English};
            }
        });
        let (width,height)=if std::env::args().any(|a|a=="--tall"){(610.,1440.)}else if std::env::args().any(|a|a=="--compact"){(590.,450.)}else{(824.,568.)};
        window.update(cx,|_,w,_|w.resize(size(px(width),px(height)))).unwrap();
        cx.background_executor().timer(Duration::from_millis(250)).await;
        if std::env::args().any(|a|a=="--measure"){
            cx.background_executor().timer(Duration::from_secs(3)).await;
        }
        for (page,name) in [(Page::Capture,"empty"),(Page::Capture,"home"),(Page::Capture,"pinmenu"),(Page::Settings,"pinsettings"),(Page::Settings,"clicks"),(Page::Settings,"guides"),(Page::Settings,"mouse"),(Page::Settings,"tool-order"),(Page::Capture,"recording"),(Page::Capture,"follow-recording"),(Page::Capture,"paused"),(Page::Capture,"discard"),(Page::Capture,"series"),(Page::Servers,"servers"),(Page::Servers,"providers"),(Page::Servers,"imageshack"),(Page::Servers,"puush"),(Page::Servers,"flickr"),(Page::Servers,"upaste"),(Page::Servers,"privatebin"),(Page::Capture,"pb-link"),(Page::Capture,"auto-scroll"),(Page::Servers,"sul"),(Page::Servers,"lobfile"),(Page::Servers,"imgfish"),(Page::Servers,"transfer-sh"),(Page::Servers,"vgy"),(Page::Servers,"uguu"),(Page::Servers,"gcs"),(Page::Servers,"box"),(Page::Servers,"cloud-export"),(Page::Servers,"shared-folder"),(Page::Servers,"sftp"),(Page::Servers,"ftps"),(Page::Servers,"ftp"),(Page::Servers,"s3"),(Page::Servers,"b2"),(Page::Servers,"azure"),(Page::Servers,"pushbullet"),(Page::Servers,"youtube"),(Page::Servers,"pastebin"),(Page::Servers,"paste-ee"),(Page::Servers,"paste2"),(Page::Servers,"one-time"),(Page::Servers,"owncloud"),(Page::Servers,"nextcloud"),(Page::Servers,"seafile"),(Page::Servers,"plik"),(Page::Servers,"immich"),(Page::Servers,"host-export"),(Page::Servers,"pomf"),(Page::Servers,"chevereto"),(Page::Servers,"hastebin"),(Page::Servers,"draft"),(Page::Servers,"response"),(Page::Servers,"prompt"),(Page::Servers,"options"),(Page::Servers,"output-box"),(Page::Settings,"settings"),(Page::Settings,"shortcuts"),(Page::Settings,"workflow"),(Page::Settings,"routes"),(Page::Settings,"recorder"),(Page::Settings,"nvenc"),(Page::Settings,"amf"),(Page::Settings,"qsv"),(Page::Settings,"x265"),(Page::Settings,"gif-palette"),(Page::Settings,"gif-single"),(Page::Settings,"follow-window"),(Page::Settings,"record-audio"),(Page::Tools,"tools"),(Page::Tools,"inspect"),(Page::Tools,"toolbars"),(Page::Tools,"resize"),(Page::Tools,"watermark"),(Page::Tools,"ico"),(Page::Tools,"convert"),(Page::Tools,"split"),(Page::Tools,"trim"),(Page::Tools,"contact"),(Page::Capture,"clipboard"),(Page::Capture,"text-draft"),(Page::Capture,"text-confirm"),(Page::Capture,"clipimage"),(Page::Capture,"batch-empty"),(Page::Capture,"batch"),(Page::Capture,"batch-done"),(Page::Capture,"targets"),(Page::Capture,"links"),(Page::Capture,"share-url"),(Page::Capture,"one-time-result"),(Page::Settings,"link-settings"),(Page::Settings,"upload-shortcut"),(Page::Settings,"file-rules"),(Page::Capture,"url-input"),(Page::Capture,"url-progress"),(Page::Settings,"folders"),(Page::Settings,"folder-confirm")]{
            shell.update(cx,|s,cx|{
                if name=="prompt"{assert!(s.response_test.as_ref().unwrap().output.is_none());}
                s.page=page;
                if name=="settings" {
                    assert!(s.config.close_to_tray);
                    assert!(!s.start_with_windows && !startup::enabled().unwrap());
                    s.set_startup(true,cx);
                    assert!(s.start_with_windows && startup::enabled().unwrap());
                    if width<700. {
                        s.set_startup(false,cx);
                    }
                } else if name=="shortcuts" {
                    s.set_startup(false,cx);
                    assert!(!s.start_with_windows && !startup::enabled().unwrap());
                }
                s.window_panel=(name=="inspect").then(view::WindowPanel::demo);
                s.bar_editor=name=="toolbars";
                if s.photos.is_some(){s.close_photos(cx);}
                if let Some(kind)=match name{
                    "resize"=>Some(photos::Kind::Resize),
                    "watermark"=>Some(photos::Kind::Mark),
                    "ico"=>Some(photos::Kind::Icon),
                    "split"=>Some(photos::Kind::Split),
                    "convert"=>Some(photos::Kind::Convert),
                    _=>None,
                }{s.photos=Some(view::Photos::demo(kind,&s.config));}
                if s.trim.is_some(){s.close_trim(cx);}
                if matches!(name,"trim"|"contact"){s.trim=Some(view::Trim::demo(s.config.snapshot(None),name=="contact"));}
                if name=="folders"{
                    s.inbox.page=true;
                    let mut first=watch::Rule::new(r"D:\Projects\Screenshots".into());
                    first.enabled=true;
                    first.recursive=true;
                    first.server=Some(0);
                    s.inbox.ready[0]=true;
                    let mut second=watch::Rule::new(r"D:\Projects\Deliverables\A long project folder name with nested directories\Review".into());
                    second.mask="*.pdf;*.zip".into();
                    s.config.watches=vec![first,second];
                    s.inbox.preview(s.config.snapshot(None));
                }
                if name=="folder-confirm"{s.inbox.confirm=Some((0,true))}
                s.download=matches!(name,"url-input"|"url-progress").then(||view::DownloadForm::demo(s.config.snapshot(None),name=="url-progress"));
                s.pin_settings=name=="pinsettings";s.click_settings=name=="clicks";
                s.guide_settings=matches!(name,"guides"|"mouse"|"tool-order");
                s.guide_tool=(name=="tool-order").then_some(2);
                s.config.guides.toolbar_position=(name=="tool-order").then_some((480,80));
                s.config.tool_layout=if name=="tool-order"{
                    region::ToolLayout::import(&serde_json::json!({"ToolbarItems":[{"Id":"RegionRectangle","Hotkey":"Tab"},{"Id":"RegionFreehand"},{"Id":"Arrow","Hotkey":"A","BeginGroup":true,"SecondaryHotkey":"NumPad5"},{"Id":"Highlight","IsVisible":false}]}),&mut 0)
                }else{None};
                s.guide_button=(name=="mouse").then_some(2);
                if name=="mouse" {
                    s.config.guides.buttons=[Some(region::Click::RemoveShapeCancelCapture),None,Some(region::Click::SwapToolType),Some(region::Click::CaptureSelection)];
                } else {
                    s.config.guides.buttons=[None;4];
                }
                s.link_settings=name=="link-settings";
                s.file_form=(name=="file-rules").then(||view::FileForm::demo(&s.config));
                s.sheet=matches!(name,"links"|"share-url"|"pb-link"|"one-time-result").then(||{
                    if name=="pb-link"{let sample=links::Link{url:"https://paste.example.org/?0123456789abcdef#1thX6LZfHDZZKUs92febYZhYRcXddmzfzF2NvTkPNE".into(),..Default::default()};return links::Sheet::new(Arc::new(sample),&s.config.after)} if name=="one-time-result"{
                        let sample=links::Link{url:"https://onetimesecret.com/secret/sample".into(),..Default::default()};
                        return links::Sheet::new(Arc::new(sample),&s.config.after)
                    }
                    let mut link=links::Link::sample();
                    if width<600.{
                        link.short=None;
                        link.issue=true;
                        link.url.push_str(&"x".repeat(900));
                        link.path=Some(format!("{}.png","Image".repeat(40)).into());
                    }
                    let mut sheet=links::Sheet::new(Arc::new(link),&s.config.after);
                    if name=="links"{
                        let sharer=Arc::new(config::Profile(serde_json::json!({"RequestURL":"https://hooks.example.org/notify","DestinationType":"URLSharingService","Body":"JSON"})));
                        s.config.profiles.push(sharer.clone());
                        sheet.template="[![]($thumbnailurl)]($url)".into();
                        sheet.sharer=Some(links::ShareVia::Profile(sharer));
                    } else {
                        sheet.template="$url".into();
                        sheet.choose(Some(links::ShareVia::Service(sharing::Service::Reddit)),&s.config);
                        sheet.choose_service=true;
                    }
                    sheet
                });
                s.pin_menu=(name=="pinmenu").then(||s.config.keys[0].clone());
                s.prompt=matches!(name,"prompt"|"options"|"output-box").then(||view::Prompt::demo(name));
                s.clear_review(cx);
                s.batch=match name{
                    "batch-empty"=>Some(batch::Queue::new(s.config.snapshot(None))),
                    "batch"|"batch-done"=>Some(batch::Queue::preview(s.config.snapshot(None),name=="batch-done",width<700.)),
                    _=>None,
                };
                s.text_draft=None;
                if matches!(name,"text-draft"|"text-confirm"){
                    s.config.text=Some(5);
                    s.text_draft=Some(view::Draft::demo(s.config.snapshot(None),name=="text-confirm"));
                }
                if matches!(name,"clipboard"|"clipimage"){
                    s.config.text=Some(5);
                    let content=if name=="clipboard"{
                        transfer::Content::Text("Sample clipboard text\n\n".repeat(220))
                    }else{
                        let png=std::fs::read("target/home.png").unwrap();
                        let source=image::load_from_memory(&png).unwrap();
                        transfer::Content::Picture{png,preview:editor::render(source.thumbnail(640,320).into_rgba8()),width:source.width(),height:source.height()}
                    };
                    s.review=Some(transfer::Review::new(content,s.config.snapshot(None)));
                }
                s.recording=recording::Controls::preview(name);
                s.auto_scroll=(name=="auto-scroll").then(Default::default);s.series=(name=="series").then(Default::default);
                s.config.series_region=(name=="settings").then_some(Rect{x:-1920,y:0,w:1920,h:1080});
                s.config.interval=if name=="settings"{86400.0}else{3.0};
                s.status=match name{
                    "clipboard"|"clipimage"=>tr!("Review the contents and destination before sending","Проверьте содержимое и сервер перед отправкой"),
                    "batch"=>tr!("Check files and servers before sending","Проверьте файлы и серверы перед отправкой"),
                    "batch-done"=>tr!("Uploaded 2 of 4 · check remaining files","Отправлено 2 из 4 · проверьте оставшиеся файлы"),
                    "series"=>tr!("Timed captures · Esc to stop", "Серия снимков · Esc для остановки"),
                    "recording"=>tr!("Recording in progress","Идёт запись"),
                    "paused"|"discard"=>tr!("Recording paused","Запись приостановлена"),
                    _=>""
                }.into();
                s.job_group=(name=="shortcuts").then_some(1);
                s.workflow_key=match name{"workflow"|"routes"=>Some(0),"recorder"|"nvenc"|"amf"|"qsv"|"x265"|"gif-palette"|"gif-single"|"follow-window"=>Some(3),_=>None};
                if name=="follow-window"{s.config.keys[3].job="ScreenRecorderGIFFollowWindow".into();}
                if name=="record-audio"{
                    s.workflow_key=Some(3);
                    s.config.keys[3].job="ScreenRecorder".into();
                    s.inputs=vec!["Microphone (USB Audio)".into(), "Line In (High Definition Audio Device)".repeat(4)];
                    s.config.keys[3].workflow.audio=Some(workflow::AudioInput::DirectShow(s.inputs[0].clone()));
                }else {
                    s.inputs.clear();
                    s.config.keys[3].workflow.audio=None;
                }
                if matches!(name,"gif-palette"|"gif-single"){s.config.keys[3].job="ScreenRecorderGIF".into();}
                s.config.keys[3].workflow.encoding=match name {
                    "gif-palette"=>recording::Encoding::from_sharex(&serde_json::json!({"GIFStatsMode":1,"GIFDither":1,"GIFBayerScale":2})),
                    "gif-single"=>recording::Encoding::from_sharex(&serde_json::json!({"GIFStatsMode":2,"GIFDither":3})),
                    "nvenc"=>recording::Encoding::from_sharex(&serde_json::json!({"VideoCodec":6,"NVENC_Preset":"p4","NVENC_Tune":"ll","NVENC_Bitrate":8000})),
                    "amf"=>recording::Encoding::from_sharex(&serde_json::json!({"VideoCodec":"h264_amf","AMF_Usage":5,"AMF_Quality":1,"AMF_Bitrate":12345})),
                    "qsv"=>recording::Encoding::from_sharex(&serde_json::json!({"VideoCodec":9,"QSV_Preset":0,"QSV_Bitrate":6000})),
                    "x265"=>recording::Encoding::from_sharex(&serde_json::json!({"VideoCodec":1,"x264_Preset":"ultrafast","x264_CRF":24})),
                    _=>Default::default(),
                };
                if name=="gif-single" {
                    s.config.keys[3].workflow.encoding.gif_width=Some(recording::encoding::GifWidth::Original);
                }
                s.edit_route=(name=="routes").then_some(1);
                if name=="routes"{
                    if width>=800. {
                        Arc::make_mut(&mut s.config.profiles[0]).0["Name"]="Screenshots".into();
                        Arc::make_mut(&mut s.config.profiles[2]).0["Bucket"]="recordings".into();
                    }
                    assert!(s.config.set_route(0,0,Some(0)));
                    assert!(s.config.set_route(0,1,Some(2)));
                    assert!(s.config.set_route(0,2,Some(5)));
                    assert!(!s.config.set_route(0,1,Some(1)));
                    let plan=s.config.snapshot(Some(&s.config.keys[0]));
                    assert_eq!((plan.image,plan.file,plan.text),(Some(0),Some(2),Some(5)));
                }
                if name=="upload-shortcut"{
                    s.workflow_key=Some(3);
                    s.config.keys[3].job="FileUpload".into();
                }
                if name=="home"{
                    for (n,ext) in [(1,"png"),(2,"mp4"),(3,"gif"),(4,"png")]{
                        s.config.history.push(Entry{related:if n==1{upload::Related{remote:None,short:None,thumbnail:Some("https://example.org/thumb".into()),deletion:Some("https://example.org/remove".into())}}else{Default::default()},path:format!("RustX_2026-12-26_15-2{n}-16.405.{ext}").into(),url:(n==1).then(||"https://example.org/1".into()),when:format!("26.12  15:2{n}")});
                    }
                }
                if name=="targets"{
                    s.sources=Some((vec![native::CaptureSource::Display(Rect{x:0,y:0,w:1920,h:1080}), native::CaptureSource::Window{handle:0,pid:0,title:"Example window · ".repeat(18)}],s.config.snapshot(None)));
                }
                s.new_server=name=="providers";
                if matches!(name,"imageshack"|"puush"|"flickr"|"sul"|"lobfile"|"imgfish"|"transfer-sh"|"vgy"|"uguu") {
                    use hosted::PublicHost::*;
                    s.new_template=Some(view::Template::Public(match name {
                        "imageshack"=>ImageShack, "flickr"=>Flickr, "puush"=>Puush, "sul"=>Sul, "lobfile"=>Lithiio, "imgfish"=>ImgFish, "vgy"=>Vgyme, "uguu"=>Uguu, _=>Transfersh,
                    }));
                    s.open_profile=Some(s.config.profiles.len());
                }
                if matches!(name,"box"|"gcs"|"cloud-export"){
                    s.new_template=Some(match name{"box"=>view::Template::BoxStorage,"cloud-export"=>view::Template::Dropbox,_=>view::Template::GoogleCloudStorage});
                    s.open_profile=Some(s.config.profiles.len());
                }
                if name=="shared-folder"{
                    s.new_template=Some(view::Template::SharedFolder);
                    s.open_profile=Some(s.config.profiles.len());
                }
                if let Some(template)=match name {
                    "b2"=>Some(view::Template::BackblazeB2),
                    "azure"=>Some(view::Template::AzureStorage),
                    "pushbullet"=>Some(view::Template::Pushbullet),
                    "youtube"=>Some(view::Template::YouTube),
                    "pastebin"=>Some(view::Template::Paste(hosted::PasteHost::Pastebin)),
                    "paste-ee"=>Some(view::Template::Paste(hosted::PasteHost::PasteEe)),
                    "upaste"=>Some(view::Template::Paste(hosted::PasteHost::Upaste)), "privatebin"=>Some(view::Template::Paste(hosted::PasteHost::PrivateBin)), "one-time"=>Some(view::Template::Paste(hosted::PasteHost::OneTimeSecret)),
                    "paste2"=>Some(view::Template::Paste(hosted::PasteHost::Paste2)),
                    "sftp"=>Some(view::Template::Sftp),
                    "ftps"=>Some(view::Template::Ftps),
                    "ftp"=>Some(view::Template::Ftp),
                    "s3"=>Some(view::Template::S3),
                    "owncloud"=>Some(view::Template::OwnCloud),
                    "nextcloud"=>Some(view::Template::Nextcloud),
                    "seafile"=>Some(view::Template::Seafile),
                    "plik"=>Some(view::Template::Plik),
                    "immich"|"host-export"=>Some(view::Template::Immich),
                    "pomf"=>Some(view::Template::Pomf),
                    "chevereto"=>Some(view::Template::Chevereto),
                    "hastebin"=>Some(view::Template::Hastebin),
                    _=>None,
                }{
                    s.new_template=Some(template);
                    s.open_profile=Some(s.config.profiles.len());
                }
                if name=="draft"{s.open_profile=Some(0)}
                if name=="response"{s.response_test=Some(view::ResponseTest::default())}
                if name=="servers"{
                    s.config.profiles.push(config::Profile(serde_json::json!({"RequestURL":"https://upload.example.org","Name":"A long custom uploader ".repeat(20),"Body":"MultipartFormData"})).into());
                    s.config.profiles.push(config::Profile(serde_json::json!({"Protocol":"SFTP","Host":"storage.example.org","Name":"Archive"})).into());
                    s.config.profiles.push(config::Profile(serde_json::json!({"Endpoint":"s3.amazonaws.com","Bucket":"images","SetPublicACL":true})).into());
                    s.config.image=Some(0);
                    s.config.profiles.push(config::Profile(serde_json::json!({"RequestURL":"https://short.example.org","DestinationType":"URLShortener","Name":"Short links","Body":"JSON"})).into());
                    s.config.profiles.swap(3,1);
                    s.config.shortener=Some(1);
                    s.config.profiles.push(config::Profile(serde_json::json!({"RustXService":"GoogleDrive","Name":"Drive"})).into());
                    s.config.file=Some(0);
                    s.config.profiles.push(config::Profile(serde_json::json!({"RustXService":"Hastebin","Name":"Hastebin","Server":"https://paste.example.org"})).into());
                }
                cx.notify()
            });
            if shell.update(cx,|s,_|s.photos.is_some()){
                window.update(cx,|_,w,cx|w.draw(cx).clear(cx)).unwrap();
                for _ in 0..100{
                    if shell.update(cx,|s,_|s.photos.as_ref().unwrap().ready()){break}
                    cx.background_executor().timer(Duration::from_millis(20)).await;
                }
                shell.update(cx,|s,_|assert!(s.photos.as_ref().unwrap().ready(),"{name} {}",s.status));
            }
            if matches!(name,"upaste"|"privatebin"|"one-time"|"paste2"|"pastebin"|"paste-ee"|"sftp"|"ftps"|"ftp"|"s3"|"owncloud"|"nextcloud"|"seafile"|"plik"|"immich"|"host-export"|"pomf"|"chevereto"|"hastebin"){
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    shell.update(cx,|s,cx|{
                        let Some((_,view::ProfileFields::Hosted(form)))=&mut s.draft else {panic!("Expected self-hosted profile")};
                        form.exercise(w,cx);
                        cx.notify();
                    });
                    if name=="host-export"{
                        shell.update(cx,|s,cx|{
                            let Some((_,view::ProfileFields::Hosted(f)))=&mut s.draft else {unreachable!()};
                            f.set_export_options(true);
                            cx.notify();
                        });
                    }
                }).unwrap();
            }
            if matches!(name,"imageshack"|"puush"|"flickr"|"sul"|"lobfile"|"imgfish"|"transfer-sh"|"vgy"|"uguu"){
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    shell.update(cx,|s,cx|{
                        let Some((_,view::ProfileFields::Public(form)))=&mut s.draft else {panic!("Expected public host")};
                        form.exercise(w,cx);
                        cx.notify();
                    });
                }).unwrap();
            }
            if matches!(name,"b2"|"azure"|"pushbullet"|"youtube"|"box"|"gcs"|"cloud-export"){
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    shell.update(cx,|s,cx|{
                        let Some((_,view::ProfileFields::Cloud(form)))=&mut s.draft else {panic!("Expected cloud draft")};
                        form.exercise(w,cx);
                        if name=="cloud-export"{
                            form.preview_export();
                            use view::Template::{GoogleDrive,OneDrive,Imgur,Gist};
                            for other in [GoogleDrive,OneDrive,Imgur,Gist]{
                                view::exercise_cloud_template(other,w,cx);
                            }
                        }
                        cx.notify();
                    });
                }).unwrap();
            }
            if name=="shared-folder"{
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    shell.update(cx,|s,cx|{
                        let Some((_,view::ProfileFields::Folder(form)))=&mut s.draft else {panic!("Expected folder draft")};
                        form.exercise(w,cx);
                        cx.notify();
                    });
                }).unwrap();
            }
            if name=="gif-palette" {
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    if w.scale_factor()!=1. || w.viewport_size()!=size(px(824.),px(568.)) || i18n::russian(){return}
                    let before=shell.read(cx).config.encoding;
                    for (x,expected) in [(778.,Some(5)),(423.,None),(610.,Some(2)),(778.,Some(5)),(610.,Some(2))]{
                        let position=point(px(x),px(423.));
                        w.simulate_mouse_move(position,cx);
                        w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                        w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{button:MouseButton::Left,position,click_count:1,modifiers:Default::default()}),cx);
                        w.draw(cx).clear(cx);
                        let config=&shell.read(cx).config;
                        assert_eq!(config.encoding,before);
                        assert_eq!(config.keys[3].workflow.encoding.bayer_scale,expected);
                        assert_eq!(config.snapshot(Some(&config.keys[3])).encoding.bayer_scale(),expected.unwrap_or(before.bayer_scale()));
                    }
                    eprintln!("GIF shortcut: switched Bayer scale, inherited global value and restored override");
                }).unwrap();
            }
            if name=="x265" && std::env::var_os("RUSTX_TEST_FFMPEG").is_some(){
                let clicked=window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    if w.scale_factor()!=1. || w.viewport_size()!=size(px(824.),px(568.)){return false}
                    let position=point(px(140.),px(338.));
                    w.simulate_mouse_move(position,cx);
                    w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                    w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{button:MouseButton::Left,position,click_count:1,modifiers:Default::default()}),cx);
                    assert!(shell.read(cx).encoder_probe.is_some());
                    true
                }).unwrap();
                if clicked {
                    for _ in 0..220{
                        if shell.update(cx,|s,_|s.encoder_probe.as_ref().is_some_and(view::EncoderProbe::finished)){break}
                        cx.background_executor().timer(Duration::from_millis(50)).await;
                    }
                    shell.update(cx,|s,_|assert!(s.encoder_probe.as_ref().is_some_and(view::EncoderProbe::passed)));
                    println!("Encoder button: synthetic HEVC passed");
                }
            }
            if name=="response"{
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    shell.update(cx,|s,cx|{
                        let profile=config::Profile(serde_json::json!({"RequestURL":"https://example.org/upload","URL":"{json:files[0].url}","ThumbnailURL":"{json:files[0].thumb}","DeletionURL":"{json:delete}"}));
                        let Some((_,view::ProfileFields::Json(draft)))=&s.draft else{panic!("Expected HTTP draft")};
                        draft.update(cx,|state,cx|state.set_value(profile.json(),w,cx));
                        let sample=r#"{
  "files": [
    { "url": "https://example.org/i/7a.png", "thumb": "https://example.org/t/7a.png" }
  ],
  "delete": "https://example.org/delete/example"
}"#;
                        s.response_test.as_ref().unwrap().input.as_ref().unwrap().update(cx,|state,cx|state.set_value(sample,w,cx));
                        s.parse_response(cx);
                    });
                }).unwrap();
                for _ in 0..50{
                    if !shell.update(cx,|s,_|s.busy){break}
                    cx.background_executor().timer(Duration::from_millis(20)).await;
                }
                shell.update(cx,|s,_|assert!(matches!(s.response_test.as_ref().unwrap().output,Some(Ok(_)))));
            }
            window.update(cx,|_,w,cx|{
                w.draw(cx).clear(cx);
                let image=w.render_to_image().unwrap();
                image.save(format!("target/{name}.png")).unwrap();
                if name=="share-url" && w.scale_factor()==1. && w.viewport_size()==size(px(824.),px(568.)) && !i18n::russian(){
                    let before=shell.read(cx).config.sharer;
                    let position=point(px(65.),px(255.));
                    for expanded in [false,true]{
                        w.simulate_mouse_move(position,cx);
                        w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                        w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{button:MouseButton::Left,position,click_count:1,modifiers:Default::default()}),cx);
                        w.draw(cx).clear(cx);
                        let s=shell.read(cx);
                        let sheet=s.sheet.as_ref().unwrap();
                        assert_eq!(sheet.choose_service,expanded);
                        assert_eq!(sheet.share_target(&s.config),Some(links::ShareVia::Service(sharing::Service::Reddit)));
                        assert_eq!(s.config.sharer,before);
                    }
                    eprintln!("URL sharing: opening the picker kept the result and default destination separate");
                }
                if name=="plik" && std::env::var_os("RUSTX_TEST_HOST_SAVE").is_some() {
                    let root=std::env::current_dir().unwrap().join("dist/compile-tmp/hosted-save-test");
                    assert_eq!(config::root(),root);
                    assert!(!root.exists());
                    assert_eq!(w.viewport_size(),size(px(824.),px(568.)));
                    let before=shell.read(cx).config.clone();
                    let position=point(px(770.),px(106.));
                    w.simulate_mouse_move(position,cx);
                    w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                    w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{button:MouseButton::Left,position,click_count:1,modifiers:Default::default()}),cx);
                    w.draw(cx).clear(cx);
                    assert!(shell.read(cx).draft.is_none());
                    let saved=config::Config::load().unwrap();
                    assert!(!saved.auto);
                    assert_eq!(saved.profiles.len(),before.profiles.len()+1);
                    let profile=saved.profiles.last().unwrap();
                    assert_eq!(profile.field("RustXService"),"Plik");
                    assert_eq!(profile.field("Password"),"demo-secret");
                    assert_eq!(profile.0["TTL"],1.5);
                    assert_eq!(profile.0["OneShot"],true);
                    std::fs::remove_file(root.join("config.dpapi")).unwrap();
                    std::fs::remove_dir(root).unwrap();
                    shell.update(cx,|s,cx|{
                        s.config=before;
                        s.message("",cx)
                    });
                    eprintln!("Plik profile saved and reopened from the isolated store");
                }
                if name=="routes" {
                    shell.update(cx,|s,_|{
                        s.config.keys[0].workflow.routes=None;
                        if width>=800. {
                            Arc::make_mut(&mut s.config.profiles[0]).0["Name"]="A long custom uploader ".repeat(20).into();
                            Arc::make_mut(&mut s.config.profiles[2]).0["Bucket"]="images".into();
                        }
                    });
                }
                if name=="watermark"{
                    shell.update(cx,|s,_|s.photos.as_mut().unwrap().exercise_drag());
                }
                if name=="split"{
                    shell.update(cx,|s,cx|s.photos.as_ref().unwrap().exercise(w,cx));
                }
                if name=="text-draft"{
                    shell.update(cx,|s,cx|s.text_draft.as_mut().unwrap().exercise(w,cx));
                }
                if name=="trim"||name=="contact"{
                    shell.update(cx,|s,_|s.trim.as_mut().unwrap().exercise());
                }
                if name=="file-rules"{
                    shell.update(cx,|s,cx|{
                        s.file_form.as_ref().unwrap().check_inputs(w,cx);
                        s.capture("RectangleRegion",None,cx);
                        assert!(s.file_form.is_some()&&!s.busy);
                    });
                }
                if name=="response"{
                    shell.update(cx,|s,cx|{
                        s.response_test.as_ref().unwrap().input.as_ref().unwrap().update(cx,|state,cx|{
                            state.set_value("{}",w,cx);
                            cx.emit(component::input::InputEvent::Change);
                        });
                    });
                }
            }).unwrap();
        }
        shell.update(cx,|s,cx|{
            let mut cfg=s.config.snapshot(None);
            Arc::make_mut(&mut cfg).copy_url=false;
            let sample=links::Link::sample();
            let task=links::Pending::new(cfg,None);
            s.uploaded(upload::Uploaded{url:sample.url.clone(),related:upload::Related{remote:None,
                short:sample.short.clone(),thumbnail:sample.thumb.clone(),deletion:Some("https://example.org/delete".into())
            }},task,cx);
            let last=s.last_link.as_ref().unwrap();
            assert_eq!(last.url,sample.url);
            assert_eq!(last.best(),sample.best());
            assert!(s.sheet.is_none());
            let info=last.clone();
            s.show_link(info,cx);
            let sheet=s.sheet.as_ref().unwrap();
            assert_eq!(sheet.link.format(&sheet.template).as_deref(),sample.short.as_deref());
            assert_eq!(sheet.link.thumb,sample.thumb);
        });
        if std::env::args().any(|a|a=="--measure"){
            folder_transfer(&shell,cx).await;
            view::exercise_export(&shell,cx).await;
            view::exercise_draft(&window,&shell,cx).await;
            view::exercise_photos(&window,&shell,cx).await;
        }
        view::exercise_popups(&shell,cx).await;
        view::countdown::exercise(&shell,cx).await;
        view::exercise_monitor(cx).await;
        view::exercise_network(cx).await;
        view::pixels::exercise(cx).await;
        view::darkroom::exercise(cx).await;
        view::exercise_viewer(&window,&shell,cx).await;
        view::exercise_index(&window,&shell,cx).await;
        cx.update(highlight::preview).await.unwrap();
        cx.update(region::preview_live).await.unwrap();
        cx.update(region::preview_pins).await.unwrap();
        let path="target/home.png".into();
        let input=if std::env::args().any(|a|a=="--compact"){region::Input::Effects(path,true)}else{region::Input::File(path)};
        let task=cx.update(|cx|region::select(cx,region::Finish::Save,false,false,0,Some(input),Default::default()));
        task.await.unwrap();
        cx.update(|cx|cx.quit());
    }).detach();
}

async fn folder_transfer(shell: &Entity<Shell>, cx: &mut AsyncApp) {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let root = tempfile::tempdir_in(std::env::current_dir().unwrap().join("target")).unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/upload", socket.local_addr().unwrap());
    let responder = std::thread::spawn(move || {
        let (mut client, _) = socket.accept().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut data = Vec::new();
        while !data.ends_with(b"new-body") {
            let mut buf = [0; 512];
            let n = client.read(&mut buf).unwrap();
            assert!(n > 0 && data.len() < 8192);
            data.extend_from_slice(&buf[..n]);
        }
        assert!(data.starts_with(b"POST /upload?file=masked.png "));
        assert!(!String::from_utf8_lossy(&data).contains("auto.png"));
        write!(
            client,
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nhttps://example.org/new"
        )
        .unwrap();
    });
    shell.update(cx, |s, cx| {
        s.inbox.entries.clear();
        s.config.profiles =
            vec![config::Profile(serde_json::json!({"RequestURL":url,"Body":"Binary","Parameters":{"file":"{filename}"}})).into()];
        let mut rule = watch::Rule::new(root.path().into());
        rule.files.pattern=Some("masked".into());
        rule.files.rename=Some(true);
        rule.server = Some(0);
        rule.enabled = true;
        s.config.watches = vec![rule];
        s.refresh_folders(cx);
    });
    for automatic in [false, true] {
        if automatic {
            shell.update(cx, |s, cx| {
                s.config.watches[0].automatic = true;
                s.refresh_folders(cx);
            });
        }
        for _ in 0..60 {
            if shell.update(cx, |s, _| s.inbox.ready[0]) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        assert!(shell.update(cx, |s, _| s.inbox.ready[0]));
        let path = root
            .path()
            .join(if automatic { "auto.png" } else { "review.png" });
        std::fs::write(&path, if automatic { "new-body" } else { "review-only" }).unwrap();
        for _ in 0..100 {
            if shell.update(cx, |s, _| {
                s.inbox.entries.len() == 1 + usize::from(automatic) && !s.inbox.sending
            }) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        shell.update(cx,|s,_|{
            assert_eq!(s.inbox.pending(),1);
            assert!(matches!(s.inbox.entries[0].item.state,batch::State::Ready));
            if automatic{
                assert!(matches!(&s.inbox.entries[1].item.state,batch::State::Sent(link) if link.url=="https://example.org/new" && link.remote.as_deref()==Some("masked.png")))
            }
        });
        assert!(path.exists())
    }
    responder.join().unwrap();
    shell.update(cx, |s, cx| {
        s.config.watches.clear();
        s.refresh_folders(cx);
        s.inbox.entries.clear();
    });
    eprintln!("Folder transfer: review stayed local, automatic rule sent one file to loopback");
}
