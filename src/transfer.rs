use crate::{
    Cx, Page, Shell,
    config::{Config, Profile},
    editor, native, region, upload,
};
use anyhow::{Result, ensure};
use gpui_kit::{App, ClipboardEntry, ClipboardItem, RenderImage};
use std::{
    io::{Cursor, Write},
    sync::Arc,
};

pub enum Content {
    Picture {
        png: Vec<u8>,
        preview: Arc<RenderImage>,
        width: u32,
        height: u32,
    },
    Text(String),
    Link(String),
}

impl Content {
    fn read(item: ClipboardItem, shorten: bool) -> Result<Self> {
        let mut text = String::new();
        for entry in item.entries {
            match entry {
                ClipboardEntry::String(value) => {
                    let s = value.into_text();
                    ensure!(
                        s.len() + text.len() <= 8 << 20,
                        tr!("Text exceeds 8 MB", "Текст больше 8 МБ")
                    );
                    text.push_str(&s);
                }
                ClipboardEntry::Image(img) if !shorten => {
                    let mut image = region::Input::Clipboard(img.bytes).decode()?;
                    let (width, height) = image.dimensions();
                    editor::clear_transparent(&mut image);
                    let image = image::DynamicImage::ImageRgba8(image);
                    let preview = editor::render(image.thumbnail(640, 320).into_rgba8());
                    let mut data = Cursor::new(Vec::new());
                    image.write_to(&mut data, image::ImageFormat::Png)?;
                    return Ok(Self::Picture {
                        png: data.into_inner(),
                        preview,
                        width,
                        height,
                    });
                }
                _ => {}
            }
        }
        ensure!(
            !text.is_empty(),
            tr!(
                "Copy text, an image or a file first",
                "Сначала скопируйте текст, изображение или файл"
            )
        );
        if shorten {
            upload::check_url(text.trim())?;
            Ok(Self::Link(text.trim().to_owned()))
        } else {
            Ok(Self::Text(text))
        }
    }

    pub fn route(&self, cfg: &Config) -> (&'static str, Option<usize>) {
        match self {
            Self::Text(_) => ("text", cfg.text),
            Self::Picture { .. } => ("img", cfg.image),
            Self::Link(_) => ("shorten", cfg.shortener),
        }
    }

    fn send(self, session: upload::Session, p: &Profile, cfg: &Config) -> Result<upload::Uploaded> {
        use upload::Source;
        match self {
            Self::Link(url) => Ok(upload::Uploaded {
                related: upload::Related {
                    short: Some(session.shorten(p, &url)?),
                    ..Default::default()
                },
                url,
            }),
            Self::Text(body) => {
                let name = cfg.files.remote(std::path::Path::new("text.txt"));
                session.send(p, Source::Text(&body, name.as_deref()))
            }
            Self::Picture {
                png, width, height, ..
            } => {
                let dir = &cfg.folder;
                std::fs::create_dir_all(dir)?;
                let mut file = tempfile::Builder::new()
                    .prefix("RustX-")
                    .suffix(".png")
                    .tempfile_in(dir)?;
                file.write_all(&png)?;
                drop(png);
                let name = cfg
                    .files
                    .sanitize(format!("{}.png", cfg.files.stem(Some((width, height)))));
                session.send(p, Source::File(file.path(), Some(&name)))
            }
        }
    }
}

pub struct Review {
    pub content: Content,
    pub profile: Option<Arc<Profile>>,
    pub plan: Arc<Config>,
    pub offset: usize,
}

impl Review {
    pub fn new(content: Content, plan: Arc<Config>) -> Self {
        let (kind, slot) = content.route(&plan);
        let profile = slot
            .and_then(|n| plan.profiles.get(n))
            .filter(|p| p.supports(kind))
            .cloned();
        Self {
            content,
            profile,
            plan,
            offset: 0,
        }
    }
    fn release(&self, cx: &mut App) {
        if let Content::Picture { preview, .. } = &self.content {
            cx.drop_image(preview.clone(), None);
        }
    }
    pub fn next(&mut self) {
        let candidates = &self.plan.profiles;
        let kind = self.content.route(&self.plan).0;
        let first = self
            .profile
            .as_ref()
            .and_then(|current| candidates.iter().position(|p| Arc::ptr_eq(current, p)))
            .map_or(0, |i| i + 1);
        self.profile = candidates[first..]
            .iter()
            .chain(&candidates[..first])
            .find(|p| p.supports(kind))
            .cloned();
    }
}

impl Shell {
    pub fn review_clipboard(&mut self, plan: Arc<Config>, shorten: bool, cx: &mut Cx) {
        native::show(self.window);
        let Some(item) = cx.read_from_clipboard() else {
            return self.fail(tr!("Clipboard is empty", "Буфер обмена пуст"), cx);
        };
        if !shorten {
            let paths: Vec<_> = item
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    ClipboardEntry::ExternalPaths(files) => Some(files.paths()),
                    _ => None,
                })
                .flatten()
                .cloned()
                .collect();
            if !paths.is_empty() {
                if plan.clipboard_index && paths.len() == 1 && crate::batch::local(&paths[0]) {
                    return self.run(
                        tr!("Checking folder…", "Проверяю папку…"),
                        cx,
                        move || Ok((crate::batch::accessible(&paths[0])?.is_dir(), paths)),
                        move |s, (folder, files), cx| {
                            if folder {
                                s.open_index(files[0].clone(), plan, cx)
                            } else {
                                s.review_files(files, plan, cx)
                            }
                        },
                    );
                }
                return self.review_files(paths, plan, cx);
            }
        }
        self.run(
            tr!("Preparing preview…", "Готовлю предпросмотр…"),
            cx,
            move || Content::read(item, shorten),
            move |s, content, cx| {
                s.clear_review(cx);
                s.page = Page::Capture;
                let mut content = content;
                if let Content::Text(value) | Content::Link(value) = &content
                    && upload::check_url(value.trim()).is_ok()
                    && crate::hosted::PasteHost::private_link(value.trim())
                {
                    let link = crate::links::Link {
                        url: value.trim().to_owned(),
                        time: chrono::Local::now(),
                        ..Default::default()
                    };
                    return s.show_link_with(Arc::new(link), &plan, cx);
                }
                if let Content::Text(text) = &content {
                    use crate::download::{ClipboardUrl, parse};
                    if crate::hosted::PasteHost::contains_private_link(text) {
                        return s.fail(
                            tr!(
                                "Copy one-time links individually",
                                "Копируйте одноразовые ссылки по отдельности"
                            ),
                            cx,
                        );
                    }
                    match plan.clipboard_url {
                        ClipboardUrl::Contents if parse(text).is_ok() => {
                            return s.open_download(plan, Some(text.clone()), cx);
                        }
                        ClipboardUrl::Share if upload::check_url(text.trim()).is_ok() => {
                            let link = crate::links::Link {
                                url: text.trim().into(),
                                time: chrono::Local::now(),
                                ..Default::default()
                            };
                            return s.show_link_with(Arc::new(link), &plan, cx);
                        }
                        ClipboardUrl::Shorten if upload::check_url(text.trim()).is_ok() => {
                            content = Content::Link(text.trim().to_owned())
                        }
                        _ => {}
                    }
                }
                s.review = Some(Review::new(content, plan));
                s.message(
                    tr!(
                        "Review the contents and destination before sending",
                        "Проверьте содержимое и сервер перед отправкой"
                    ),
                    cx,
                );
            },
        )
    }

    pub fn clear_review(&mut self, cx: &mut Cx) {
        if let Some(review) = self.review.take() {
            review.release(cx);
        }
    }

    pub fn send_review(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(review) = self.review.as_ref() else {
            return;
        };
        let profile = review
            .profile
            .as_ref()
            .filter(|p| {
                self.config
                    .profiles
                    .iter()
                    .any(|current| Arc::ptr_eq(current, p))
            })
            .cloned();
        let Some(profile) = profile else {
            self.fail(
                tr!(
                    "Choose an available server first",
                    "Сначала выберите доступный сервер"
                ),
                cx,
            );
            return;
        };
        let review = self.review.take().unwrap();
        review.release(cx);
        let mut plan = review.plan.clone();
        if matches!(review.content, Content::Link(_)) {
            let cfg = Arc::make_mut(&mut plan);
            cfg.copy_url = true;
            cfg.after.format = None;
        }
        let task = crate::links::Pending::new(plan, None);
        let session = self.upload_session(&profile, cx);
        self.run(
            tr!("Sending…", "Отправляю…"),
            cx,
            move || review.content.send(session, &profile, &review.plan),
            move |s, uploaded, cx| s.uploaded(uploaded, task, cx),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn upload_uses_the_reviewed_text_and_one_destination() {
        let mut cfg = Config {
            profiles: vec![
                Profile(json!({"RustXService":"Hastebin","Server":"https://test.invalid"})).into(),
                Profile(json!({"RustXService":"Chevereto","Server":"https://img.invalid"})).into(),
                Profile(
                    json!({"RequestURL":"https://upload.invalid","DestinationType":"URLShortener"}),
                )
                .into(),
            ],
            text: Some(0),
            ..Default::default()
        };
        let content = Content::read(ClipboardItem::new_string("sample".into()), false).unwrap();
        let mut review = Review::new(content, cfg.snapshot(None));
        cfg.text = Some(1);
        assert!(matches!(&review.content,Content::Text(t) if t=="sample"));
        review.next();
        assert_eq!(review.profile.as_ref().unwrap().host(), "test.invalid");
        assert!(Content::read(ClipboardItem::new_string("two links".into()), true).is_err());
        assert!(
            Content::read(
                ClipboardItem::new_string("https://a.example/path".into()),
                true
            )
            .is_ok()
        );
    }

    #[test]
    fn preview_removes_hidden_color_before_encoding_and_cleans_failed_upload() {
        let mut data = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(64, 32, image::Rgba([1, 2, 3, 0]))
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        let img = gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, data.into_inner());
        let content = Content::read(ClipboardItem::new_image(&img), false).unwrap();
        let Content::Picture {
            png, width, height, ..
        } = &content
        else {
            panic!("missing image")
        };
        assert_eq!((*width, *height), (64, 32));
        assert_eq!(
            image::load_from_memory(png).unwrap().to_rgba8()[(0, 0)].0,
            [0; 4]
        );
        let dir = tempfile::tempdir().unwrap();
        assert!(
            content
                .send(
                    upload::Session::default(),
                    &Profile::default(),
                    &Config {
                        folder: dir.path().to_owned(),
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}
