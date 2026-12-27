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
        for (page,name) in [(Page::Capture,"empty"),(Page::Capture,"home"),(Page::Capture,"pinmenu"),(Page::Settings,"pinsettings"),(Page::Settings,"guides"),(Page::Capture,"recording"),(Page::Capture,"paused"),(Page::Capture,"discard"),(Page::Capture,"series"),(Page::Servers,"servers"),(Page::Servers,"providers"),(Page::Servers,"owncloud"),(Page::Servers,"draft"),(Page::Servers,"response"),(Page::Servers,"prompt"),(Page::Servers,"options"),(Page::Settings,"settings"),(Page::Settings,"shortcuts"),(Page::Settings,"workflow"),(Page::Settings,"recorder"),(Page::Tools,"tools"),(Page::Capture,"clipboard"),(Page::Capture,"clipimage"),(Page::Capture,"batch-empty"),(Page::Capture,"batch"),(Page::Capture,"batch-done"),(Page::Capture,"targets"),(Page::Capture,"links"),(Page::Settings,"link-settings"),(Page::Settings,"upload-shortcut"),(Page::Capture,"url-input"),(Page::Capture,"url-progress")]{
            shell.update(cx,|s,cx|{
                if name=="prompt"{assert!(s.response_test.as_ref().unwrap().output.is_none());}
                s.page=page;
                s.download=matches!(name,"url-input"|"url-progress").then(||view::DownloadForm::demo(s.config.snapshot(None),name=="url-progress"));
                s.pin_settings=name=="pinsettings";
                s.guide_settings=name=="guides";
                s.link_settings=name=="link-settings";
                s.sheet=(name=="links").then(||{
                    let mut link=links::Link::sample();
                    if width<600.{
                        link.short=None;
                        link.issue=true;
                        link.url.push_str(&"x".repeat(900));
                        link.path=Some(format!("{}.png","Image".repeat(40)).into());
                    }
                    links::Sheet{link:Arc::new(link),template:"[![]($thumbnailurl)]($url)".into(),close:false}
                });
                s.pin_menu=(name=="pinmenu").then(||s.config.keys[0].clone());
                s.prompt=matches!(name,"prompt"|"options").then(||view::Prompt::demo(name=="options"));
                s.clear_review(cx);
                s.batch=match name{
                    "batch-empty"=>Some(batch::Queue::new(s.config.snapshot(None))),
                    "batch"|"batch-done"=>Some(batch::Queue::preview(s.config.snapshot(None),name=="batch-done",width<700.)),
                    _=>None,
                };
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
                s.series=(name=="series").then(Default::default);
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
                s.workflow_key=match name{"workflow"=>Some(0),"recorder"=>Some(3),_=>None};
                if name=="upload-shortcut"{
                    s.workflow_key=Some(3);
                    s.config.keys[3].job="FileUpload".into();
                }
                if name=="home"{
                    for (n,ext) in [(1,"png"),(2,"mp4"),(3,"gif"),(4,"png")]{
                        s.config.history.push(Entry{related:if n==1{upload::Related{short:None,thumbnail:Some("https://example.org/thumb".into()),deletion:Some("https://example.org/remove".into())}}else{Default::default()},path:format!("RustX_2026-12-26_15-2{n}-16.405.{ext}").into(),url:(n==1).then(||"https://example.org/1".into()),when:format!("26.12  15:2{n}")});
                    }
                }
                if name=="targets"{
                    s.sources=Some(vec![native::CaptureSource::Display(Rect{x:0,y:0,w:1920,h:1080}), native::CaptureSource::Window{handle:0,pid:0,title:"Example window · ".repeat(18)}]);
                }
                s.new_server=name=="providers";
                if name=="owncloud"{
                    s.new_template=Some(view::Template::Nextcloud);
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
            if name=="response"{
                window.update(cx,|_,w,cx|{
                    w.draw(cx).clear(cx);
                    shell.update(cx,|s,cx|{
                        let profile=config::Profile(serde_json::json!({"RequestURL":"https://example.org/upload","URL":"{json:files[0].url}","ThumbnailURL":"{json:files[0].thumb}","DeletionURL":"{json:delete}"}));
                        s.draft.as_ref().unwrap().1.update(cx,|state,cx|state.set_value(profile.json(),w,cx));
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
            s.uploaded(upload::Uploaded{url:sample.url.clone(),related:upload::Related{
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
        cx.update(region::preview_pins).await.unwrap();
        let path="target/home.png".into();
        let input=if std::env::args().any(|a|a=="--compact"){region::Input::Effects(path,true)}else{region::Input::File(path)};
        let task=cx.update(|cx|region::select(cx,region::Finish::Save,false,false,0,Some(input),Default::default()));
        task.await.unwrap();
        cx.update(|cx|cx.quit());
    }).detach();
}
