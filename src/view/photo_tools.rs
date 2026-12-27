use super::*;
use crate::photos::{self, Action, Batch, Ink, Kind, Mode, Recipe, Sample, Stamp};
use gpui_kit::component::input::{Input, InputState};
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

const WIDTH: usize = 0;
const HEIGHT: usize = 1;
const TEXT_MARK: usize = 2;
const SIZE: usize = 3;
const ALPHA: usize = 4;
const MARGIN: usize = 5;
const ANGLE: usize = 6;
const QUALITY: usize = 7;
const SCALE: usize = 8;
const PATTERN: usize = 9;
type Fields = [Entity<InputState>; 10];

struct Decal {
    texture: Arc<RenderImage>,
    size: [f32; 2],
    margin: [f32; 2],
    aspect: f32,
    bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    grab: Option<[f32; 2]>,
}
impl Decal {
    fn new((w, h): (u32, u32), layer: photos::Layer) -> Self {
        let (w, h) = (w as f32, h as f32);
        let margin = layer.margin as f32;
        Self {
            size: [
                layer.pixels.width() as f32 / w,
                layer.pixels.height() as f32 / h,
            ],
            margin: [margin / w, margin / h],
            aspect: w / h,
            texture: editor::render(layer.pixels),
            bounds: Default::default(),
            grab: None,
        }
    }
    fn span(&self, i: usize) -> f32 {
        (1. - self.size[i] - 2. * self.margin[i]).max(0.)
    }
    fn origin(&self, pos: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| self.margin[i] + pos[i] * self.span(i))
    }
    fn move_to(&mut self, point: Point<Pixels>, pos: &mut [f32; 2], start: bool) {
        let area = self.bounds.get();
        let mouse = [
            (point.x - area.origin.x) / area.size.width.max(px(1.)),
            (point.y - area.origin.y) / area.size.height.max(px(1.)),
        ];
        if start {
            let left = self.origin(*pos);
            let inside = (0..2).all(|i| (left[i]..=left[i] + self.size[i]).contains(&mouse[i]));
            self.grab = Some(std::array::from_fn(|i| {
                if inside {
                    mouse[i] - left[i]
                } else {
                    self.size[i] / 2.
                }
            }));
        }
        if let Some(grab) = self.grab {
            for i in 0..2 {
                if self.span(i) > 0.00001 {
                    pos[i] = ((mouse[i] - grab[i] - self.margin[i]) / self.span(i)).clamp(0., 1.);
                }
            }
        }
    }
    fn surface(&self, w: &Window, cx: &Cx, frame: Arc<RenderImage>, pos: [f32; 2]) -> Div {
        let viewport = w.viewport_size();
        let width = (f32::from(viewport.width) - 286.)
            .min((f32::from(viewport.height) - 235.) * self.aspect)
            .max(1.);
        let height = (width / self.aspect).max(1.);
        let bounds = self.bounds.clone();
        let [left, top] = self.origin(pos);
        let stop = |s: &mut Shell, _: &MouseUpEvent, _: &mut Window, cx: &mut Cx| {
            if let Some(decal) = s.photos.as_mut().and_then(|p| p.decal.as_mut()) {
                decal.grab = None;
                cx.notify()
            }
        };
        div()
            .relative()
            .w(px(width))
            .h(px(height))
            .cursor(CursorStyle::Crosshair)
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(img(frame).size_full().object_fit(ObjectFit::Fill))
            .child(
                img(self.texture.clone())
                    .absolute()
                    .top(relative(top))
                    .left(relative(left))
                    .w(relative(self.size[0]))
                    .h(relative(self.size[1]))
                    .object_fit(ObjectFit::Fill),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    if !s.busy
                        && let Some(p) = &mut s.photos
                        && let Some(layer) = &mut p.decal
                    {
                        layer.move_to(e.position, &mut p.position, true);
                        w.focus(&s.focus, cx);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if !s.busy
                    && let Some(p) = &mut s.photos
                    && let Some(layer) = &mut p.decal
                    && layer.grab.is_some()
                {
                    if e.pressed_button == Some(MouseButton::Left) {
                        layer.move_to(e.position, &mut p.position, false);
                    } else {
                        layer.grab = None;
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(stop))
            .on_mouse_up_out(MouseButton::Left, cx.listener(stop))
    }
}

pub struct Photos {
    kind: Kind,
    files: Vec<PathBuf>,
    pos: usize,
    folder: PathBuf,
    fields: Option<Fields>,
    mode: Mode,
    format: &'static str,
    quality: u8,
    sizes: [bool; 6],
    logo: Option<Arc<image::RgbaImage>>,
    font: Arc<OnceLock<Option<fontdue::Font>>>,
    position: [f32; 2],
    decal: Option<Decal>,
    output_tab: bool,
    sample: Option<Sample>,
    preview: Option<Arc<RenderImage>>,
    pending: Arc<AtomicBool>,
    export: Option<Arc<AtomicBool>>,
    session: Arc<()>,
}
impl Drop for Photos {
    fn drop(&mut self) {
        self.pending.store(true, Ordering::Relaxed);
        if let Some(stop) = &self.export {
            stop.store(true, Ordering::Relaxed);
        }
    }
}
impl Photos {
    fn new(kind: Kind, files: Vec<PathBuf>, cfg: &Config) -> Self {
        let format = if kind == Kind::Convert {
            match cfg.format.to_ascii_lowercase().as_str() {
                "jpg" | "jpeg" => "jpg",
                "webp" => "webp",
                "bmp" => "bmp",
                _ => "png",
            }
        } else {
            "png"
        };
        Self {
            kind,
            files,
            pos: 0,
            folder: cfg.folder.clone(),
            fields: None,
            mode: Mode::Fit,
            format,
            quality: cfg.quality.clamp(1, 100),
            sizes: [true; 6],
            logo: None,
            font: Default::default(),
            position: [1., 1.],
            decal: None,
            output_tab: false,
            sample: None,
            preview: None,
            pending: Default::default(),
            export: None,
            session: Arc::new(()),
        }
    }
    pub(super) fn prepare(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        if self.fields.is_some() {
            return false;
        }
        let (x, y) = if self.kind == Kind::Split {
            ("3", "2")
        } else {
            ("1920", "1080")
        };
        let quality = self.quality.to_string();
        let pattern = match self.kind {
            Kind::Resize => "$filename_resized",
            Kind::Split => "$filename",
            Kind::Mark => "$filename_watermarked",
            Kind::Icon => "$filename_icon",
            Kind::Convert => "$filename_converted",
        };
        let fields = [
            x, y, "© RustX", "48", "70", "24", "0", &quality, "25", pattern,
        ]
        .map(|v| {
            let field = cx.new(|cx| InputState::new(w, cx).default_value(v.to_owned()));
            cx.subscribe(&field, |s, field, e: &component::input::InputEvent, cx| {
                if matches!(e, component::input::InputEvent::Change)
                    && s.photos
                        .as_ref()
                        .and_then(|p| p.fields.as_ref())
                        .is_some_and(|f| f.contains(&field))
                {
                    s.preview_photo(cx)
                }
            })
            .detach();
            field
        });
        self.fields = Some(fields);
        self.sample.is_some()
    }
    fn recipe(&self, cx: &Cx) -> Result<Recipe> {
        let fields = self
            .fields
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!(tr!("Loading…", "Загрузка…")))?;
        let value = |i: usize| fields[i].read(cx).value();
        let number = |i| {
            value(i)
                .trim()
                .parse::<u32>()
                .map_err(|_| anyhow::anyhow!(tr!("Enter whole numbers", "Введите целые числа")))
        };
        photos::name(&value(PATTERN), &self.files[self.pos], self.pos)?;
        let action =
            match self.kind {
                Kind::Resize => Action::Resize((number(WIDTH)?, number(HEIGHT)?), self.mode),
                Kind::Split => Action::Split((number(WIDTH)?, number(HEIGHT)?)),
                Kind::Icon => Action::Icon(self.sizes),
                Kind::Convert => Action::Convert,
                Kind::Mark => Action::Mark(Stamp {
                    ink: self.logo.clone().map(Ink::Logo).unwrap_or_else(|| {
                        Ink::Text(value(TEXT_MARK).to_string(), self.font.clone())
                    }),
                    size: number(if self.logo.is_some() { SCALE } else { SIZE })?,
                    opacity: number(ALPHA)?,
                    margin: number(MARGIN)?,
                    degrees: value(ANGLE).trim().parse().map_err(|_| {
                        anyhow::anyhow!(tr!("Enter an angle in degrees", "Введите угол в градусах"))
                    })?,
                    position: self.position,
                }),
            };
        let quality = if self.format == "jpg" {
            let q = number(QUALITY)?;
            anyhow::ensure!(
                (1..=100).contains(&q),
                tr!("JPEG quality 1–100", "Качество JPEG от 1 до 100")
            );
            q as u8
        } else {
            90
        };
        let recipe = Recipe {
            action,
            format: self.format,
            quality,
        };
        recipe.count(self.files.len())?;
        if let Some(s) = &self.sample {
            recipe.dimensions(s.size)?;
        }
        Ok(recipe)
    }
    fn clear(&mut self, cx: &mut Cx) {
        self.pending.store(true, Ordering::Relaxed);
        if let Some(layer) = self.decal.take() {
            cx.drop_image(layer.texture, None);
        }
        if let Some(frame) = self.preview.take() {
            cx.drop_image(frame, None);
        }
    }
}
#[derive(Clone, Copy)]
enum Pick {
    Add,
    Folder,
    Logo,
}
impl Shell {
    pub(crate) fn pick_photos(&mut self, kind: Kind, plan: Arc<Config>, cx: &mut Cx) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr!("Choose images", "Выберите изображения").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(files))) = picker.await {
                let _ = weak.update(cx, |s, cx| {
                    if !s.busy
                        && s.photos.is_none()
                        && s.trim.is_none()
                        && s.text_draft.is_none()
                        && s.batch.is_none()
                        && s.prompt.is_none()
                    {
                        s.open_photos(kind, files, &plan, cx);
                    }
                });
            }
        })
        .detach()
    }
    pub(crate) fn open_photos(
        &mut self,
        kind: Kind,
        files: Vec<PathBuf>,
        plan: &Config,
        cx: &mut Cx,
    ) {
        if files.is_empty() || self.busy {
            return;
        }
        if files.len() > photos::LIMIT {
            return self.fail(
                tr!("Choose up to 32 pictures", "Выберите до 32 изображений"),
                cx,
            );
        }
        self.photos = Some(Photos::new(kind, files, plan));
        self.load_photo(cx);
    }
    fn load_photo(&mut self, cx: &mut Cx) {
        let Some(p) = &mut self.photos else { return };
        if self.busy {
            return;
        }
        p.clear(cx);
        p.sample = None;
        let path = p.files[p.pos].clone();
        self.run(
            tr!("Reading image…", "Читаю изображение…"),
            cx,
            move || Sample::load(&path),
            |s, sample, cx| {
                if let Some(p) = &mut s.photos {
                    p.sample = Some(sample);
                    s.preview_photo(cx);
                }
            },
        );
    }
    pub(super) fn preview_photo(&mut self, cx: &mut Cx) {
        let Some(p) = &mut self.photos else { return };
        if self.busy || p.fields.is_none() {
            return;
        }
        let Some(sample) = p.sample.clone() else {
            return;
        };
        p.pending.store(true, Ordering::Relaxed);
        let recipe = match p.recipe(cx) {
            Ok(r) => r,
            Err(e) => {
                p.clear(cx);
                return self.fail(e, cx);
            }
        };
        let token = Arc::new(AtomicBool::new(false));
        p.pending = token.clone();
        self.message("", cx);
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(95))
                .await;
            if token.load(Ordering::Relaxed) {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { recipe.preview(&sample) })
                .await;
            if token.load(Ordering::Relaxed) {
                return;
            }
            let _ = weak.update(cx, |s, cx| {
                let Some(p) = &mut s.photos else { return };
                p.clear(cx);
                match result {
                    Ok(img) => {
                        p.decal = img
                            .layer
                            .map(|layer| Decal::new(img.base.dimensions(), layer));
                        p.preview = Some(editor::render(img.base));
                        s.message("", cx);
                    }
                    Err(e) => s.fail(e, cx),
                }
            });
        })
        .detach();
    }
    fn update_photo(&mut self, cx: &mut Cx, edit: impl FnOnce(&mut Photos)) {
        if !self.busy
            && let Some(p) = &mut self.photos
        {
            edit(p);
            self.preview_photo(cx);
        }
    }
    fn change_photo(&mut self, offset: i32, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(p) = &mut self.photos else { return };
        if offset == 0 {
            if p.files.len() == 1 {
                return self.close_photos(cx);
            }
            p.files.remove(p.pos);
            p.pos = p.pos.min(p.files.len() - 1);
        } else {
            p.pos = (p.pos as i32 + offset).rem_euclid(p.files.len() as i32) as usize;
        }
        self.load_photo(cx);
    }
    pub(super) fn add_photos(&mut self, paths: &[PathBuf], cx: &mut Cx) {
        let Some(p) = &mut self.photos else { return };
        if self.busy {
            return;
        }
        let mut files = p.files.clone();
        for path in paths {
            if !files.contains(path) {
                files.push(path.clone());
            }
            if files.len() > photos::LIMIT {
                return self.fail(
                    tr!("Choose up to 32 pictures", "Выберите до 32 изображений"),
                    cx,
                );
            }
        }
        if files.len() > p.files.len() {
            p.pos = p.files.len();
            p.files = files;
            self.load_photo(cx);
        }
    }
    fn choose_photo_option(&mut self, pick: Pick, cx: &mut Cx) {
        let Some(p) = &self.photos else { return };
        if self.busy {
            return;
        }
        let session = p.session.clone();
        let folder = matches!(pick, Pick::Folder);
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: matches!(pick, Pick::Add),
            prompt: Some(
                match pick {
                    Pick::Add => tr!("Add images", "Добавить изображения"),
                    Pick::Logo => tr!("Choose logo", "Выбрать логотип"),
                    Pick::Folder => tr!("Save copies here", "Сохранить копии здесь"),
                }
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && !paths.is_empty()
            {
                let _ = weak.update(cx, move |s, cx| {
                    let Some(p) = &mut s.photos else { return };
                    if !Arc::ptr_eq(&session, &p.session) || s.busy {
                        return;
                    }
                    match pick {
                        Pick::Folder => {
                            p.folder = paths[0].clone();
                            s.message("", cx);
                        }
                        Pick::Add => s.add_photos(&paths, cx),
                        Pick::Logo => s.run(
                            tr!("Reading logo…", "Читаю логотип…"),
                            cx,
                            move || photos::logo(&paths[0]),
                            |s, logo, cx| s.update_photo(cx, |p| p.logo = Some(Arc::new(logo))),
                        ),
                    }
                });
            }
        })
        .detach()
    }
    pub(crate) fn close_photos(&mut self, cx: &mut Cx) {
        if self.busy {
            if let Some(stop) = self.photos.as_ref().and_then(|p| p.export.as_ref()) {
                stop.store(true, Ordering::Relaxed);
                self.message(tr!("Cancelling…", "Отмена…"), cx);
            }
            return;
        }
        if let Some(mut p) = self.photos.take() {
            p.clear(cx);
        }
        self.message("", cx);
    }
    pub(super) fn export_photos(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(p) = &mut self.photos else { return };
        if !p.pending.load(Ordering::Relaxed) {
            return self.message(tr!("Wait for the preview", "Дождитесь предпросмотра"), cx);
        }
        if p.preview.is_none() {
            return;
        }
        let recipe = match p.recipe(cx) {
            Ok(r) => r,
            Err(e) => return self.fail(e, cx),
        };
        let total = recipe.count(p.files.len()).unwrap();
        let batch = Batch {
            files: p.files.clone(),
            pattern: p.fields.as_ref().unwrap()[PATTERN]
                .read(cx)
                .value()
                .to_string(),
            folder: p.folder.clone(),
            recipe,
            cancel: Default::default(),
        };
        p.export = Some(batch.cancel.clone());
        self.busy = true;
        self.message(tr!("Saving copies…", "Сохраняю копии…"), cx);
        cx.spawn(async move |weak, cx| {
            let (tx, rx) = async_channel::bounded(256);
            let work = cx.background_executor().spawn(async move {
                batch.export(move |path| {
                    let _ = tx.try_send(path);
                })
            });
            let mut paths = Vec::new();
            while let Ok(path) = rx.recv().await {
                paths.push(path);
                let n = paths.len();
                let _ = weak.update(cx, |s, cx| {
                    s.message(
                        tr_format!("Saved {n} of {total}", "Сохранено {n} из {total}"),
                        cx,
                    )
                });
            }
            let result = work.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                if let Some(p) = &mut s.photos {
                    p.export = None;
                }
                let n = paths.len();
                if let Err(e) = result {
                    return s.fail(
                        tr_format!(
                            "{e} · Saved {n} of {total}",
                            "{e} · Сохранено {n} из {total}"
                        ),
                        cx,
                    );
                }
                s.close_photos(cx);
                if n == 1 {
                    s.local_files(paths, cx)
                } else {
                    if !cfg!(feature = "visual-tests")
                        && let Some(first) = paths.first()
                    {
                        cx.reveal_path(first);
                    }
                    s.message(
                        tr_format!("Saved locally · {n}", "Сохранено локально · {n}"),
                        cx,
                    );
                }
            });
        })
        .detach()
    }
}

impl Photos {
    pub(super) fn header(&self, cx: &Cx) -> Div {
        let file = self.files[self.pos]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut h = row()
            .px_3()
            .py_2()
            .gap_1()
            .child(tool(
                cx,
                "photo-back",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| s.close_photos(cx),
            ))
            .child(title(label(self.kind.job())))
            .child(muted(file).ml_2().flex_1());
        if self.export.is_some() {
            return h.child(btn(
                cx,
                "photo-stop",
                tr!("Cancel", "Отмена"),
                I::Square,
                |s, cx| s.close_photos(cx),
            ));
        }
        if self.files.len() > 1 {
            h = h
                .child(tool(
                    cx,
                    "photo-prev",
                    tr!("Previous image", "Предыдущее изображение"),
                    I::ChevronUp,
                    |s, cx| s.change_photo(-1, cx),
                ))
                .child(muted(format!("{} / {}", self.pos + 1, self.files.len())))
                .child(tool(
                    cx,
                    "photo-next",
                    tr!("Next image", "Следующее изображение"),
                    I::ChevronDown,
                    |s, cx| s.change_photo(1, cx),
                ))
                .child(tool(
                    cx,
                    "photo-remove",
                    tr!("Remove from batch", "Убрать из списка"),
                    I::X,
                    |s, cx| s.change_photo(0, cx),
                ));
        }
        h.child(tool(
            cx,
            "photo-add",
            tr!("Add images", "Добавить изображения"),
            I::ImagePlus,
            |s, cx| s.choose_photo_option(Pick::Add, cx),
        ))
    }
    fn options(&self, cx: &Cx, compact: bool, tabbed: bool) -> Div {
        let Some(f) = &self.fields else { return col() };
        let mut panel = col().gap_2().pr_1();
        let edit = !tabbed || !self.output_tab;
        if tabbed {
            let mut tabs = row().gap_1();
            let output = if self.kind == Kind::Icon {
                "ICO".into()
            } else {
                self.format.to_uppercase()
            };
            for (file, label) in [
                (false, tr!("Edit", "Правка").to_owned()),
                (true, tr_format!("File · {output}", "Файл · {output}")),
            ] {
                tabs = tabs.child(chip(
                    cx,
                    ("photo-tab", file as usize),
                    label,
                    file == self.output_tab,
                    move |s, cx| {
                        if let Some(p) = &mut s.photos {
                            p.output_tab = file;
                            cx.notify();
                        }
                    },
                ));
            }
            panel = panel.child(tabs);
        }
        let field = |i: usize, name: &'static str| {
            row()
                .child(muted(name).flex_1())
                .child(div().w(px(78.)).child(Input::new(&f[i]).aria_label(name)))
        };
        if edit && matches!(self.kind, Kind::Resize | Kind::Split) {
            let grid = self.kind == Kind::Split;
            panel = panel
                .child(field(
                    WIDTH,
                    if grid {
                        tr!("Columns", "Столбцы")
                    } else {
                        tr!("Width · px", "Ширина · px")
                    },
                ))
                .child(field(
                    HEIGHT,
                    if grid {
                        tr!("Rows", "Строки")
                    } else {
                        tr!("Height · px", "Высота · px")
                    },
                ));
            if grid {
                panel = panel.child(muted(tr!(
                    "Row by row · PNG by default",
                    "По строкам · по умолчанию PNG"
                )));
            } else {
                let mut modes = row().gap_1().flex_wrap();
                for (i, (mode, name)) in [
                    (Mode::Fit, tr!("Fit", "Вписать")),
                    (Mode::Fill, tr!("Fill", "Заполнить")),
                    (Mode::Stretch, tr!("Stretch", "Растянуть")),
                    (Mode::Inside, tr!("Inside", "В пределах")),
                ]
                .into_iter()
                .enumerate()
                {
                    modes = modes.child(chip(
                        cx,
                        ("photo-mode", i),
                        name,
                        self.mode == mode,
                        move |s, cx| s.update_photo(cx, |p| p.mode = mode),
                    ));
                }
                panel = panel.child(modes).child(muted(match self.mode {
                    Mode::Fit => tr!("Pad to the chosen size", "Добавить поля до нужного размера"),
                    Mode::Fill => tr!("Crop around the center", "Обрезать по центру"),
                    Mode::Stretch => tr!("Change aspect ratio", "Изменить пропорции"),
                    Mode::Inside => tr!(
                        "Keep ratio without padding",
                        "Сохранить пропорции без полей"
                    ),
                }));
            }
        }
        if self.kind == Kind::Icon {
            if !edit {
                return panel;
            }
            let mut list = row().gap_1().flex_wrap();
            for (i, n) in photos::SIZES.into_iter().enumerate() {
                list = list.child(chip(
                    cx,
                    ("photo-size", i),
                    format!("{n} px"),
                    self.sizes[i],
                    move |s, cx| s.update_photo(cx, |p| p.sizes[i] = !p.sizes[i]),
                ));
            }
            return panel
                .child(title(tr!("Icon sizes", "Размеры значка")))
                .child(list)
                .child(muted(tr!(
                    "One .ico per source image",
                    "Один .ico на изображение"
                )));
        }
        if edit && self.kind == Kind::Mark {
            let logo = self.logo.is_some();
            panel = panel.child(
                row()
                    .gap_1()
                    .child(chip(
                        cx,
                        "use-text",
                        tr!("Text", "Текст"),
                        !logo,
                        |s, cx| s.update_photo(cx, |p| p.logo = None),
                    ))
                    .child(
                        btn(
                            cx,
                            "use-logo",
                            tr!("Logo…", "Логотип…"),
                            I::Image,
                            |s, cx| s.choose_photo_option(Pick::Logo, cx),
                        )
                        .when(logo, primary),
                    ),
            );
            if !logo {
                panel = panel.child(
                    Input::new(&f[TEXT_MARK])
                        .aria_label(tr!("Watermark text", "Текст водяного знака")),
                );
            }
            let (index, unit) = if logo {
                (SCALE, tr!("Width · %", "Ширина · %"))
            } else {
                (SIZE, tr!("Text · px", "Шрифт · px"))
            };
            if compact {
                let small = |i: usize, name: &'static str| {
                    row()
                        .gap_1()
                        .flex_1()
                        .child(muted(name).flex_1())
                        .child(div().w(px(52.)).child(Input::new(&f[i]).aria_label(name)))
                };
                panel = panel
                    .gap_1()
                    .child(
                        row()
                            .child(small(
                                index,
                                if logo {
                                    tr!("Size %", "Разм. %")
                                } else {
                                    tr!("Font px", "Шрифт")
                                },
                            ))
                            .child(small(ALPHA, tr!("Alpha %", "Альфа %"))),
                    )
                    .child(
                        row()
                            .child(small(MARGIN, tr!("Inset", "Отступ")))
                            .child(small(ANGLE, tr!("Angle °", "Угол °"))),
                    );
            } else {
                panel = panel
                    .child(field(index, unit))
                    .child(field(ALPHA, tr!("Opacity · %", "Видимость · %")))
                    .child(field(MARGIN, tr!("Margin · px", "Отступ · px")))
                    .child(field(ANGLE, tr!("Rotation · °", "Угол · °")));
            }
            let mut grid = col();
            let points = [
                tr!("Top left", "Слева вверху"),
                tr!("Top", "Вверху"),
                tr!("Top right", "Справа вверху"),
                tr!("Left", "Слева"),
                tr!("Center", "В центре"),
                tr!("Right", "Справа"),
                tr!("Bottom left", "Слева внизу"),
                tr!("Bottom", "Внизу"),
                tr!("Bottom right", "Справа внизу"),
            ];
            for y in 0..3 {
                let mut line = row().gap_0();
                for x in 0..3 {
                    let i = 3 * y + x;
                    let name = points[i];
                    let pos = [x as f32 * 0.5, y as f32 * 0.5];
                    let selected = pos == self.position;
                    line = line.child(
                        button(cx, ("photo-anchor", i), name, move |s, cx| {
                            if let Some(p) = &mut s.photos {
                                p.position = pos;
                                cx.notify();
                            }
                        })
                        .size(px(24.))
                        .px_0()
                        .rounded_sm()
                        .bg(rgb(if selected { 0x603919 } else { PANEL }))
                        .child(
                            icon(if selected { I::Check } else { I::Circle })
                                .size(px(if selected { 15. } else { 7. })),
                        )
                        .when(selected, |c| c.text_color(rgb(ORANGE)))
                        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx)),
                    );
                }
                grid = grid.child(line);
            }
            panel = panel.child(
                row()
                    .child(
                        col()
                            .flex_1()
                            .child(muted(tr!("Position", "Положение")))
                            .child(muted(tr!("Drag on image", "Тяните на снимке"))),
                    )
                    .child(grid),
            );
        }
        if tabbed && edit {
            return panel;
        }
        let mut formats = row().gap_0().flex_wrap();
        for (i, (ext, name)) in [
            ("png", "PNG"),
            ("jpg", "JPEG"),
            ("webp", "WebP"),
            ("bmp", "BMP"),
        ]
        .into_iter()
        .enumerate()
        {
            formats = formats.child(
                chip(
                    cx,
                    ("photo-format", i),
                    name,
                    self.format == ext,
                    move |s, cx| s.update_photo(cx, |p| p.format = ext),
                )
                .px_1(),
            );
        }
        panel = panel
            .child(muted(tr!("Output format", "Формат файла")))
            .child(formats);
        if self.format == "jpg" {
            panel = panel.child(field(QUALITY, tr!("Quality", "Качество")));
        }
        if matches!(self.format, "bmp" | "jpg") {
            panel = panel.child(muted(tr!("White background", "Белый фон")));
        }
        panel
    }
    pub(super) fn body(&self, w: &Window, cx: &Cx, busy: bool) -> Div {
        let r = self.recipe(cx).ok();
        let count = r
            .as_ref()
            .and_then(|r| r.count(self.files.len()).ok())
            .unwrap_or_default();
        let mut surface = col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(0x202226));
        if let Some(frame) = &self.preview {
            surface = if let Some(layer) = &self.decal {
                surface.child(layer.surface(w, cx, frame.clone(), self.position))
            } else {
                surface.child(
                    img(frame.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            };
        } else {
            surface = surface.child(muted(if busy || !self.pending.load(Ordering::Relaxed) {
                tr!("Loading preview…", "Открываю…")
            } else {
                tr!("Check input", "Проверьте параметры")
            }));
        }
        let mut sizes = String::new();
        if let Some(sample) = &self.sample {
            let (w, h) = sample.size;
            sizes = format!("{w} × {h}");
            if let Some(r) = &r
                && let Ok((a, b)) = r.dimensions(sample.size)
            {
                if self.kind == Kind::Split {
                    sizes.push_str(&tr_format!("  →  {count} files", "  →  файлов {count}"));
                } else if (a, b) != (w, h) {
                    sizes.push_str(&format!("  →  {a} × {b}"));
                }
            }
        }
        let mut bottom = row().gap_2();
        let path = self.folder.to_string_lossy().to_string();
        bottom = bottom.child(
            button(
                cx,
                "photo-folder",
                tr!("Output folder", "Папка для копий"),
                |s, cx| s.choose_photo_option(Pick::Folder, cx),
            )
            .flex_1()
            .flex_shrink(1.)
            .justify_start()
            .child(icon(I::FolderOpen))
            .child(div().truncate().child(path.clone()))
            .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
        );
        if !busy && count > 0 && self.preview.is_some() && self.pending.load(Ordering::Relaxed) {
            bottom = bottom.child(primary(btn(
                cx,
                "photo-save",
                if count == 1 {
                    tr!("Save copy", "Сохранить копию").to_owned()
                } else {
                    tr_format!("Save {count} files", "Сохранить · {count}")
                },
                I::Save,
                |s, cx| s.export_photos(cx),
            )));
        } else {
            bottom = bottom.child(muted(if busy {
                tr!("Working…", "Обработка…")
            } else {
                tr!("Preview", "Просмотр")
            }));
        }
        let mut output = String::new();
        let options = if self.export.is_some() {
            col().child(muted(tr!("Saving copies…", "Сохранение копий…")))
        } else if let Some(fields) = &self.fields {
            let field = &fields[PATTERN];
            if let Ok(stem) = photos::name(&field.read(cx).value(), &self.files[self.pos], self.pos)
            {
                let ext = if self.kind == Kind::Icon {
                    "ico"
                } else {
                    self.format
                };
                let suffix = if self.kind == Kind::Split {
                    "_r01_c01"
                } else {
                    ""
                };
                output = format!("{stem}{suffix}.{ext}");
            }
            let name = tr!("Filename", "Имя файла");
            let compact = w.viewport_size().height < px(546.);
            let tabbed = match self.kind {
                Kind::Mark => w.viewport_size().height < px(720.),
                Kind::Resize => w.viewport_size().height < px(630.),
                Kind::Split | Kind::Icon => compact,
                Kind::Convert => false,
            };
            self.options(cx, compact, tabbed)
                .when(!tabbed || self.output_tab, |o| {
                    o.child(muted(name))
                        .child(Input::new(field).aria_label(name))
                        .child(muted("$filename  ·  $index"))
                })
        } else {
            col()
        };
        col()
            .flex_1()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        col()
                            .flex_1()
                            .gap_1()
                            .child(surface)
                            .child(muted(sizes))
                            .child(muted(output)),
                    )
                    .child(
                        div()
                            .w(px(234.))
                            .flex_shrink_0()
                            .id("photo-settings")
                            .overflow_y_scroll()
                            .child(options),
                    ),
            )
            .child(bottom)
    }
}

#[cfg(feature = "visual-tests")]
impl Photos {
    pub(crate) fn ready(&self) -> bool {
        self.pending.load(Ordering::Relaxed) && self.preview.is_some()
    }
    pub(crate) fn exercise_drag(&mut self) {
        let layer = self.decal.as_mut().unwrap();
        let bounds = layer.bounds.get();
        assert!(bounds.size.width > px(50.) && bounds.size.height > px(50.));
        let [x, y] = layer.origin(self.position);
        let center = bounds.origin
            + point(
                bounds.size.width * (x + layer.size[0] * 0.5),
                bounds.size.height * (y + layer.size[1] * 0.5),
            );
        layer.move_to(center, &mut self.position, true);
        layer.move_to(bounds.center(), &mut self.position, false);
        assert!(self.position.iter().all(|v| (*v - 0.5).abs() < 0.001));
        layer.move_to(bounds.origin, &mut self.position, false);
        assert_eq!(self.position, [0., 0.]);
    }
    pub(crate) fn demo(kind: Kind, cfg: &Config) -> Self {
        let mut p = Photos::new(
            kind,
            vec!["target/home.png".into(), "target/tools.png".into()],
            cfg,
        );
        p.sample = Some(Sample::load(&p.files[0]).unwrap());
        p
    }
    pub(crate) fn exercise(&self, w: &mut Window, cx: &mut Cx) {
        let Some(f) = &self.fields else { panic!() };
        let value = |field: usize, v: &str, cx: &mut Cx| {
            f[field].update(cx, |field, cx| {
                field.set_value(v, w, cx);
                cx.emit(component::input::InputEvent::Change);
            });
        };
        let mut value = value;
        value(WIDTH, "0", cx);
        assert!(self.recipe(cx).is_err());
        value(WIDTH, "5", cx);
        assert_eq!(
            self.recipe(cx).unwrap().count(self.files.len()).unwrap(),
            20
        );
    }
}
#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_photos(
    window: &AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut AsyncApp,
) {
    let out = tempfile::tempdir_in("target").unwrap();
    let files = vec![
        PathBuf::from("target/home.png"),
        PathBuf::from("target/tools.png"),
    ];
    shell.update(cx, |s, cx| {
        let mut plan = s.config.snapshot(None);
        let cfg = Arc::make_mut(&mut plan);
        cfg.folder = out.path().into();
        cfg.auto = true;
        s.open_photos(Kind::Split, files.clone(), cfg, cx);
    });
    for pass in 0..2 {
        for _ in 0..120 {
            window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
            if shell.update(cx, |s, _| s.photos.as_ref().is_some_and(Photos::ready)) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        shell.update(cx, |s, cx| {
            let p = s.photos.as_ref().unwrap();
            assert!(p.ready() && p.pos == pass, "{}", s.status);
            if pass == 0 {
                s.change_photo(1, cx)
            } else {
                s.export_photos(cx)
            }
        });
    }
    for _ in 0..200 {
        if shell.update(cx, |s, _| !s.busy) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    shell.update(cx, |s, _| {
        assert!(s.photos.is_none() && !s.busy, "{}", s.status)
    });
    assert_eq!(out.path().read_dir().unwrap().count(), 12);
    for file in files {
        let stem = file.file_stem().unwrap().to_string_lossy();
        let tile = out.path().join(format!("{stem}_r02_c03.png"));
        let (w, h) = image::image_dimensions(&file).unwrap();
        assert_eq!(
            image::image_dimensions(tile).unwrap(),
            (w - w * 2 / 3, h - h / 2)
        );
    }
    eprintln!("Image tools: switched sources, saved 12 tiles from two files locally");
}
