//! Single-result JSON paths used by ShareX response and error templates.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

const MAX_STEPS: usize = 64;
const MAX_NODES: usize = 4096;
const MAX_VISITS: usize = 100_000;

fn invalid() -> &'static str {
    tr!("Check the JSON path", "Проверьте JSON-путь")
}
fn broad() -> &'static str {
    tr!("Narrow the JSON path", "Уточните JSON-путь")
}
fn missing() -> &'static str {
    tr!(
        "No value at that JSON path",
        "Нет значения по этому JSON-пути"
    )
}

fn quoted(input: &str) -> Result<(String, &str)> {
    let quote = input.chars().next().context(invalid())?;
    ensure!(matches!(quote, '\'' | '"'), invalid());
    let mut chars = input[1..].char_indices();
    let mut result = String::new();
    while let Some((i, c)) = chars.next() {
        if c == quote {
            return Ok((result, &input[i + 2..]));
        }
        if c == '\\' {
            let (_, escape) = chars.next().context(invalid())?;
            result.push(match escape {
                '"' | '\'' | '\\' | '/' => escape,
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                _ => bail!(invalid()),
            });
        } else {
            result.push(c);
        }
    }
    bail!(invalid())
}

enum Step {
    Key(String),
    Wildcard,
    Recursive(String),
    Filter(Filter),
}

struct Filter {
    fields: Vec<String>,
    comparison: Option<(&'static str, Value)>,
}

impl Filter {
    fn parse(mut rest: &str) -> Result<(Self, &str)> {
        rest = rest.trim_start().strip_prefix('@').context(invalid())?;
        let mut fields = Vec::new();
        loop {
            ensure!(fields.len() < MAX_STEPS, invalid());
            if let Some(tail) = rest.strip_prefix('.') {
                let len = tail
                    .find(|c: char| c.is_whitespace() || ".[]=!<>)".contains(c))
                    .unwrap_or(tail.len());
                ensure!(len > 0, invalid());
                fields.push(tail[..len].to_string());
                rest = &tail[len..];
            } else if let Some(tail) = rest.strip_prefix('[') {
                let (name, next) = bracket_key(tail)?;
                fields.push(name);
                rest = next;
            } else {
                break;
            }
        }
        rest = rest.trim_start();
        let comparison = if rest.starts_with(')') {
            None
        } else {
            let op = ["==", "!=", "<=", ">=", "<", ">"]
                .into_iter()
                .find(|op| rest.starts_with(op))
                .context(invalid())?;
            rest = rest[op.len()..].trim_start();
            let value = if rest.starts_with(['\'', '"']) {
                let (text, next) = quoted(rest)?;
                rest = next;
                Value::String(text)
            } else {
                let (text, next) = rest.split_at(rest.find(')').context(invalid())?);
                rest = next;
                let v: Value = serde_json::from_str(text).context(invalid())?;
                ensure!(v.is_number() || v.is_boolean() || v.is_null(), invalid());
                v
            };
            Some((op, value))
        };
        let rest = rest.trim_start().strip_prefix(")]").context(invalid())?;
        Ok((Self { fields, comparison }, rest))
    }
    fn matches(&self, mut node: &Value) -> bool {
        for field in &self.fields {
            let Some(v) = get(node, field) else {
                return false;
            };
            node = v;
        }
        let Some((op, rhs)) = &self.comparison else {
            return true;
        };
        match *op {
            "==" => node == rhs,
            "!=" => node != rhs,
            op => {
                let Some((a, b)) = node.as_f64().zip(rhs.as_f64()) else {
                    return false;
                };
                match op {
                    "<" => a < b,
                    ">" => a > b,
                    "<=" => a <= b,
                    ">=" => a >= b,
                    _ => false,
                }
            }
        }
    }
}

fn bracket_key(tail: &str) -> Result<(String, &str)> {
    if tail.starts_with(['\'', '"']) {
        let (key, next) = quoted(tail)?;
        return Ok((key, next.strip_prefix(']').context(invalid())?));
    }
    let (key, next) = tail.split_once(']').context(invalid())?;
    ensure!(!key.is_empty(), invalid());
    Ok((key.to_owned(), next))
}
fn step(s: &str) -> Result<(Step, &str)> {
    let recursive = s.starts_with("..");
    let s = if recursive {
        &s[2..]
    } else {
        s.strip_prefix('.').unwrap_or(s)
    };
    if !recursive {
        if let Some(rest) = s.strip_prefix("[*]") {
            return Ok((Step::Wildcard, rest));
        }
        if let Some(rest) = s.strip_prefix("[?(") {
            let (filter, next) = Filter::parse(rest)?;
            return Ok((Step::Filter(filter), next));
        }
    }
    let (key, next) = if let Some(tail) = s.strip_prefix('[') {
        bracket_key(tail)?
    } else {
        let len = s.find(['.', '[']).unwrap_or(s.len());
        ensure!(len > 0, invalid());
        let (key, next) = s.split_at(len);
        if key == "*" && !recursive {
            return Ok((Step::Wildcard, next));
        }
        (key.to_owned(), next)
    };
    Ok((
        if recursive {
            Step::Recursive(key)
        } else {
            Step::Key(key)
        },
        next,
    ))
}
fn get<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node.is_array() {
        node.get(key.parse::<usize>().ok()?)
    } else {
        node.get(key)
    }
}
fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array()
        .into_iter()
        .flatten()
        .chain(node.as_object().into_iter().flat_map(|m| m.values()))
}
struct Search<'a> {
    values: Vec<&'a Value>,
    budget: usize,
}
impl<'a> Search<'a> {
    fn spend(&mut self, cost: usize) -> Result<()> {
        self.budget = self.budget.checked_sub(cost).context(broad())?;
        Ok(())
    }
    fn add(&mut self, node: &'a Value) -> Result<()> {
        ensure!(self.values.len() < MAX_NODES, broad());
        self.values.push(node);
        Ok(())
    }
    fn walk(&mut self, node: &'a Value, step: &Step, depth: usize) -> Result<()> {
        self.spend(1)?;
        match step {
            Step::Key(key) => {
                if let Some(v) = get(node, key) {
                    self.add(v)?;
                }
            }
            Step::Recursive(key) => {
                ensure!(depth < MAX_STEPS, broad());
                if node.is_object()
                    && let Some(v) = node.get(key)
                {
                    self.add(v)?;
                }
                for child in children(node) {
                    self.walk(child, step, depth + 1)?;
                }
            }
            Step::Wildcard => {
                for child in children(node) {
                    self.add(child)?;
                }
            }
            Step::Filter(filter) => {
                for child in children(node) {
                    self.spend(1 + filter.fields.len())?;
                    if filter.matches(child) {
                        self.add(child)?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn select(root: &Value, path: &str) -> Result<String> {
    let path = path.trim();
    ensure!(path.len() <= 8192, invalid());
    let mut s = path.strip_prefix('$').unwrap_or(path);
    let mut search = Search {
        values: vec![root],
        budget: MAX_VISITS,
    };
    let mut depth = 0;
    while !s.is_empty() {
        depth += 1;
        ensure!(depth <= MAX_STEPS, invalid());
        let (part, next) = step(s)?;
        ensure!(next.is_empty() || next.starts_with(['.', '[']), invalid());
        for v in std::mem::take(&mut search.values) {
            search.walk(v, &part, 0)?;
        }
        if search.values.is_empty() {
            bail!(missing());
        }
        s = next;
    }
    ensure!(
        search.values.len() == 1,
        tr!(
            "JSON path matched more than one value",
            "JSON-путь вернул несколько значений"
        )
    );
    match search.values[0] {
        Value::String(s) => Ok(s.to_owned()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(v) => Ok(v.to_string()),
        _ => bail!(missing()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_a_single_selected_value_can_be_a_link() {
        let body = json!({"data":[{"type":"thumb","score":1,"id":2},{"type":"full","score":4,"id":3,"attrs":{"public.url":"u"}}]});
        for path in [
            "$.data[?(@.type == 'full')].id",
            "data[?(@.score>=3)].id",
            "data[?(@.attrs)].id",
            "data[?(@.attrs['public.url']==\"u\")].id",
        ] {
            assert_eq!(select(&body, path).unwrap(), "3");
        }
        for path in [
            "$..['public.url']",
            "data[*].attrs['public.url']",
            "$.data.*.attrs['public.url']",
        ] {
            assert_eq!(select(&body, path).unwrap(), "u");
        }
        for path in [
            "$..id",
            "data[?(@.score>0)].id",
            "data[?(@.type=='missing')].id",
            "data[?(@.type === 'full')].id",
            "data[0]id",
            "data[*]",
            "$...data",
        ] {
            assert!(select(&body, path).is_err(), "{path}");
        }
    }
    #[test]
    fn reject_excessive_expansion_and_preserve_literal_keys() {
        assert_eq!(select(&json!({"*":"value"}), "$['*']").unwrap(), "value");
        assert_eq!(select(&json!({"a'b":1}), r"['a\'b']").unwrap(), "1");
        assert!(select(&Value::Array(vec![Value::Null; MAX_NODES + 1]), "[*]").is_err());
    }
}
