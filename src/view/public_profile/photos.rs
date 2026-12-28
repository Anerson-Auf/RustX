use super::*;

pub(super) fn sensitive(key: &str) -> bool {
    matches!(
        key,
        "APIKey" | "ConsumerSecret" | "UserToken" | "UserSecret" | "AuthToken"
    )
}

pub(super) struct Options {
    public: bool,
    friends: bool,
    family: bool,
    direct: bool,
    searchable: bool,
    safety: u8,
    kind: u8,
}

impl Options {
    pub(super) fn read(p: &Profile) -> Self {
        let public = p.0["Public"] == true;
        Self {
            public,
            friends: !public && p.0["Friends"] == true,
            family: !public && p.0["Family"] == true,
            direct: public && p.0["Direct"] == true,
            searchable: public && p.0["HideFromSearch"] == false,
            safety: p.field("SafetyLevel").parse().unwrap_or(0),
            kind: p.field("ContentType").parse().unwrap_or(0),
        }
    }

    pub(super) fn reset(&mut self) {
        self.public = false;
        self.friends = false;
        self.family = false;
        self.direct = false;
        self.searchable = false;
    }

    pub(super) fn write(&self, host: PublicHost, p: &mut Profile) {
        p.0["Public"] = self.public.into();
        if host == PublicHost::Flickr {
            p.0["Friends"] = self.friends.into();
            p.0["Family"] = self.family.into();
            p.0["Direct"] = self.direct.into();
            p.0["HideFromSearch"] = (!self.searchable).into();
            for (key, n) in [("SafetyLevel", self.safety), ("ContentType", self.kind)] {
                if n > 0 {
                    p.0[key] = n.to_string().into();
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Private,
    Public,
    Friends,
    Family,
    Direct,
    Search,
    Safety(u8),
    Kind(u8),
}

impl Choice {
    fn active(self, o: &Options) -> bool {
        match self {
            Self::Private => !o.public && !o.friends && !o.family,
            Self::Public => o.public,
            Self::Friends => o.friends,
            Self::Family => o.family,
            Self::Direct => o.direct,
            Self::Search => o.searchable,
            Self::Safety(n) => o.safety == n,
            Self::Kind(n) => o.kind == n,
        }
    }
    fn select(self, o: &mut Options) {
        match self {
            Self::Private => o.reset(),
            Self::Public if !o.public => {
                o.reset();
                o.public = true;
            }
            Self::Friends | Self::Family => {
                if o.public {
                    o.reset();
                }
                if matches!(self, Self::Friends) {
                    o.friends = !o.friends;
                } else {
                    o.family = !o.family;
                }
            }
            Self::Direct if o.public => o.direct = !o.direct,
            Self::Search if o.public => o.searchable = !o.searchable,
            Self::Safety(n) => o.safety = n,
            Self::Kind(n) => o.kind = n,
            _ => {}
        }
    }
}

impl PublicForm {
    fn photo_choices(
        &self,
        cx: &Cx,
        header: &'static str,
        items: &[(&'static str, &'static str, Choice)],
    ) -> Div {
        let mut line = row().gap_1().flex_wrap().child(muted(header));
        for &(id, label, choice) in items {
            line = line.child(chip(
                cx,
                id,
                label,
                choice.active(&self.photo),
                move |s, cx| {
                    if let Some((_, ProfileFields::Public(form))) = &mut s.draft
                        && form.host.is_photo_account()
                    {
                        form.exporting = false;
                        choice.select(&mut form.photo);
                        cx.notify();
                    }
                },
            ));
        }
        line
    }

    pub(super) fn photo_fields(&self, fields: Div, cx: &Cx) -> Div {
        use Choice::*;
        let pair = |a, al, b, bl| {
            row()
                .child(self.field(a, al).flex_1())
                .child(self.field(b, bl).flex_1())
        };
        let access = tr!("Visibility", "Доступ");
        let developer = tr!("Developer key", "Ключ разработчика");
        let publish = ("photo-public", tr!("Public", "Всем"), Public);
        if self.host == PublicHost::ImageShack {
            return fields
                .child(pair(
                    "APIKey",
                    developer,
                    "AuthToken",
                    tr!("Access token", "Токен доступа"),
                ))
                .child(pair(
                    "ThumbnailWidth",
                    tr!("Preview width · px", "Ширина превью · пикс."),
                    "ThumbnailHeight",
                    tr!("Preview height · px", "Высота превью · пикс."),
                ))
                .child(self.photo_choices(
                    cx,
                    access,
                    &[
                        ("photo-unlisted", tr!("Unlisted", "По ссылке"), Private),
                        publish,
                    ],
                ));
        }
        let default = tr!("Default", "Авто");
        fields
            .child(pair(
                "APIKey",
                developer,
                "ConsumerSecret",
                tr!("API secret", "Секрет приложения"),
            ))
            .child(pair(
                "UserToken",
                tr!("User token", "Токен пользователя"),
                "UserSecret",
                tr!("Token secret", "Секрет токена"),
            ))
            .child(pair(
                "Title",
                tr!("Title", "Заголовок"),
                "Tags",
                tr!("Tags", "Теги"),
            ))
            .child(self.field("Description", tr!("Description", "Описание")))
            .child(self.photo_choices(
                cx,
                access,
                &[
                    ("photo-private", tr!("Only me", "Только я"), Private),
                    ("photo-friends", tr!("Friends", "Друзья"), Friends),
                    ("photo-family", tr!("Family", "Семья"), Family),
                    publish,
                ],
            ))
            .when(self.photo.public, |fields| {
                fields.child(self.photo_choices(
                    cx,
                    tr!("Public photo", "Публикация"),
                    &[
                        (
                            "photo-search",
                            tr!("Include in search", "Показывать в поиске"),
                            Search,
                        ),
                        ("photo-direct", tr!("Direct link", "Прямая ссылка"), Direct),
                    ],
                ))
            })
            .child(self.photo_choices(
                cx,
                tr!("Type", "Тип"),
                &[
                    ("photo-kind-default", default, Kind(0)),
                    ("photo-kind-photo", tr!("Photo", "Фото"), Kind(1)),
                    (
                        "photo-kind-screen",
                        tr!("Screenshot", "Снимок экрана"),
                        Kind(2),
                    ),
                    ("photo-kind-other", tr!("Other", "Другое"), Kind(3)),
                ],
            ))
            .child(self.photo_choices(
                cx,
                tr!("Safety", "Контент"),
                &[
                    ("photo-level-default", default, Safety(0)),
                    ("photo-level-safe", tr!("Safe", "Безопасный"), Safety(1)),
                    (
                        "photo-level-moderate",
                        tr!("Moderate", "Умеренный"),
                        Safety(2),
                    ),
                    (
                        "photo-level-restricted",
                        tr!("Restricted", "Ограниченный"),
                        Safety(3),
                    ),
                ],
            ))
    }

    pub(super) fn photo_note(&self, p: &Profile) -> &'static str {
        if self.host == PublicHost::ImageShack {
            if self.host.needs_key(p) {
                tr!(
                    "Enter your own ImageShack developer key and account token. Unlisted images are accessible by link.",
                    "Введите свой ключ разработчика и токен ImageShack. Скрытые снимки доступны по ссылке."
                )
            } else if self.photo.public {
                tr!(
                    "All uploads from this profile are public, including automatic uploads.",
                    "Все снимки этого профиля публикуются, в том числе при автозагрузке."
                )
            } else {
                tr!(
                    "Anyone with the link can see the image. Set both dimensions to 0 to skip the preview.",
                    "Снимок доступен всем по ссылке. Чтобы отключить превью, задайте оба размера равными 0."
                )
            }
        } else if self.host.needs_key(p) {
            tr!(
                "Use your own Flickr API key and secret, plus a matching user token and token secret with write permission.",
                "Укажите свой ключ и секрет Flickr, а также выданные этому приложению токен пользователя и секрет токена с правом записи."
            )
        } else if self.photo.public {
            tr!(
                "All uploads from this profile are public. If a direct link is unavailable, the photo page is copied.",
                "Все снимки этого профиля публикуются. Если прямой ссылки нет, копируется ссылка на страницу фото."
            )
        } else {
            tr!(
                "Flickr controls who can open the photo page. Direct links are available only for public photos.",
                "Страница фото доступна выбранным пользователям Flickr. Прямые ссылки доступны только для открытых снимков."
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Options, PublicHost, Value};
    #[test]
    fn flickr_permissions_reset_without_losing_photo_metadata() {
        let mut p = PublicHost::Flickr.profile(&Value::Null);
        let mut o = Options::read(&p);
        Choice::Kind(2).select(&mut o);
        Choice::Public.select(&mut o);
        Choice::Direct.select(&mut o);
        Choice::Search.select(&mut o);
        o.write(PublicHost::Flickr, &mut p);
        assert!(p.0["Public"] == true && p.0["Direct"] == true && p.0["HideFromSearch"] == false);
        Choice::Friends.select(&mut o);
        Choice::Family.select(&mut o);
        assert!(o.friends && o.family && !o.public && !o.direct && !o.searchable);
        o.reset();
        o.write(PublicHost::Flickr, &mut p);
        assert_eq!(p.field("ContentType"), "2");
        assert!(p.0["Friends"] == false && p.0["Family"] == false && p.0["HideFromSearch"] == true);
    }
}
