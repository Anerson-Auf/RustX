use crate::config::Entry;
use anyhow::{Context, Result, ensure};
use serde::{
    Deserialize, Deserializer,
    de::{SeqAccess, Visitor},
};
use std::{
    collections::VecDeque,
    fmt,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

pub const LIMIT: usize = 100;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Photos,
    Recordings,
    Links,
}
impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => tr!("All", "Все"),
            Self::Photos => tr!("Images", "Снимки"),
            Self::Recordings => tr!("Recordings", "Записи"),
            Self::Links => tr!("Uploaded", "Загружено"),
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Photos,
            Self::Photos => Self::Recordings,
            Self::Recordings => Self::Links,
            Self::Links => Self::All,
        }
    }
    pub fn matches(self, video: bool, link: bool) -> bool {
        match self {
            Self::All => true,
            Self::Photos => !video,
            Self::Recordings => video,
            Self::Links => link,
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    #[serde(rename = "FilePath")]
    path: Option<String>,
    #[serde(rename = "DateTime")]
    date: Option<String>,
    #[serde(rename = "URL")]
    url: Option<String>,
    #[serde(rename = "ShortenedURL")]
    short: Option<String>,
    #[serde(rename = "ThumbnailURL")]
    thumbnail: Option<String>,
}
impl Item {
    fn entry(self) -> Option<Entry> {
        let raw = self.path?;
        // Never resolve network paths or open files while reading a third-party index.
        if raw.len() > 4096
            || raw.chars().any(char::is_control)
            || !raw.as_bytes().first()?.is_ascii_alphabetic()
            || raw.as_bytes().get(1) != Some(&b':')
            || raw[2..].contains(':')
            || raw.split(['\\', '/']).any(|s| s == "..")
        {
            return None;
        }
        let path = PathBuf::from(raw);
        if !path.is_absolute()
            || !matches!(
                path.extension()?.to_str()?.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "mp4"
            )
        {
            return None;
        }
        let hidden = self
            .url
            .as_deref()
            .is_some_and(crate::hosted::PasteHost::private_link);
        let valid = |s: &String| {
            !hidden
                && s.len() <= 4096
                && crate::upload::check_url(s).is_ok()
                && !crate::hosted::PasteHost::private_link(s)
        };
        let url = self.url.filter(valid);
        let when = self
            .date
            .as_deref()
            .and_then(|s| s.get(..19))
            .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok())
            .map(|date| date.format("%d.%m.%Y  %H:%M").to_string())
            .unwrap_or_else(|| "ShareX".into());
        Some(Entry {
            path,
            url,
            when,
            related: crate::upload::Related {
                remote: None,
                short: self.short.filter(valid),
                thumbnail: self.thumbnail.filter(valid),
                deletion: None,
            },
        })
    }
}
struct Recent;
impl<'de> Visitor<'de> for Recent {
    type Value = VecDeque<Entry>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("ShareX history entries")
    }
    fn visit_seq<S: SeqAccess<'de>>(
        self,
        mut input: S,
    ) -> std::result::Result<Self::Value, S::Error> {
        let mut rows = VecDeque::<Entry>::with_capacity(LIMIT);
        while let Some(item) = input.next_element::<Item>()? {
            if let Some(row) = item.entry() {
                if let Some(i) = rows.iter().position(|v| v.path == row.path) {
                    rows.remove(i);
                }
                if rows.len() == LIMIT {
                    rows.pop_back();
                }
                rows.push_front(row);
            }
        }
        Ok(rows)
    }
}
fn parse(input: impl Read) -> Result<VecDeque<Entry>> {
    let mut reader = BufReader::new(input);
    if reader.fill_buf()?.starts_with(b"\xef\xbb\xbf") {
        reader.consume(3);
    }
    while reader
        .fill_buf()?
        .first()
        .is_some_and(u8::is_ascii_whitespace)
    {
        reader.consume(1)
    }
    // ShareX appends comma-separated objects without enclosing brackets.
    let array = reader.fill_buf()?.starts_with(b"[");
    let start: &[u8] = if array { b"" } else { b"[" };
    let end: &[u8] = if array { b"" } else { b"]" };
    let mut decoder = serde_json::Deserializer::from_reader(start.chain(reader).chain(end));
    let rows = decoder.deserialize_seq(Recent)?;
    decoder.end()?;
    Ok(rows)
}
pub fn read(path: &Path) -> Result<VecDeque<Entry>> {
    let input = File::open(path)?;
    const MAX: u64 = 64 << 20;
    ensure!(
        input.metadata()?.len() <= MAX,
        tr!("History exceeds 64 MB", "История больше 64 МБ")
    );
    parse(input.take(MAX)).context(tr!(
        "Choose a ShareX History.json file",
        "Выберите файл History.json из ShareX"
    ))
}
pub fn merge(current: &mut Vec<Entry>, rows: VecDeque<Entry>) -> usize {
    let before = current.len();
    for row in rows {
        if current.len() >= LIMIT {
            break;
        }
        if current.iter().all(|v| v.path != row.path) {
            current.push(row)
        }
    }
    current.len() - before
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_append_log_and_drops_unsafe_entries() {
        let log=br#"{"FilePath":"D:\\x.png","DateTime":"2026-10-04T01:03:54.001Z","URL":"https://example.org/a"},
          {"FilePath":"\\\\server\\x.png"},{"FilePath":"C:\\bad.exe"},
          {"FilePath":"C:\\a.gif","URL":"file:///bad","DeletionURL":"https://example.org/delete"}"#;
        let rows = parse(log.as_slice()).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].url.is_none());
        assert_eq!(rows[1].when, "04.10.2026  01:03");
        let mut current = vec![rows[1].clone()];
        assert_eq!(merge(&mut current, rows), 1);
        assert_eq!(current[0].url.as_deref(), Some("https://example.org/a"));
    }
    #[test]
    fn keeps_local_paths_but_never_imports_secret_links_or_their_aliases() {
        let input=br#"[{"FilePath":"D:/x.png","URL":"https://paste.ee/p/id#sample","ShortenedURL":"https://s.example.org/x","ThumbnailURL":"https://a.example.org/t"},{"FilePath":"D:/y.png","URL":"https://example.org/y","ShortenedURL":"https://onetimesecret.com/secret/test","ThumbnailURL":"https://pastee.dev/p/id#sample"}]"#;
        let rows = parse(input.as_slice()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].url.as_deref(), Some("https://example.org/y"));
        assert!(rows[1].url.is_none());
        assert!(
            rows.iter()
                .all(|row| row.related.short.is_none() && row.related.thumbnail.is_none())
        );
    }

    #[test]
    fn keeps_only_shareable_history_links() {
        let input=br#"[{"FilePath":"D:/x.png","URL":"https://img.example.org/image","ShortenedURL":"https://s.example.org/x","ThumbnailURL":"https://a:b@host/t","DeletionURL":"https://example.org/delete"}]"#;
        let rows = parse(input.as_slice()).unwrap();
        let r = &rows[0].related;
        assert_eq!(r.short.as_deref(), Some("https://s.example.org/x"));
        assert!(r.thumbnail.is_none() && r.deletion.is_none());
    }
    #[test]
    fn bounds_history_and_requires_valid_json() {
        let rows: Vec<_> = (0..135)
            .map(|id| serde_json::json!({"FilePath":format!("D:/{id}.png")}))
            .collect();
        let data = serde_json::to_vec(&rows).unwrap();
        let imported = parse(data.as_slice()).unwrap();
        assert_eq!(imported.len(), LIMIT);
        assert_eq!(imported[0].path, Path::new("D:/134.png"));
        assert!(parse(&data[..data.len() - 2]).is_err());
    }
}
