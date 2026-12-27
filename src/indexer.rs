use crate::batch;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Write},
    os::windows::fs::MetadataExt,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Txt,
    #[default]
    Html,
    Xml,
    Json,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Html => "html",
            Self::Xml => "xml",
            Self::Json => "json",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, rename_all = "PascalCase")]
pub struct Options {
    pub output: Format,
    pub skip_hidden_folders: bool,
    pub skip_hidden_files: bool,
    pub skip_files: bool,
    pub max_depth_level: u32,
    pub show_size_info: bool,
    pub add_footer: bool,
    pub indentation_text: String,
    pub add_empty_line_after_folders: bool,
    pub display_path: bool,
    pub use_attribute: bool,
    pub create_parseable_json: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            output: Format::Html,
            skip_hidden_folders: true,
            skip_hidden_files: true,
            skip_files: false,
            max_depth_level: 0,
            show_size_info: true,
            add_footer: true,
            indentation_text: "|___".into(),
            add_empty_line_after_folders: false,
            display_path: false,
            use_attribute: true,
            create_parseable_json: true,
        }
    }
}
impl Options {
    pub fn import(value: &serde_json::Value) -> Option<Self> {
        let mut v = value.as_object()?.clone();
        if let Some(idx) = v.get("Output").and_then(|n| n.as_u64()) {
            v.insert(
                "Output".into(),
                (*["Txt", "Html", "Xml", "Json"].get(idx as usize)?).into(),
            );
        }
        let mut opt: Self = serde_json::from_value(serde_json::Value::Object(v)).ok()?;
        opt.indentation_text = opt
            .indentation_text
            .chars()
            .filter(|c| !c.is_control())
            .take(16)
            .collect();
        opt.max_depth_level = opt.max_depth_level.min(48);
        Some(opt)
    }
}
const MAX_VISITS: usize = 20000;
const MAX_OUTPUT: usize = 2 << 20;
const MAX_DEPTH: u32 = 48;
struct Node {
    name: String,
    bytes: u64,
    folders: Vec<Node>,
    files: Vec<(String, u64)>,
}
struct Walk<'a> {
    cfg: &'a Options,
    cancel: &'a AtomicBool,
    start: Instant,
    visited: usize,
    skipped: usize,
    files: usize,
    folders: usize,
}
fn smaller() -> &'static str {
    tr!(
        "Choose a smaller folder or limit depth",
        "Выберите меньшую папку или ограничьте глубину"
    )
}
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .map(|c| match c {
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '�',
            c if c.is_control() => '�',
            _ => c,
        })
        .collect()
}
const SKIP: u32 = FILE_ATTRIBUTE_SYSTEM
    | FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
impl Walk<'_> {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Relaxed),
            tr!("Cancelled", "Отменено")
        );
        ensure!(
            self.visited <= MAX_VISITS && self.start.elapsed() < Duration::from_secs(30),
            smaller()
        );
        Ok(())
    }
    fn visit(&mut self, path: &Path, depth: u32) -> Result<Node> {
        self.check()?;
        ensure!(depth <= MAX_DEPTH, smaller());
        self.folders += 1;
        let mut node = Node {
            name: name(path),
            bytes: 0,
            folders: Vec::new(),
            files: Vec::new(),
        };
        if self.cfg.max_depth_level != 0 && depth >= self.cfg.max_depth_level {
            return Ok(node);
        }
        let entries = match path.read_dir() {
            Ok(entries) => entries,
            Err(_) if depth != 0 => {
                self.skipped += 1;
                return Ok(node);
            }
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            self.visited += 1;
            self.check()?;
            let Ok(item) = entry else {
                self.skipped += 1;
                continue;
            };
            let Ok(meta) = item.metadata() else {
                self.skipped += 1;
                continue;
            };
            let flags = meta.file_attributes();
            if flags & SKIP != 0 {
                self.skipped += 1;
                continue;
            }
            if flags & FILE_ATTRIBUTE_HIDDEN != 0
                && if meta.is_dir() {
                    self.cfg.skip_hidden_folders
                } else {
                    self.cfg.skip_hidden_files
                }
            {
                self.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                let child = self.visit(&item.path(), depth + 1)?;
                node.bytes = node.bytes.saturating_add(child.bytes);
                node.folders.push(child);
            } else if meta.is_file() && !self.cfg.skip_files {
                self.files += 1;
                node.files.push((name(&item.path()), meta.len()));
                node.bytes = node.bytes.saturating_add(meta.len());
            }
        }
        node.folders.sort_by_cached_key(|f| f.name.to_lowercase());
        node.files.sort_by_cached_key(|(n, _)| n.to_lowercase());
        Ok(node)
    }
}
struct Output {
    data: String,
    binary: bool,
}
impl Write for Output {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.data.len().saturating_add(s.len()) > MAX_OUTPUT {
            return Err(fmt::Error);
        }
        self.data.push_str(s);
        Ok(())
    }
}
fn escape(name: &str) -> String {
    name.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
impl Output {
    fn size(&self, bytes: u64) -> String {
        let units = if self.binary {
            ["B", "KiB", "MiB", "GiB", "TiB", "PiB"]
        } else {
            ["B", "KB", "MB", "GB", "TB", "PB"]
        };
        let divisor = if self.binary { 1024. } else { 1000. };
        let mut n = bytes as f64;
        let mut i = 0;
        while n >= divisor && i + 1 < units.len() {
            n /= divisor;
            i += 1;
        }
        if i == 0 {
            format!("{bytes} B")
        } else {
            format!("{n:.2} {}", units[i])
        }
    }
    fn suffix(&self, cfg: &Options, bytes: u64) -> String {
        if cfg.show_size_info {
            format!(" [{}]", self.size(bytes))
        } else {
            String::new()
        }
    }
    fn text(&mut self, dir: &Node, cfg: &Options, depth: usize) -> fmt::Result {
        let indent = cfg
            .indentation_text
            .chars()
            .take(16)
            .collect::<String>()
            .repeat(depth);
        let suffix = if dir.bytes > 0 {
            self.suffix(cfg, dir.bytes)
        } else {
            String::new()
        };
        writeln!(self, "{indent}{}{suffix}", dir.name)?;
        for child in &dir.folders {
            if cfg.add_empty_line_after_folders {
                writeln!(self)?;
            }
            self.text(child, cfg, depth + 1)?;
        }
        if !dir.files.is_empty() && cfg.add_empty_line_after_folders {
            writeln!(self)?;
        }
        for (f, n) in &dir.files {
            let suffix = self.suffix(cfg, *n);
            writeln!(self, "{indent}{}{f}{suffix}", cfg.indentation_text)?;
        }
        Ok(())
    }
    fn html(&mut self, dir: &Node, cfg: &Options, prefix: &str) -> fmt::Result {
        let path = if cfg.display_path && !prefix.is_empty() {
            format!("{prefix}/{}", dir.name)
        } else {
            dir.name.clone()
        };
        let size = self.suffix(cfg, dir.bytes);
        writeln!(
            self,
            "<details open><summary>{}{size}</summary><div>",
            escape(&path)
        )?;
        for child in &dir.folders {
            self.html(child, cfg, &path)?;
        }
        for (f, n) in &dir.files {
            let size = self.suffix(cfg, *n);
            writeln!(self, "<p>{}{size}</p>", escape(f))?;
        }
        writeln!(self, "</div></details>")
    }
    fn xml_start(&mut self, kind: &str, name: &str, bytes: u64, cfg: &Options) -> fmt::Result {
        let name = escape(name);
        let size = self.size(bytes);
        if cfg.use_attribute {
            write!(self, "<{kind} Name=\"{name}\"")?;
            if cfg.show_size_info {
                write!(self, " Size=\"{size}\"")?;
            }
            writeln!(self, ">")
        } else {
            writeln!(self, "<{kind}><Name>{name}</Name>")?;
            if cfg.show_size_info {
                writeln!(self, "<Size>{size}</Size>")?;
            }
            Ok(())
        }
    }
    fn xml(&mut self, dir: &Node, cfg: &Options) -> fmt::Result {
        self.xml_start("Folder", &dir.name, dir.bytes, cfg)?;
        if !dir.files.is_empty() {
            writeln!(self, "<Files>")?;
            for (file, n) in &dir.files {
                self.xml_start("File", file, *n, cfg)?;
                writeln!(self, "</File>")?;
            }
            writeln!(self, "</Files>")?;
        }
        if !dir.folders.is_empty() {
            writeln!(self, "<Folders>")?;
            for child in &dir.folders {
                self.xml(child, cfg)?;
            }
            writeln!(self, "</Folders>")?;
        }
        writeln!(self, "</Folder>")
    }
    fn json(&mut self, dir: &Node, cfg: &Options, depth: usize) -> fmt::Result {
        let quote = |s: &str| serde_json::to_string(s).expect("string serializes to JSON");
        let indent = "  ".repeat(depth);
        let name = quote(&dir.name);
        if !cfg.create_parseable_json {
            write!(self, "{{{name}: [")?;
            for (i, sub) in dir.folders.iter().enumerate() {
                if i > 0 {
                    self.write_char(',')?;
                }
                write!(self, "\n{indent}  ")?;
                self.json(sub, cfg, depth + 1)?;
            }
            for (i, (f, _)) in dir.files.iter().enumerate() {
                if i > 0 || !dir.folders.is_empty() {
                    self.write_char(',')?;
                }
                write!(self, "\n{indent}  {}", quote(f))?;
            }
            return write!(self, "\n{indent}]}}");
        }
        write!(self, "{{\n{indent}  \"Name\": {name}")?;
        if cfg.show_size_info {
            let size = self.size(dir.bytes);
            write!(self, ",\n{indent}  \"Size\": \"{size}\"")?;
        }
        if !dir.folders.is_empty() {
            write!(self, ",\n{indent}  \"Folders\": [")?;
            for (i, child) in dir.folders.iter().enumerate() {
                if i > 0 {
                    self.write_char(',')?;
                }
                write!(self, "\n{indent}    ")?;
                self.json(child, cfg, depth + 2)?;
            }
            write!(self, "\n{indent}  ]")?;
        }
        if !dir.files.is_empty() {
            write!(self, ",\n{indent}  \"Files\": [")?;
            for (i, (f, n)) in dir.files.iter().enumerate() {
                if i > 0 {
                    self.write_char(',')?;
                }
                write!(self, "\n{indent}    {{\"Name\": {}", quote(f))?;
                if cfg.show_size_info {
                    let size = self.size(*n);
                    write!(self, ", \"Size\": \"{size}\"")?;
                }
                self.write_char('}')?;
            }
            write!(self, "\n{indent}  ]")?;
        }
        write!(self, "\n{indent}}}")
    }
    fn render(&mut self, root: &Node, cfg: &Options) -> fmt::Result {
        let now = chrono::Local::now();
        let date = now.format("%Y-%m-%d %H:%M %:z");
        match cfg.output {
            Format::Txt => {
                self.text(root, cfg, 0)?;
                if cfg.add_footer {
                    writeln!(self, "\nRustX · {date}")?;
                }
            }
            Format::Html => {
                writeln!(
                    self,
                    "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title>",
                    escape(&root.name)
                )?;
                self.write_str("<style>body{color-scheme:dark;background:#101114;color:#eee;font:14px/1.6 system-ui;margin:2em;overflow-wrap:anywhere}summary{cursor:pointer;color:#ffa458}div{padding-left:1.4em;border-left:1px solid #444}p{margin:0}footer{margin-top:1em;color:#aaa}</style></head><body>\n")?;
                self.html(root, cfg, "")?;
                if cfg.add_footer {
                    writeln!(self, "<footer>RustX · {date}</footer>")?;
                }
                writeln!(self, "</body></html>")?;
            }
            Format::Xml => {
                writeln!(self, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
                self.xml(root, cfg)?;
            }
            Format::Json => self.json(root, cfg, 0)?,
        }
        Ok(())
    }
}
pub struct Listing {
    pub text: String,
    pub format: Format,
    pub count: usize,
    pub skipped: usize,
}
pub fn build(root: &Path, cfg: &Options, binary: bool, cancel: &AtomicBool) -> Result<Listing> {
    ensure!(
        batch::local(root) && batch::accessible(root)?.is_dir(),
        tr!("Choose a local folder", "Выберите локальную папку")
    );
    let mut walk = Walk {
        cfg,
        cancel,
        start: Instant::now(),
        visited: 0,
        skipped: 0,
        files: 0,
        folders: 0,
    };
    let tree = walk.visit(root, 0)?;
    walk.check()?;
    let mut out = Output {
        data: String::new(),
        binary,
    };
    out.render(&tree, cfg).context(smaller())?;
    walk.check()?;
    Ok(Listing {
        text: out.data,
        format: cfg.output,
        count: walk.files + walk.folders,
        skipped: walk.skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn sample() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("α & β")).unwrap();
        fs::write(d.path().join("α & β").join("secret.txt"), vec![b'a'; 1024]).unwrap();
        fs::write(d.path().join("file.png"), "Never read my contents").unwrap();
        d
    }
    #[test]
    fn four_formats_do_not_disclose_absolute_paths_or_contents() {
        let dir = sample();
        let mut cfg = Options::default();
        for output in [Format::Txt, Format::Html, Format::Xml, Format::Json] {
            cfg.output = output;
            let out = build(dir.path(), &cfg, true, &AtomicBool::new(false)).unwrap();
            assert_eq!(out.count, 4);
            assert_eq!(out.skipped, 0);
            assert!(!out.text.contains("Never read"));
            assert!(
                !out.text
                    .contains(&*dir.path().parent().unwrap().to_string_lossy())
            );
            assert!(out.text.contains("1.00 KiB"));
            match output {
                Format::Txt => assert!(out.text.contains("|___|___secret.txt")),
                Format::Html => assert!(out.text.contains("α &amp; β")),
                Format::Xml => {
                    let xml = roxmltree::Document::parse(&out.text).unwrap();
                    assert!(
                        xml.descendants()
                            .any(|e| e.attribute("Name") == Some("α & β"))
                    );
                }
                Format::Json => {
                    let json: serde_json::Value = serde_json::from_str(&out.text).unwrap();
                    assert_eq!(json["Folders"][0]["Files"][0]["Name"], "secret.txt");
                    assert_eq!(json["Files"][0]["Name"], "file.png");
                }
            }
        }
        let cfg = Options {
            output: Format::Xml,
            use_attribute: false,
            ..Default::default()
        };
        let xml = build(dir.path(), &cfg, true, &AtomicBool::new(false)).unwrap();
        assert!(xml.text.contains("<Name>file.png</Name>"));
        roxmltree::Document::parse(&xml.text).unwrap();
    }
    #[test]
    fn simple_json_depth_and_cancellation() {
        let dir = sample();
        let cfg = Options {
            output: Format::Json,
            create_parseable_json: false,
            max_depth_level: 1,
            ..Default::default()
        };
        let stop = AtomicBool::new(false);
        let listing = build(dir.path(), &cfg, false, &stop).unwrap();
        assert!(!listing.text.contains("secret.txt"));
        let doc: serde_json::Value = serde_json::from_str(&listing.text).unwrap();
        let rows = &doc[dir.path().file_name().unwrap().to_str().unwrap()];
        assert_eq!(rows[1], "file.png");
        assert_eq!(rows[0]["α & β"], serde_json::json!([]));
        let cfg = Options {
            skip_files: true,
            ..cfg
        };
        assert_eq!(build(dir.path(), &cfg, false, &stop).unwrap().count, 2);
        stop.store(true, Ordering::Relaxed);
        assert!(build(dir.path(), &cfg, false, &stop).is_err());
        assert!(build(Path::new(r"\\server\folder"), &cfg, false, &stop).is_err());
        let mut out = Output {
            data: " ".repeat(MAX_OUTPUT),
            binary: false,
        };
        assert!(out.write_str("extra").is_err());
    }
    #[test]
    fn hidden_entries_are_opt_in() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;
        let dir = sample();
        let path = dir.path().join("file.png");
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        assert_ne!(
            unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN) },
            0
        );
        let mut cfg = Options::default();
        let stop = AtomicBool::new(false);
        assert!(
            !build(dir.path(), &cfg, false, &stop)
                .unwrap()
                .text
                .contains("file.png")
        );
        cfg.skip_hidden_files = false;
        assert!(
            build(dir.path(), &cfg, false, &stop)
                .unwrap()
                .text
                .contains("file.png")
        );
    }
}
