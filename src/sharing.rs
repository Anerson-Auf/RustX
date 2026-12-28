use anyhow::{Context, Result, ensure};
use reqwest::Url;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    Email,
    Facebook,
    Reddit,
    Pinterest,
    Tumblr,
    LinkedIn,
    #[serde(rename = "VK")]
    Vk,
    GoogleImageSearch,
    BingVisualSearch,
}

// ShareX numeric values are versioned separately in config/destinations.rs.
pub const ALL: [Service; 9] = [
    Service::Email,
    Service::Facebook,
    Service::Reddit,
    Service::Pinterest,
    Service::Tumblr,
    Service::LinkedIn,
    Service::Vk,
    Service::GoogleImageSearch,
    Service::BingVisualSearch,
];

impl Service {
    pub fn from_key(key: &str) -> Option<Self> {
        ALL.into_iter().find(|service| service.key() == key)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Email => "Email",
            Self::Facebook => "Facebook",
            Self::Reddit => "Reddit",
            Self::Pinterest => "Pinterest",
            Self::Tumblr => "Tumblr",
            Self::LinkedIn => "LinkedIn",
            Self::Vk => "VK",
            Self::GoogleImageSearch => "GoogleImageSearch",
            Self::BingVisualSearch => "BingVisualSearch",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Email => tr!("Email draft", "Черновик письма"),
            Self::GoogleImageSearch => "Google Lens",
            Self::BingVisualSearch => tr!("Bing Visual Search", "Поиск по фото Bing"),
            _ => self.key(),
        }
    }

    pub fn host(self) -> &'static str {
        match self {
            Self::Email => tr!("Default mail app", "Почтовое приложение"),
            Self::Facebook => "www.facebook.com",
            Self::Reddit => "www.reddit.com",
            Self::Pinterest => "www.pinterest.com",
            Self::Tumblr => "www.tumblr.com",
            Self::LinkedIn => "www.linkedin.com",
            Self::Vk => "vk.com",
            Self::GoogleImageSearch => "lens.google.com",
            Self::BingVisualSearch => "www.bing.com",
        }
    }

    /// The caller opens the resulting draft or search only on a user action.
    pub fn open_url(self, input: &str) -> Result<String> {
        crate::upload::check_url(input)?;
        let bad = tr!(
            "Check the link before sharing",
            "Проверьте ссылку перед отправкой"
        );
        // Avoid the browser's recovery of incomplete authorities like https:host.
        let (scheme, rest) = input.split_once("://").context(bad)?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        ensure!(
            (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
                && !authority.is_empty()
                && !authority.contains('@')
                && !input.contains('\\')
                && !input.as_bytes().windows(3).any(|s| {
                    s.eq_ignore_ascii_case(b"%0a") || s.eq_ignore_ascii_case(b"%0d") || s == b"%00"
                }),
            bad
        );

        let (path, field) = match self {
            Self::Email => ("", "body"),
            Self::Facebook => ("/sharer/sharer.php", "u"),
            Self::Reddit => ("/submit", "url"),
            Self::Pinterest => ("/pin/create/button/", "url"),
            Self::Tumblr => ("/widgets/share/tool", "canonicalUrl"),
            Self::LinkedIn => ("/sharing/share-offsite/", "url"),
            Self::Vk => ("/share.php", "url"),
            Self::GoogleImageSearch => ("/uploadbyurl", "url"),
            Self::BingVisualSearch => ("/images/search", "q"),
        };
        let mut target = if self == Self::Email {
            Url::parse("mailto:")?
        } else {
            Url::parse(&format!("https://{}{path}", self.host()))?
        };
        // Preserve the exact input, including signed query strings and fragments.
        // Encode it as data once, never as part of the target authority or path.
        {
            let mut query = target.query_pairs_mut();
            if self == Self::BingVisualSearch {
                query
                    .append_pair("view", "detailv2")
                    .append_pair("iss", "sbi")
                    .append_pair(field, &format!("imgurl:{input}"));
            } else {
                query.append_pair(field, input);
                if self == Self::Pinterest {
                    query.append_pair("media", input);
                }
            }
        }
        ensure!(
            target.as_str().len() <= 8192,
            tr!(
                "Link is too long to share",
                "Ссылка слишком длинная для отправки"
            )
        );
        Ok(target.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharex_destination_names_are_stable() {
        for service in ALL {
            let key = service.key();
            assert_eq!(Service::from_key(key), Some(service));
            assert_eq!(serde_json::to_value(service).unwrap(), key);
            assert_eq!(
                serde_json::from_value::<Service>(key.into()).unwrap(),
                service
            );
            assert!(!service.title().is_empty());
        }
        assert_eq!(Service::from_key("VK"), Some(Service::Vk));
        assert_eq!(
            Service::from_key("GoogleImageSearch"),
            Some(Service::GoogleImageSearch)
        );
        for other in [
            "CustomURLSharingService",
            "Pushbullet",
            "StumbleUpon",
            "Delicious",
            "Twitter",
            "7",
            "https://example.org",
        ] {
            assert!(Service::from_key(other).is_none());
        }
    }

    #[test]
    fn nested_links_cannot_change_a_destination_or_create_extra_parameters() {
        let input = "https://cdn.example.org/файл.png?k=a+b%20c&redirect=https://other.invalid#tag";
        for (service, host, path, key) in [
            (
                Service::Facebook,
                "www.facebook.com",
                "/sharer/sharer.php",
                "u",
            ),
            (Service::Reddit, "www.reddit.com", "/submit", "url"),
            (
                Service::Pinterest,
                "www.pinterest.com",
                "/pin/create/button/",
                "url",
            ),
            (
                Service::Tumblr,
                "www.tumblr.com",
                "/widgets/share/tool",
                "canonicalUrl",
            ),
            (
                Service::LinkedIn,
                "www.linkedin.com",
                "/sharing/share-offsite/",
                "url",
            ),
            (Service::Vk, "vk.com", "/share.php", "url"),
            (
                Service::GoogleImageSearch,
                "lens.google.com",
                "/uploadbyurl",
                "url",
            ),
            (
                Service::BingVisualSearch,
                "www.bing.com",
                "/images/search",
                "q",
            ),
        ] {
            let url = Url::parse(&service.open_url(input).unwrap()).unwrap();
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some(host));
            assert_eq!(service.host(), host);
            assert_eq!(url.path(), path);
            assert!(url.fragment().is_none());
            let mut pairs = url.query_pairs();
            if service == Service::BingVisualSearch {
                assert_eq!(pairs.next().unwrap(), ("view".into(), "detailv2".into()));
                assert_eq!(pairs.next().unwrap(), ("iss".into(), "sbi".into()));
                assert_eq!(
                    pairs.next().unwrap(),
                    (key.into(), format!("imgurl:{input}").into())
                );
            } else {
                assert_eq!(pairs.next().unwrap(), (key.into(), input.into()));
                if service == Service::Pinterest {
                    assert_eq!(pairs.next().unwrap(), ("media".into(), input.into()));
                }
            }
            assert!(pairs.next().is_none());
        }
    }

    #[test]
    fn email_opens_an_unaddressed_draft_with_one_body_field() {
        let input = "https://example.org/a?x=a+b&bcc=demo@example.org&subject=abc#tag";
        let target = Service::Email.open_url(input).unwrap();
        assert!(target.starts_with("mailto:?body="));
        assert!(!target.contains(['&', '+', '#']));
        let url = Url::parse(&target).unwrap();
        assert!(url.host_str().is_none());
        assert_eq!(url.path(), "");
        let mut query = url.query_pairs();
        assert_eq!(query.next().unwrap(), ("body".into(), input.into()));
        assert!(query.next().is_none());
    }

    #[test]
    fn rejects_credentials_local_files_controls_and_oversized_output() {
        for input in [
            "file:///C:/test.png",
            "data:text/plain,abc",
            "mailto:demo@example.org",
            "javascript:alert(1)",
            "https:example.org",
            "https:///example.org",
            "https://user:password@example.org",
            "https://@example.org",
            "https://example.org\\test",
            "https://example.org/a\nb",
            "https://example.org/?q=%0D%0abcc:test",
            "https://example.org/%00",
        ] {
            for service in ALL {
                assert!(service.open_url(input).is_err());
            }
        }
        let long = format!("https://example.org/{}", "s".repeat(4500));
        assert!(Service::Pinterest.open_url(&long).is_err());
        assert!(Service::Email.open_url("http://example.org/path").is_ok());
    }
}
