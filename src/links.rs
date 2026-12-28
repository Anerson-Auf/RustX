use crate::{
    Cx, Page, Shell,
    config::{Config, Entry, Profile},
    native, upload,
};
use gpui_kit::ClipboardItem;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc, time::Instant};

const MAX_FORMAT: usize = 2048;
const MAX_OUTPUT: usize = 32 << 10;
pub const DEFAULT: &str = "$result";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub panel: Option<bool>,
    pub shorten: Option<bool>,
    pub threshold: Option<usize>,
    pub close: Option<bool>,
    pub format: Option<String>,
}
impl Policy {
    pub fn apply(&self, cfg: &mut Policy) {
        if let Some(format) = &self.format {
            cfg.format = Some(format.clone())
        }
        cfg.panel = self.panel.or(cfg.panel);
        cfg.shorten = self.shorten.or(cfg.shorten);
        cfg.threshold = self.threshold.or(cfg.threshold);
        cfg.close = self.close.or(cfg.close);
    }
    pub fn template(&self) -> &str {
        self.format
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT)
    }
    pub fn wants_short(&self, url: &str) -> bool {
        self.shorten == Some(true)
            || self
                .threshold
                .is_some_and(|n| n > 0 && url.encode_utf16().count() > n)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Format {
    pub name: String,
    pub template: String,
}

pub fn formats(values: &[serde_json::Value], skipped: &mut usize) -> Arc<Vec<Format>> {
    let mut list = Vec::<Format>::new();
    for item in values {
        let text = item["Format"].as_str().unwrap_or_default();
        let name = item["Description"].as_str().unwrap_or_default().trim();
        if list.len() >= 32
            || !valid_format(text)
            || name.len() > 120
            || name.chars().any(char::is_control)
        {
            *skipped += 1;
            continue;
        }
        if !list.iter().any(|f| f.template == text) {
            list.push(Format {
                name: if name.is_empty() {
                    format!("ShareX {}", list.len() + 1)
                } else {
                    name.into()
                },
                template: text.into(),
            })
        }
    }
    Arc::new(list)
}

#[derive(Clone, Copy)]
enum Markup {
    Plain,
    Html,
    Brackets,
}
impl Markup {
    fn for_template(s: &str) -> Self {
        let text = s.trim_start();
        if text.starts_with("<a ") || text.starts_with("<img ") {
            Self::Html
        } else if text.starts_with('[') || text.starts_with("![") {
            Self::Brackets
        } else {
            Self::Plain
        }
    }

    fn append(self, out: &mut String, text: &str) -> Option<()> {
        if matches!(self, Self::Plain) {
            if out.len() + text.len() > MAX_OUTPUT {
                return None;
            }
            out.push_str(text);
            return Some(());
        }
        for ch in text.chars() {
            match (self, ch) {
                (Self::Html, '&') => out.push_str("&amp;"),
                (Self::Html, '"') => out.push_str("&quot;"),
                (Self::Html, '<') => out.push_str("&lt;"),
                (Self::Html, '>') => out.push_str("&gt;"),
                (Self::Html, '\'') => out.push_str("&#39;"),
                (Self::Brackets, '(') => out.push_str("%28"),
                (Self::Brackets, ')') => out.push_str("%29"),
                (Self::Brackets, '[') => out.push_str("%5B"),
                (Self::Brackets, ']') => out.push_str("%5D"),
                (Self::Brackets, '\\') => out.push_str("%5C"),
                (Self::Brackets, '<') => out.push_str("%3C"),
                (Self::Brackets, '>') => out.push_str("%3E"),
                (Self::Brackets, ' ') => out.push_str("%20"),
                _ => out.push(ch),
            }
            if out.len() > MAX_OUTPUT {
                return None;
            }
        }
        Some(())
    }
}

// Expand only tokens found in the original template. Never interpret returned URLs or filenames.
fn expand(template: &str, link: Option<&Link>) -> Option<String> {
    if template.len() > MAX_FORMAT
        || template.trim().is_empty()
        || template
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return None;
    }
    let mut out = String::new();
    let markup = Markup::for_template(template);
    let mut data = template;
    let mut has_link = false;
    while let Some(i) = data.find(['$', '%']) {
        out.push_str(&data[..i]);
        data = &data[i..];
        if data.starts_with('%') {
            let Some((token, date)) = [
                ("%mo", "%m"),
                ("%ms", "%3f"),
                ("%y", "%Y"),
                ("%d", "%d"),
                ("%h", "%H"),
                ("%m", "%M"),
                ("%s", "%S"),
            ]
            .into_iter()
            .find(|(k, _)| data.starts_with(k)) else {
                out.push('%');
                data = &data[1..];
                continue;
            };
            if let Some(l) = link {
                out.push_str(&l.time.format(date).to_string());
            }
            data = &data[token.len()..];
        } else {
            let end = data[1..]
                .find(|c: char| !c.is_ascii_alphabetic())
                .map_or(data.len(), |i| i + 1);
            let key = &data[1..end];
            data = &data[end..];
            has_link |= matches!(key, "url" | "shorturl" | "thumbnailurl" | "result");
            match key {
                "url" | "result" | "shorturl" | "thumbnailurl" | "filename" | "filenamenoext"
                | "uploadtime" => {}
                _ => return None,
            }
            if let Some(l) = link {
                let elapsed;
                let value = match key {
                    "url" => &l.url,
                    "result" => l.best(),
                    "shorturl" => l.short.as_deref()?,
                    "thumbnailurl" => l.thumb.as_deref()?,
                    "filename" => l.name_path()?.file_name()?.to_str()?,
                    "filenamenoext" => l.name_path()?.file_stem()?.to_str()?,
                    "uploadtime" => {
                        elapsed = l.elapsed?.to_string();
                        &elapsed
                    }
                    _ => unreachable!(),
                };
                markup.append(&mut out, value)?;
            }
        }
        if out.len() > MAX_OUTPUT {
            return None;
        }
    }
    out.push_str(data);
    (has_link && out.len() <= MAX_OUTPUT).then_some(out)
}
pub fn valid_format(s: &str) -> bool {
    expand(s, None).is_some()
}

pub fn presets() -> [(&'static str, &'static str, &'static str); 15] {
    let url = tr!("Address", "Адрес");
    let link = tr!("Link", "Ссылка");
    let image = tr!("Image", "Картинка");
    let linked = tr!("Linked image", "Картинка со ссылкой");
    [
        (url, tr!("Auto", "Авто"), DEFAULT),
        (url, tr!("Original", "Оригинал"), "$url"),
        (url, tr!("Short", "Короткий"), "$shorturl"),
        (url, tr!("Thumbnail", "Миниатюра"), "$thumbnailurl"),
        ("Markdown", link, "[$url]($url)"),
        ("Markdown", image, "![]($url)"),
        ("Markdown", linked, "[![]($thumbnailurl)]($url)"),
        ("BBCode", link, "[url]$url[/url]"),
        ("BBCode", image, "[img]$url[/img]"),
        ("BBCode", linked, "[url=$url][img]$thumbnailurl[/img][/url]"),
        ("HTML", link, r#"<a href="$url">$url</a>"#),
        ("HTML", image, r#"<img src="$url">"#),
        (
            "HTML",
            linked,
            r#"<a href="$url"><img src="$thumbnailurl"></a>"#,
        ),
        ("Wiki", image, "[$url]"),
        ("Wiki", linked, "[$url $thumbnailurl]"),
    ]
}

#[derive(Clone, Default)]
pub struct Link {
    pub remote: Option<String>,
    pub time: chrono::DateTime<chrono::Local>,
    pub url: String,
    pub short: Option<String>,
    pub thumb: Option<String>,
    pub path: Option<PathBuf>,
    pub elapsed: Option<u64>,
    pub issue: bool,
}
impl From<&Entry> for Link {
    fn from(e: &Entry) -> Self {
        Self {
            time: chrono::Local::now(),
            url: e.url.clone().unwrap_or_default(),
            short: e.related.short.clone(),
            thumb: e.related.thumbnail.clone(),
            path: Some(e.path.clone()),
            remote: e.related.remote.clone(),
            ..Default::default()
        }
    }
}
impl Link {
    pub fn restricted(&self) -> bool {
        crate::hosted::PasteHost::private_link(&self.url)
    }

    fn can_shorten(&self) -> bool {
        self.short.is_none() && !self.restricted() && upload::check_url(&self.url).is_ok()
    }

    fn name_path(&self) -> Option<&std::path::Path> {
        self.remote
            .as_deref()
            .map(std::path::Path::new)
            .or(self.path.as_deref())
    }
    pub fn best(&self) -> &str {
        self.short.as_deref().unwrap_or(&self.url)
    }
    pub fn format(&self, template: &str) -> Option<String> {
        expand(template, Some(self))
    }
    pub fn clipboard(&self, policy: &Policy) -> String {
        if self.restricted() {
            return self.url.clone();
        }
        self.format(policy.template())
            .unwrap_or_else(|| self.best().to_owned())
    }
    pub fn sample() -> Self {
        Self {
            time: chrono::Local::now(),
            url: "https://images.example.org/launch.png".into(),
            short: Some("https://s.example.org/k7p".into()),
            thumb: Some("https://images.example.org/thumb/launch.png".into()),
            path: Some("Launch.png".into()),
            remote: None,
            elapsed: Some(284),
            issue: false,
        }
    }
}

// Numeric profile indices keep the v0.1.49 representation on disk. A result
// holds the reviewed profile itself until the user explicitly sends the URL.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ShareVia<P = usize> {
    Profile(P),
    Service(crate::sharing::Service),
}
impl ShareVia {
    pub fn index(self) -> Option<usize> {
        match self {
            Self::Profile(i) => Some(i),
            Self::Service(_) => None,
        }
    }
    pub fn removed(self, i: usize) -> Option<Self> {
        match self {
            Self::Profile(n) if n == i => None,
            Self::Profile(n) => Some(Self::Profile(n - usize::from(n > i))),
            Self::Service(_) => Some(self),
        }
    }
    fn resolve(self, cfg: &Config) -> Option<ShareVia<Arc<Profile>>> {
        match self {
            Self::Profile(n) => cfg
                .profiles
                .get(n)
                .filter(|p| p.shares_urls())
                .cloned()
                .map(ShareVia::Profile),
            Self::Service(app) => Some(ShareVia::Service(app)),
        }
    }
}

pub struct Sheet {
    pub link: Arc<Link>,
    pub template: String,
    pub close: bool,
    pub sharer: Option<ShareVia<Arc<Profile>>>,
    pub choose_service: bool,
}
impl Sheet {
    pub fn new(link: Arc<Link>, policy: &Policy) -> Self {
        let template = if link.restricted() {
            "$url"
        } else if link.format(policy.template()).is_some() {
            policy.template()
        } else {
            DEFAULT
        };
        Self {
            link,
            template: template.to_owned(),
            close: policy.close.unwrap_or(false),
            sharer: None,
            choose_service: false,
        }
    }
    fn for_plan(link: Arc<Link>, cfg: &Config) -> Self {
        let mut sheet = Self::new(link, &cfg.after);
        sheet.choose(cfg.sharer, cfg);
        sheet
    }

    pub fn choose(&mut self, choice: Option<ShareVia>, cfg: &Config) {
        self.sharer = choice.and_then(|via| via.resolve(cfg));
        self.choose_service = false;
    }

    pub fn selected_url(&self) -> &str {
        match self.template.as_str() {
            "$thumbnailurl" => self.link.thumb.as_deref().unwrap_or(&self.link.url),
            "$shorturl" | "$result" => self.link.best(),
            _ => &self.link.url,
        }
    }

    // Keep a shortcut override tied to the exact profile the user reviewed.
    pub fn share_target(&self, current: &Config) -> Option<ShareVia> {
        if self.link.restricted() {
            return None;
        }
        match self.sharer.as_ref()? {
            ShareVia::Profile(target) => current
                .profiles
                .iter()
                .position(|p| Arc::ptr_eq(p, target))
                .map(ShareVia::Profile),
            ShareVia::Service(service) => Some(ShareVia::Service(*service)),
        }
    }
}

pub fn shortener(cfg: &Config) -> Option<&Arc<Profile>> {
    cfg.shortener
        .and_then(|n| cfg.profiles.get(n))
        .filter(|p| p.shortens_urls())
}
fn approved(plan: &Config, current: &Config) -> Option<Arc<Profile>> {
    let profile = shortener(plan)?;
    (plan.trust_shortener && current.trust_shortener && Arc::ptr_eq(profile, shortener(current)?))
        .then(|| profile.clone())
}

pub struct Pending {
    pub plan: Arc<Config>,
    pub path: Option<PathBuf>,
    pub queue: Option<usize>,
    pub started: Instant,
}
impl Pending {
    pub fn new(plan: Arc<Config>, path: Option<PathBuf>) -> Self {
        Self {
            plan,
            path,
            queue: None,
            started: Instant::now(),
        }
    }
}
impl Shell {
    pub(crate) fn uploaded(&mut self, uploaded: upload::Uploaded, task: Pending, cx: &mut Cx) {
        let mut link = Link {
            time: chrono::Local::now(),
            url: uploaded.url,
            short: uploaded.related.short,
            thumb: uploaded.related.thumbnail,
            path: task.path,
            remote: uploaded.related.remote,
            elapsed: Some(task.started.elapsed().as_millis() as u64),
            issue: false,
        };
        let plan = task.plan;
        let delete = uploaded.related.deletion;
        if link.can_shorten()
            && plan.after.wants_short(&link.url)
            && !self.batch.as_ref().is_some_and(|q| q.stopping)
        {
            if let Some(profile) = approved(&plan, &self.config) {
                let session = self.upload_session(&profile, cx);
                let full = link.url.clone();
                return self.run(
                    tr!("Shortening link…", "Сокращаю ссылку…"),
                    cx,
                    move || Ok(session.shorten(&profile, &full).ok()),
                    move |s, short, cx| {
                        link.issue = short.is_none();
                        link.short = short;
                        s.deliver(link, delete, plan, task.queue, cx)
                    },
                );
            }
            link.issue = true;
        }
        self.deliver(link, delete, plan, task.queue, cx)
    }
    fn deliver(
        &mut self,
        link: Link,
        deletion: Option<String>,
        plan: Arc<Config>,
        queue: Option<usize>,
        cx: &mut Cx,
    ) {
        if !link.restricted()
            && let Some(file) = &link.path
            && let Some(row) = self.config.history.iter_mut().find(|r| &r.path == file)
        {
            row.url = Some(link.url.clone());
            row.related = upload::Related {
                remote: link.remote.clone(),
                thumbnail: link.thumb.clone(),
                short: link.short.clone(),
                deletion,
            };
            self.save(cx);
        }
        let link = Arc::new(link);
        self.last_link = Some(link.clone());
        if let Some(i) = queue {
            let Some(q) = &mut self.batch else { return };
            q.items[i].state = crate::batch::State::Sent(link);
            return self.next_file(cx);
        }
        if plan.copy_url && !link.restricted() {
            cx.write_to_clipboard(ClipboardItem::new_string(link.clipboard(&plan.after)));
            self.message(
                tr!("Uploaded · link copied", "Загружено · ссылка скопирована"),
                cx,
            )
        } else if link.restricted() {
            self.message(tr!("Private link ready", "Закрытая ссылка готова"), cx)
        } else {
            self.message(link.best(), cx)
        }
        self.link_actions(link, &plan, cx)
    }
    pub(crate) fn link_actions(&mut self, link: Arc<Link>, plan: &Config, cx: &mut Cx) {
        if plan.after.panel == Some(true) || link.issue || link.restricted() {
            native::show(self.window);
            self.page = Page::Capture;
            self.sheet = Some(Sheet::for_plan(link.clone(), plan));
            cx.notify();
        }
        if plan.tasks.link_qr && !link.restricted() {
            self.show_qr(link.best().to_owned(), cx)
        }
    }
    pub(crate) fn show_link(&mut self, link: Arc<Link>, cx: &mut Cx) {
        self.show_sheet(Sheet::for_plan(link, &self.config), cx)
    }
    pub(crate) fn show_link_with(&mut self, link: Arc<Link>, plan: &Config, cx: &mut Cx) {
        self.show_sheet(Sheet::for_plan(link, plan), cx)
    }
    fn show_sheet(&mut self, sheet: Sheet, cx: &mut Cx) {
        let message = if sheet.link.restricted() {
            tr!("Private link ready", "Закрытая ссылка готова")
        } else {
            tr!("Choose a link format", "Выберите формат ссылки")
        };
        self.sheet = Some(sheet);
        self.message(message, cx);
    }
    pub(crate) fn copy_result(&mut self, cx: &mut Cx) {
        let Some(sheet) = &self.sheet else { return };
        if let Some(text) = sheet.link.format(&sheet.template) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            if sheet.close {
                self.sheet = None
            }
            self.message(tr!("Copied", "Скопировано"), cx)
        }
    }
    pub(crate) fn share_result(&mut self, cx: &mut Cx) {
        let Some(sheet) = &self.sheet else { return };
        let url = sheet.selected_url().to_owned();
        let profile = match sheet.share_target(&self.config) {
            Some(ShareVia::Profile(i)) => self.config.profiles[i].clone(),
            Some(ShareVia::Service(service)) => {
                match service.open_url(&url) {
                    Ok(target) => cx.open_url(&target),
                    Err(error) => self.fail(error, cx),
                }
                return;
            }
            None => return,
        };
        let host = profile.host();
        let session = self.upload_session(&profile, cx);
        self.run(
            tr!("Sending URL…", "Отправляю ссылку…"),
            cx,
            move || session.share(&profile, &url),
            move |s, _, cx| {
                s.message(
                    tr_format!("URL sent to {host}", "Ссылка отправлена на {host}"),
                    cx,
                )
            },
        );
    }
    pub(crate) fn shorten_result(&mut self, cx: &mut Cx) {
        let Some(sheet) = &self.sheet else { return };
        if !sheet.link.can_shorten() {
            return;
        }
        let Some(p) = shortener(&self.config).cloned() else {
            return;
        };
        let old = sheet.link.clone();
        let source = old.url.clone();
        let session = self.upload_session(&p, cx);
        self.run(
            tr!("Shortening link…", "Сокращаю ссылку…"),
            cx,
            move || session.shorten(&p, &source),
            move |s, url, cx| {
                let new = Arc::new(Link {
                    short: Some(url.clone()),
                    issue: false,
                    ..(*old).clone()
                });
                if let Some(sheet) = s.sheet.as_mut()
                    && Arc::ptr_eq(&old, &sheet.link)
                {
                    sheet.link = new.clone();
                    sheet.template = "$shorturl".into();
                }
                if let Some(q) = &mut s.batch {
                    for item in &mut q.items {
                        if let crate::batch::State::Sent(l) = &mut item.state
                            && Arc::ptr_eq(&old, l)
                        {
                            *l = new.clone()
                        }
                    }
                }
                if let Some(file) = &old.path
                    && let Some(row) = s
                        .config
                        .history
                        .iter_mut()
                        .find(|e| &e.path == file && e.url.as_deref() == Some(&old.url))
                {
                    row.related.short = Some(url);
                    s.save(cx)
                }
                s.last_link = Some(new);
                s.message(tr!("Short link ready", "Короткая ссылка готова"), cx);
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn private_results_keep_the_original_and_never_resolve_an_external_target() {
        let cfg = Config {
            sharer: Some(ShareVia::Service(crate::sharing::Service::Reddit)),
            after: Policy {
                format: Some("[$filename]($url)".into()),
                shorten: Some(true),
                ..Policy::default()
            },
            ..Config::default()
        };
        for url in [
            "https://onetimesecret.com/secret/sample",
            "https://eu.onetimesecret.com/secret/sample",
            "https://paste.ee/p/id#key",
            "https://pastee.dev/p/test#key",
            "https://paste.example.org/?0123456789abcdef#1thX6LZfHDZZKUs92febYZhYRcXddmzfzF2NvTkPNE",
        ] {
            let link = Arc::new(Link {
                url: url.into(),
                ..Link::default()
            });
            let sheet = Sheet::for_plan(link.clone(), &cfg);
            assert!(link.restricted() && !link.can_shorten());
            assert_eq!(link.clipboard(&cfg.after), link.url);
            assert_eq!(sheet.template, "$url");
            assert!(sheet.share_target(&cfg).is_none());
            for text in [
                format!("[link]({url})"),
                format!("Ссылка: «{url}»."),
                format!("<a href=\"{url}\">"),
                format!("<{url}>"),
                format!("\n{url}..."),
            ] {
                assert!(crate::hosted::PasteHost::contains_private_link(&text));
            }
            assert!(crate::hosted::PasteHost::contains_private_link(&format!(
                "https://example.org\r\n{}",
                link.url
            )));
        }
        let other = Link {
            url: "https://onetimesecret.com.example.org/secret/sample".into(),
            ..Link::default()
        };
        assert!(other.can_shorten());
        for public in [
            "https://paste.ee/p/id",
            "https://pastee.dev/p/id#",
            "https://paste.ee.example.org/p/id#key",
            "https://example.org/#title",
        ] {
            assert!(!crate::hosted::PasteHost::contains_private_link(public));
        }
    }

    #[test]
    fn changing_a_result_service_leaves_the_default_and_clipboard_format_intact() {
        let app = ShareVia::Service(crate::sharing::Service::Reddit);
        let cfg = Config {
            sharer: Some(app),
            ..Default::default()
        };
        let mut sheet = Sheet::for_plan(Arc::new(Link::sample()), &cfg);
        let template = sheet.template.clone();
        assert_eq!(sheet.share_target(&cfg), Some(app));
        sheet.choose_service = true;
        let mail = ShareVia::Service(crate::sharing::Service::Email);
        sheet.choose(Some(mail), &cfg);
        assert!(!sheet.choose_service);
        assert_eq!(sheet.share_target(&cfg), Some(mail));
        sheet.choose(None, &cfg);
        assert!(sheet.share_target(&cfg).is_none());
        assert_eq!(cfg.sharer, Some(app));
        assert_eq!(sheet.template, template);
    }
    #[test]
    fn sharing_requires_the_reviewed_profile_and_uses_the_selected_link() {
        let p = Profile(json!({"RequestURL":"https://hooks.invalid","DestinationType":16}));
        let mut cfg = Config {
            profiles: vec![Arc::new(p.clone())],
            sharer: Some(ShareVia::Profile(0)),
            ..Default::default()
        };
        let link = Arc::new(Link::sample());
        let mut sheet = Sheet::for_plan(link.clone(), &cfg);
        assert!(sheet.share_target(&cfg).is_some());
        assert_eq!(sheet.selected_url(), link.best());
        sheet.template = "$thumbnailurl".into();
        assert_eq!(sheet.selected_url(), link.thumb.as_deref().unwrap());
        sheet.template = "[$url]".into();
        assert_eq!(sheet.selected_url(), link.url);
        cfg.profiles[0] = Arc::new(p);
        assert!(sheet.share_target(&cfg).is_none());
    }
    #[test]
    fn one_pass_expansion_and_safe_fallback() {
        let link = Link {
            url: "https://example.org/$filename?a=1&b=2".into(),
            path: Some("D:/private/Hello.png".into()),
            ..Link::sample()
        };
        assert_eq!(
            link.format("$filenamenoext $filename $url $uploadtime")
                .unwrap(),
            "Hello Hello.png https://example.org/$filename?a=1&b=2 284"
        );
        assert_eq!(link.format("$result").as_deref(), link.short.as_deref());
        assert_eq!(
            link.format("[![]($thumbnailurl)]($url)").unwrap(),
            "[![](https://images.example.org/thumb/launch.png)](https://example.org/$filename?a=1&b=2)"
        );
        assert!(
            link.format(r#"<img src="$url">"#)
                .unwrap()
                .ends_with(r#"a=1&amp;b=2">"#)
        );
        let policy = Policy {
            format: Some("[$thumbnailurl]".into()),
            ..Default::default()
        };
        let link = Link {
            thumb: None,
            short: None,
            ..link
        };
        assert_eq!(link.clipboard(&policy), link.url);
        assert_eq!(Sheet::new(Arc::new(link), &policy).template, DEFAULT);
    }

    #[test]
    fn templates_do_not_disclose_the_local_name_after_a_rename() {
        let mut link = Link {
            path: Some("D:/Work/private.png".into()),
            remote: Some("public.png".into()),
            ..Link::sample()
        };
        assert_eq!(
            link.format("$filename $filenamenoext $url").unwrap(),
            format!("public.png public {}", link.url)
        );
        link.remote = None;
        assert_eq!(
            link.format("$filename $result").unwrap(),
            format!("private.png {}", link.best())
        );
    }
    #[test]
    fn bounded_public_values_only() {
        for fmt in [
            "$deletionurl $result",
            "$result $filepath",
            "$url $foldername",
            "$url\0",
            "$url $command",
            "$filename",
            "",
        ] {
            assert!(!valid_format(fmt));
        }
        let link = Link {
            url: "a".repeat(8192),
            ..Link::sample()
        };
        assert!(link.format(&"$url".repeat(5)).is_none());
        assert!(!valid_format(&"$url".repeat(513)));
        for (_, _, t) in presets() {
            assert!(Link::sample().format(t).is_some())
        }
    }

    #[test]
    fn consent_is_bound_to_the_same_server_and_job() {
        let server =
            Profile(json!({"RequestURL":"https://s.example.org","DestinationType":"URLShortener"}));
        let mut c = Config {
            profiles: vec![Arc::new(server.clone())],
            shortener: Some(0),
            ..Default::default()
        };
        let before = c.snapshot(None);
        c.trust_shortener = true;
        assert!(approved(&before, &c).is_none());
        let plan = c.snapshot(None);
        assert!(approved(&plan, &c).is_some());
        c.trust_shortener = false;
        assert!(approved(&plan, &c).is_none());
        c.trust_shortener = true;
        c.profiles[0] = Arc::new(server);
        assert!(approved(&plan, &c).is_none());
        let policy = Policy {
            threshold: Some(3),
            ..Default::default()
        };
        assert!(!policy.wants_short("abc"));
        assert!(policy.wants_short("abcd"));
    }
}
