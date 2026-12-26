use anyhow::{Context, Result, ensure};
use roxmltree::{Document, ParsingOptions};

pub fn select(text: &str, path: &str) -> Result<String> {
    let missing = tr!("Check the XML path", "Проверьте путь в XML");
    let doc = Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 32768,
            ..Default::default()
        },
    )
    .map_err(|_| anyhow::anyhow!(tr!("Expected XML without a DTD", "Ожидался XML без DTD")))?;
    let mut node = doc.root();
    let descendants = path.starts_with("//");
    let mut parts = path
        .trim_start_matches('/')
        .split('/')
        .enumerate()
        .peekable();
    while let Some((index, part)) = parts.next() {
        ensure!(index < 64 && !part.is_empty(), missing);
        if let Some(attribute) = part.strip_prefix('@') {
            ensure!(parts.peek().is_none(), missing);
            return Ok(node.attribute(attribute).context(missing)?.to_owned());
        }
        if part == "text()" {
            ensure!(parts.peek().is_none(), missing);
            break;
        }
        let (name, position) = if let Some((n, p)) = part.split_once('[') {
            let pos = p
                .strip_suffix(']')
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
                .context(missing)?;
            (n, pos)
        } else {
            (part, 0)
        };
        let matches = |v: &roxmltree::Node<'_, '_>| {
            v.is_element() && (name == "*" || v.tag_name().name() == name)
        };
        node = if descendants && index == 0 {
            node.descendants().filter(matches).nth(position)
        } else {
            node.children().filter(matches).nth(position)
        }
        .context(missing)?;
    }
    Ok(node.text().context(missing)?.trim().to_owned())
}

pub fn encode(raw: &str) -> Result<String> {
    let mut s = String::new();
    for c in raw.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&apos;"),
            '\t' | '\r' | '\n' => s.push(c),
            _ if c.is_control() => {
                anyhow::bail!(tr!("Invalid XML text", "Недопустимые символы в XML"))
            }
            _ => s.push(c),
        }
        ensure!(
            s.len() <= 8 << 20,
            tr!("Text too long", "Слишком длинный текст")
        );
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_and_bounded_entities() {
        let xml = r#"<files><file url="a"><url>hi&amp;there</url></file><file url="b"/></files>"#;
        assert_eq!(
            select(xml, "/files/file[1]/url/text()").unwrap(),
            "hi&there"
        );
        assert_eq!(select(xml, "//file[2]/@url").unwrap(), "b");
        assert!(select(xml, "/files/file[0]/url").is_err());
        assert!(select("<!DOCTYPE a [<!ENTITY t 'value'>]><a>&t;</a>", "/a").is_err());
        assert_eq!(
            encode("<a>1 & \"2\"").unwrap(),
            "&lt;a&gt;1 &amp; &quot;2&quot;"
        );
    }
}
