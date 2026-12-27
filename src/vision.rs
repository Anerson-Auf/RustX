use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::RgbaImage;
use reqwest::{Url, blocking::Client, redirect};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    #[default]
    OpenAI,
    Gemini,
    OpenRouter,
    Legacy,
}
impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI",
            Self::Legacy => "Chat Completions",
            Self::Gemini => "Gemini",
            Self::OpenRouter => "OpenRouter",
        }
    }
    pub fn custom(self) -> bool {
        matches!(self, Self::Legacy | Self::OpenAI)
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub provider: Provider,
    pub model: String,
    pub url: String,
    pub prompt: String,
    pub key: String,
    pub effort: String,
    pub verbosity: String,
}
impl Options {
    pub fn import(v: &Value) -> Option<Self> {
        let fields = v.as_object()?;
        if fields.is_empty() {
            return None;
        }
        let get = |key: &str, n: usize| {
            v[key]
                .as_str()
                .map(str::trim)
                .filter(|s| s.len() <= n)
                .unwrap_or_default()
                .to_owned()
        };
        let provider = match (v["Provider"].as_str(), v["Provider"].as_u64()) {
            (Some("OpenAILegacy"), _) | (_, Some(3)) => Provider::Legacy,
            (Some("Gemini"), _) | (_, Some(1)) => Provider::Gemini,
            (Some("OpenRouter"), _) | (_, Some(2)) => Provider::OpenRouter,
            (Some("OpenAI"), _) | (_, Some(0)) => Provider::OpenAI,
            _ if v["Provider"].is_null() => Provider::OpenAI,
            _ => return None,
        };
        let model = get(
            match provider {
                Provider::Gemini => "GeminiModel",
                Provider::OpenRouter => "OpenRouterModel",
                _ => "OpenAIModel",
            },
            256,
        );
        let mut opt = Self {
            provider,
            model,
            prompt: get("Input", 8192),
            ..Self::default()
        };
        if provider.custom() {
            opt.url = get("OpenAICustomURL", 1024);
            if v["OpenAICustomURL"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
                && (opt.url.is_empty() || opt.endpoint().is_err())
            {
                opt.url = tr!("Replace invalid URL", "Замените неверный URL").into();
            }
        }
        if provider == Provider::OpenAI {
            opt.effort = get("OpenAIReasoningEffort", 16);
            opt.verbosity = get("OpenAIVerbosity", 16);
        }
        // Never move credentials from an imported file to a user-editable endpoint.
        Some(opt)
    }

    pub fn endpoint(&self) -> Result<Url> {
        let error = tr!(
            "Enter an HTTPS server or local loopback URL",
            "Укажите HTTPS-сервер или локальный адрес loopback"
        );
        let text = match self.provider {
            Provider::Gemini => {
                ensure!(
                    !self.model.is_empty()
                        && self
                            .model
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)),
                    tr!("Check the Gemini model name", "Проверьте имя модели Gemini")
                );
                format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                    self.model
                )
            }
            Provider::OpenRouter => "https://openrouter.ai/api/v1/chat/completions".to_owned(),
            kind => {
                let mut url = self.url.trim().trim_end_matches('/').to_owned();
                if self.url.trim().is_empty() {
                    url = "https://api.openai.com".into();
                }
                let suffix = if kind == Provider::OpenAI {
                    "/responses"
                } else {
                    "/chat/completions"
                };
                if !url.ends_with(suffix) {
                    if !url.ends_with("/v1") {
                        url.push_str("/v1");
                    }
                    url.push_str(suffix);
                }
                url
            }
        };
        ensure!(
            text.len() <= 1200 && !text.contains(['\\', '\n', '\r', '\t']),
            error
        );
        let url = Url::parse(&text).context(error)?;
        ensure!(
            (url.scheme() == "https" || url.scheme() == "http" && local(&url))
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            error
        );
        Ok(url)
    }
    pub fn validate(&self) -> Result<Url> {
        ensure!(
            !self.model.is_empty()
                && self.model.len() <= 256
                && !self.prompt.is_empty()
                && self.prompt.len() <= 8192,
            tr!(
                "Enter a model and a prompt up to 8 KiB",
                "Укажите модель и запрос до 8 КиБ"
            )
        );
        let url = self.endpoint()?;
        ensure!(
            (local(&url) || !self.key.is_empty())
                && self.key.len() <= 4096
                && self.key.bytes().all(|b| b.is_ascii_graphic()),
            tr!("Check the API key", "Проверьте ключ API")
        );
        Ok(url)
    }
    fn body(&self, data: String) -> Value {
        match self.provider {
            Provider::OpenAI => {
                let mut request = json!({"model":self.model,"store":false,"input":[{"role":"user","content":[
                    {"type":"input_text","text":self.prompt},{"type":"input_image","image_url":format!("data:image/png;base64,{data}")}
                ]}]});
                if matches!(
                    self.effort.as_str(),
                    "minimal" | "low" | "medium" | "high" | "none" | "xhigh"
                ) {
                    request["reasoning"] = json!({"effort":self.effort});
                }
                if matches!(self.verbosity.as_str(), "low" | "medium" | "high") {
                    request["text"] = json!({"verbosity":self.verbosity});
                }
                request
            }
            Provider::Gemini => {
                json!({"contents":[{"parts":[{"text":self.prompt},{"inline_data":{"mime_type":"image/png","data":data}}]}]})
            }
            _ => {
                json!({"model":self.model,"messages":[{"role":"user","content":[{"type":"text","text":self.prompt},{"type":"image_url","image_url":{"url":format!("data:image/png;base64,{data}")}}]}]})
            }
        }
    }
    fn result(&self, v: &Value) -> Result<String> {
        let mut parts = vec![];
        match self.provider {
            Provider::OpenAI => {
                for item in v["output"].as_array().into_iter().flatten() {
                    for part in item["content"].as_array().into_iter().flatten() {
                        if part["type"] == "output_text"
                            && let Some(s) = part["text"].as_str()
                        {
                            parts.push(s);
                        }
                    }
                }
            }
            Provider::Gemini => {
                for item in v["candidates"][0]["content"]["parts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if item["thought"] != true
                        && let Some(s) = item["text"].as_str()
                    {
                        parts.push(s);
                    }
                }
            }
            _ => parts.extend(v["choices"][0]["message"]["content"].as_str()),
        }
        let text = parts.join("\n");
        ensure!(
            !text.trim().is_empty() && text.len() <= 65536,
            tr!(
                "No usable text in the response",
                "В ответе нет подходящего текста"
            )
        );
        Ok(text)
    }
    pub fn send(&self, image: RgbaImage) -> Result<String> {
        let url = self.validate()?;
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(75))
            .redirect(redirect::Policy::none());
        if local(&url) {
            builder = builder.no_proxy();
        }
        let client = builder.build()?;
        let mut req = client.post(url);
        if !self.key.is_empty() {
            req = if self.provider == Provider::Gemini {
                req.header("x-goog-api-key", &self.key)
            } else {
                req.bearer_auth(&self.key)
            };
        }
        let response = req
            .json(&self.body(encoded(image)?))
            .send()
            .map_err(|e| e.without_url())
            .context(tr!(
                "Cannot reach the model server",
                "Нет связи с сервером модели"
            ))?;
        ensure!(
            response.status().is_success(),
            "HTTP {} · {}",
            response.status().as_u16(),
            tr!(
                "Check server, key and model",
                "Проверьте сервер, ключ и модель"
            )
        );
        let mut bytes = Vec::new();
        response.take(1_048_577).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= 1_048_576,
            tr!("Response exceeds 1 MiB", "Ответ больше 1 МиБ")
        );
        self.result(&serde_json::from_slice(&bytes)?)
    }
}
fn local(url: &Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
}

fn encoded(mut image: RgbaImage) -> Result<String> {
    // Flatten before resampling so invisible RGB cannot survive the export.
    for p in image.pixels_mut() {
        let a = p[3] as u16;
        for c in &mut p.0[..3] {
            *c = ((*c as u16 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    let mut image = image::DynamicImage::ImageRgba8(image);
    if image.width().max(image.height()) > 1280 {
        image = image.thumbnail(1280, 1280);
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png)?;
    Ok(STANDARD.encode(png.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_inputs_without_secrets_or_automatic_sends() {
        let opt=Options::import(&json!({"Provider":"OpenAILegacy","OpenAIModel":"local","Input":"text","OpenAIAPIKey":"private","OpenAICustomURL":"http://127.0.0.1:1234/v1","AutoStartAnalyze":true})).unwrap();
        assert_eq!(
            opt.validate().unwrap().as_str(),
            "http://127.0.0.1:1234/v1/chat/completions"
        );
        assert!(!serde_json::to_string(&opt).unwrap().contains("private"));
        for url in [
            "http://example.org",
            "https://user@example.com",
            "https://x.test?q=1",
            "https://x.test/#key",
            "file:///tmp",
            "http://127.0.0.1.example.org",
        ] {
            let opt = Options::import(&json!({"OpenAICustomURL":url})).unwrap();
            assert!(opt.endpoint().is_err());
        }
    }
    #[test]
    fn request_and_response_shapes() {
        let mut opt = Options {
            model: "model".into(),
            prompt: "read".into(),
            key: "secret".into(),
            ..Default::default()
        };
        assert_eq!(
            opt.body("img".into())["input"][0]["content"][1]["image_url"],
            "data:image/png;base64,img"
        );
        assert_eq!(
            opt.result(&json!({"output":[{},{"content":[{"type":"output_text","text":"read"}]}]}))
                .unwrap(),
            "read"
        );
        opt.provider = Provider::Gemini;
        assert_eq!(
            opt.body("img".into())["contents"][0]["parts"][1]["inline_data"]["data"],
            "img"
        );
        assert_eq!(opt.result(&json!({"candidates":[{"content":{"parts":[{"thought":true,"text":"hide"},{"text":"yes"}]}}]})).unwrap(),"yes");
        for provider in [Provider::Legacy, Provider::OpenRouter] {
            opt.provider = provider;
            assert_eq!(
                opt.body("img".into())["messages"][0]["content"][0]["text"],
                "read"
            );
            assert_eq!(
                opt.result(&json!({"choices":[{"message":{"content":"yes"}}]}))
                    .unwrap(),
                "yes"
            );
            assert!(opt.result(&json!({"error":"secret"})).is_err());
        }
    }
    #[test]
    fn loopback_sees_only_a_resized_flat_image() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&client);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let headers = headers.to_ascii_lowercase();
            assert!(headers.starts_with("post /v1/chat/completions "));
            let length = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut data = vec![0; length];
            reader.read_exact(&mut data).unwrap();
            let body: Value = serde_json::from_slice(&data).unwrap();
            let png = body["messages"][0]["content"][1]["image_url"]["url"]
                .as_str()
                .unwrap()
                .split_once(',')
                .unwrap()
                .1;
            let file = image::load_from_memory(&STANDARD.decode(png).unwrap())
                .unwrap()
                .into_rgba8();
            assert_eq!(file.width(), 1280);
            assert!(file.pixels().all(|p| p.0 == [255; 4]));
            let reply = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.len(),
                reply
            )
            .unwrap();
        });
        let opt = Options {
            provider: Provider::Legacy,
            url,
            model: "test".into(),
            prompt: "read".into(),
            ..Default::default()
        };
        let result = opt.send(RgbaImage::from_pixel(1536, 6, image::Rgba([1, 2, 3, 0])));
        assert_eq!(result.unwrap(), "ok");
        task.join().unwrap();
    }
}
