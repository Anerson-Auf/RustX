mod choices;
mod saved;
pub use saved::Remembered;
mod effects_panel;
mod emoji;
mod guides;
pub use guides::Guides;
mod interaction;
mod pictures;
mod text;
use pictures::Placement;
mod mouse;
mod pixel_info;
pub use mouse::Click;
mod live;
#[cfg(feature = "visual-tests")]
pub(crate) use live::preview as preview_live;
mod pins;
mod targets;
mod toolbar;
pub use toolbar::ToolLayout;
#[derive(Default)]
pub struct EditorOptions {
    pub auto_scroll: bool,
    pub last: Option<Remembered>,
    pub guides: Guides,
    pub pixel_template: Option<Arc<str>>,
    pub tool_layout: Option<Arc<ToolLayout>>,
    pub windows: bool,
    pub controls: bool,
    pub effects: bool,
    pub preset: Vec<crate::effects::Effect>,
}
use crate::{
    editor::{self, Mark, Pt, Scene, Tool},
    native::{self, Rect},
};
use gpui_kit::{
    assets::IconName as I,
    component::{Icon, tooltip::Tooltip},
    prelude::*,
    *,
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub enum Finish {
    SaveAs,
    Choose,
    Measure,
    Save,
    Copy,
    Pin,
    Gif,
    Video,
    Upload,
    Ocr,
    ScanQr,
    Pick,
    Scroll,
    Interval,
}
impl Finish {
    pub fn live(self) -> bool {
        matches!(
            self,
            Self::Video | Self::Gif | Self::Scroll | Self::Interval
        )
    }

    fn allowed(self, file: bool, scene: &Scene) -> bool {
        !self.live() || (!file && scene.plain())
    }
}

// The initial crop spans the frozen desktop for drawing and preview.
// Only an explicit selection, file, preset or highlighted target can export it.
fn has_area(active: bool, cleared: bool, detected: Option<Rect>) -> bool {
    !cleared && (active || detected.is_some())
}
pub struct Choice {
    pub scene: Scene,
    pub rect: Rect,
    pub action: Finish,
}
enum Drag {
    Pan(Pt, Pt),
    Draw(Mark),
    Move(Pt, Mark, Option<usize>),
    Resize(Pt, Mark),
    Scale(usize, usize, Mark),
}
mod history;
use history::{Change, History};
mod layers;
fn image_coordinate(pos: i32, length: i32, zoom: f32, boundary: bool) -> i32 {
    // The final screen pixel must reach the exclusive edge, also on downscaled files.
    if boundary && pos > 0 && pos >= (length as f32 * zoom).round() as i32 - 1 {
        length
    } else {
        ((pos as f32 / zoom).round() as i32).clamp(0, length - 1)
    }
}

fn drag_endpoint(start: Pt, mut end: Pt, frame: Rect) -> Pt {
    // A one-pixel stroke along an exclusive edge belongs inside the frame.
    if start.0 == frame.w && end.0 == frame.w {
        end.0 -= 1;
    }
    if start.1 == frame.h && end.1 == frame.h {
        end.1 -= 1;
    }
    end
}

struct Selection {
    last: Option<Remembered>,
    selection_tool: Tool,
    patch_shape: Tool,
    annotation_tool: Tool,
    guides: Guides,
    pixel_template: Option<Arc<str>>,
    tool_layout: Option<Arc<ToolLayout>>,
    all_tools: bool,
    pointer: Pt,
    toolbar_hidden: bool,
    toolbar_screen: Option<Rect>,
    cleared: bool,
    auto_panel: bool,
    auto_scroll: bool,
    preset: Vec<crate::effects::Effect>,
    panel: Option<effects_panel::Panel>,
    emoji: Option<emoji::Picker>,
    panel_version: u64,
    panel_rendering: bool,
    targets: targets::Targets,
    hovered: Option<Rect>,
    viewport: Option<(f32, i32, i32)>,
    loading: bool,
    ruler: Option<Mark>,
    scene: Scene,
    preview: Option<Arc<RenderImage>>,
    desktop: Rect,
    review: Option<Rect>,
    monitor: Rect,
    file: bool,
    tool: Tool,
    drag: Option<Drag>,
    active: bool,
    extend: bool,
    focus: FocusHandle,
    done: async_channel::Sender<Choice>,
    quick: bool,
    default: Finish,
    color: u32,
    width: i32,
    history: History,
    hint: String,
    generation: u64,
    repainting: bool,
    picture_dirty: bool,
    preview_bounds: Option<Rect>,
    bottom: bool,
    typing: Option<text::Edit>,
    text_style: editor::TextStyle,
    selected: Option<usize>,
    ctrl_anchor: Option<Pt>,
    layer_clipboard: Option<(u32, Mark)>,
    clear_pending: bool,
    asking: bool,
}
fn popup() -> WindowOptions {
    WindowOptions {
        show: !cfg!(feature = "visual-tests"),
        focus: !cfg!(feature = "visual-tests"),
        kind: WindowKind::PopUp,
        titlebar: None,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        ..Default::default()
    }
}
// The component theme normally fills Root with an opaque background, even
// when the native swap chain has an alpha channel.
pub(crate) fn transparent_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>> {
    let opening = cx.open_window(
        WindowOptions {
            window_background: WindowBackgroundAppearance::Transparent,
            ..options
        },
        move |w, cx| {
            let view = build(w, cx);
            cx.new(|cx| gpui_kit::base::Root::new(view, w, cx).bg(transparent_black()))
        },
    );
    cx.spawn(async move |cx| {
        let window = opening.await?;
        let view = window
            .update(cx, |root, _, _| root.view().clone().downcast::<V>().ok())?
            .ok_or_else(|| anyhow::anyhow!("Overlay closed"))?;
        Ok((window.into(), view))
    })
}
pub enum Input {
    Preset(Rect),
    Frame(image::RgbImage),
    Viewed(Arc<RenderImage>),
    File(std::path::PathBuf),
    Effects(std::path::PathBuf, bool),
    Clipboard(Vec<u8>),
    Review {
        saved: Remembered,
        cursor: bool,
        delay_ms: u32,
    },
}
impl Input {
    pub fn clipboard(cx: &mut App) -> Option<Self> {
        cx.read_from_clipboard().and_then(|item| {
            item.entries.into_iter().find_map(|e| match e {
                ClipboardEntry::Image(img) => Some(Self::Clipboard(img.bytes)),
                ClipboardEntry::ExternalPaths(files) if files.paths().len() == 1 => {
                    Some(Self::File(files.paths()[0].clone()))
                }
                _ => None,
            })
        })
    }
    pub(crate) fn decode(self) -> anyhow::Result<image::RgbaImage> {
        self.decode_frame(false)
    }
    fn decode_frame(self, orient: bool) -> anyhow::Result<image::RgbaImage> {
        use image::ImageDecoder;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(160_000_000);
        let img = match self {
            Self::Preset(_) => anyhow::bail!(tr!(
                "Choose a file or image",
                "Выберите файл или изображение"
            )),
            Self::Frame(frame) => image::DynamicImage::ImageRgb8(frame),
            Self::Viewed(frame) => return crate::inspector::rgba(&frame),
            Self::Review {
                saved,
                cursor,
                delay_ms,
            } => {
                let frame = crate::media::capture_frame(Some(saved.rect), cursor, delay_ms)?;
                image::DynamicImage::ImageRgb8(frame)
            }
            Self::File(path) | Self::Effects(path, _) => {
                let (w, h) = image::image_dimensions(&path)?;
                anyhow::ensure!(
                    u64::from(w) * u64::from(h) <= 40_000_000,
                    tr!("Image too large", "Изображение слишком велико")
                );
                let mut reader = image::ImageReader::open(path)?;
                reader.limits(limits);
                let mut decoder = reader.into_decoder()?;
                anyhow::ensure!(
                    decoder.dimensions() == (w, h),
                    tr!(
                        "File changed while reading",
                        "Файл изменился во время чтения"
                    )
                );
                let rotation = if orient {
                    decoder.orientation().ok()
                } else {
                    None
                };
                let mut frame = image::DynamicImage::from_decoder(decoder)?;
                if let Some(rotation) = rotation {
                    frame.apply_orientation(rotation);
                }
                frame
            }
            Self::Clipboard(bytes) => {
                anyhow::ensure!(
                    bytes.len() <= 100 << 20,
                    tr!("Image exceeds 100 MB", "Изображение больше 100 МБ")
                );
                let mut reader =
                    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
                reader.limits(limits);
                reader.decode()?
            }
        };
        anyhow::ensure!(
            img.width() > 1
                && img.height() > 1
                && u64::from(img.width()) * u64::from(img.height()) <= 40_000_000,
            tr!("Unsupported dimensions", "Недопустимый размер изображения")
        );
        Ok(img.into_rgba8())
    }
}
pub fn select(
    cx: &mut App,
    default: Finish,
    quick: bool,
    cursor: bool,
    delay_ms: u32,
    input: Option<Input>,
    options: EditorOptions,
) -> Task<anyhow::Result<Option<Choice>>> {
    let m = native::monitor();
    let d = if input.is_none() && options.guides.monitor_only.unwrap_or(false) {
        m
    } else {
        native::desktop()
    };
    let (input, preset) = match input {
        Some(Input::Preset(rect)) => (None, Some(rect)),
        input => (input, None),
    };
    let file = input.is_some();
    let effects = if let Some(Input::Effects(_, decorate)) = &input {
        Some(*decorate)
    } else {
        None
    };
    let review = match &input {
        Some(Input::Review { saved, .. }) => Some(saved.rect),
        _ => None,
    };
    let capture = cx.background_spawn(async move {
        if matches!(default, Finish::Video | Finish::Gif) {
            crate::clips::process::check_recorder()?;
        }
        let layout = match &input {
            Some(Input::Review { saved, .. }) => saved.layout((0, 0))?,
            _ => None,
        };
        if let Some(rect) = preset {
            rect.validate()?
        }
        if let Some(Input::Viewed(frame)) = input {
            return Ok((frame, targets::Targets::default(), None));
        }
        if let Some(input) = input {
            return Ok::<_, anyhow::Error>((
                editor::render(input.decode()?),
                targets::Targets::default(),
                layout,
            ));
        }
        crate::media::wait_for_capture(delay_ms);
        let targets = if options.windows
            && preset.is_none()
            && !matches!(default, Finish::Measure | Finish::Pick)
        {
            targets::Targets::snapshot(d, options.controls)
        } else {
            targets::Targets::default()
        };
        let frame = native::grab(d, cursor)?;
        Ok((
            editor::render(image::DynamicImage::ImageRgb8(frame).into_rgba8()),
            targets,
            None,
        ))
    });
    cx.spawn(async move |cx| {
        let (frame,targets,layout) = capture.await?;
        if let Some(rect) = review {
            anyhow::ensure!(rect.w == frame.size(0).width.0 && rect.h == frame.size(0).height.0,
                tr!("Screen size changed. Select the region again.", "Размер экрана изменился. Выделите область заново."));
        }
        let d = if file { m } else { d };
        let pixels = Rect {
            w: frame.size(0).width.0,
            h: frame.size(0).height.0,
            ..d
        };
        let (done, rx) = async_channel::bounded(1);
        let (_handle, _selection) = cx
            .update(|cx| {
                gpui_kit::open_window(popup(), cx, move |w, cx| {
                    if !cfg!(feature = "visual-tests") {
                        native::overlay(native::hwnd(w), d);
                    }
                    cx.new(|cx| {
                        let focus = cx.focus_handle();
                        w.focus(&focus, cx);
                        cx.on_release(|s: &mut Selection, app| {
                            s.release_panel(app);
                            app.drop_image(s.scene.frame.clone(), None);
                            if let Some(img) = s.preview.take() {
                                app.drop_image(img, None)
                            }
                        })
                        .detach();
                        let mut crop = Mark {
                            patch: None,
                            picture: None,
                            style: Default::default(),
                            tool: Tool::Crop,
                            points: vec![(0, 0), (pixels.w, pixels.h)],
                            width: 2,
                            color: 0xff8222,
                            text: String::new(),
                        };
                        if let Some(area)=preset{
                            let (x,y)=(area.x-d.x,area.y-d.y);
                            crop.points=vec![(x,y),(x+area.w,y+area.h)];
                        }
                        let (x,y) = native::cursor();
                        let hovered = targets.at((x-d.x, y-d.y), w.modifiers().alt);
                        let mut selection=Selection {
                            last:options.last,selection_tool:Tool::Crop,patch_shape:Tool::Crop,annotation_tool:Tool::Arrow,
                            guides:options.guides,pointer:(x,y),toolbar_hidden:false,cleared:false,
                            toolbar_screen:if file {None} else {options.guides.saved_screen(d)},
                            pixel_template:options.pixel_template,
                            tool_layout:options.tool_layout,all_tools:false,
                            auto_panel:options.effects,
                            auto_scroll:options.auto_scroll,
                            preset:options.preset,
                            panel:None,emoji:None,panel_version:0,panel_rendering:false,
                            targets,hovered,
                            viewport: None,
                            loading:false,
                            ruler:None,
                            scene: Scene {
                                effects:None,
                                font:Default::default(),
                                frame,
                                crop,
                                marks: vec![],
                            },
                            desktop: pixels,
                            review,
                            file,
                            monitor: m,
                            preview: None,
                            tool: if default==Finish::Measure{Tool::Ruler}else if default == Finish::Pick {
                                Tool::Pick
                            } else if review.is_some() || preset.is_some(){
                                Tool::Move
                            } else {
                                Tool::Crop
                            },
                            drag: None,
                            active: file||preset.is_some(),
                            extend: false,
                            focus,
                            done,
                            quick: quick && !file,
                            default,
                            color: 0xff512d,
                            width: 4,
                            history: History::default(),
                            hint: if preset.is_some(){
                                tr!("Check the recording area · Enter to start · Esc to cancel","Проверьте область записи · Enter для старта · Esc для отмены").into()
                            }else if review.is_some() {
                                tr!(
                                    "New capture. Check sensitive details and redact again before saving.",
                                    "Новый снимок. Проверьте данные и заново закройте их перед сохранением."
                                ).into()
                            } else {
                                String::new()
                            },
                            generation: 0,
                            repainting: false,
                            picture_dirty: false,
                            preview_bounds: None,
                            bottom: false,
                            typing: None, text_style:Default::default(),selected:None,ctrl_anchor:None,
                            layer_clipboard:None,clear_pending:false,
                            asking:file && default==Finish::Choose && effects.is_none() && !options.effects,
                        };
                        if let Some(layout)=layout{
                            layout.apply(&mut selection.scene);
                            selection.refresh(cx);
                        }
                        if let Some(decorate)=effects{selection.open_panel(decorate,cx)}
                        else if options.effects && file && review.is_none(){selection.open_panel(false,cx)}
                        selection
                    })
                })
            })
            .await?;
        #[cfg(feature = "visual-tests")]
        {
            if effects==Some(true){
                for _ in 0..80{
                    if !_selection.update(cx,|s,_|s.panel_rendering){break}
                    cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
                }
                _selection.update(cx,|s,cx|{
                    s.check_panel();
                    s.release_panel(cx);
                });
            }
            _selection.update(cx, |s,cx|{
                s.active=false;
                s.monitor=Rect{x:0,y:0,w:824,h:568};
                s.desktop.x=0;
                s.desktop.y=0;
                s.viewport=Some((1.,0,0));
                s.bottom=true;
                s.tool=Tool::Crop;
                cx.notify()
            });
            _handle.update(cx,|_,w,_|w.resize(size(px(824.),px(568.))))?;
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            let highlighted=Rect{x:20,y:90,w:190,h:68};
            _handle.update(cx,|_,w,cx|{
                // Resizing can deliver mouse motion even to the hidden test window.
                _selection.update(cx, |s,cx|{
                    s.hovered=Some(highlighted);
                    cx.notify()
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/detected.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.file=false;
                    s.monitor=s.desktop;
                    s.guides.crosshair=Some(true);
                    s.pointer=(210,128);
                    cx.notify()
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/lens.png").unwrap();
                _selection.update(cx,|s,cx|{
                    let press=|key|KeyDownEvent{keystroke:Keystroke::parse(key).unwrap(),is_held:false,prefer_character_input:false};
                    let profile=serde_json::json!({"ToolbarItems":[
                        {"Id":"RegionRectangle","Hotkey":"Tab"},
                        {"Id":"RegionFreehand","Hotkey":"L"},
                        {"Id":"RegionEllipse","Hotkey":"E"},
                        {"Id":"Arrow","Hotkey":"A","BeginGroup":true,"SpacerWidth":6},
                        {"Id":"Pixelate","Hotkey":"P"},
                        {"Id":"Image","Hotkey":"I"},
                        {"Id":"Emoji","Hotkey":"J"},
                        {"Id":"Select","Hotkey":"V","BeginGroup":true},
                        {"Id":"Rectangle","IsVisible":false,"Hotkey":"R"}
                    ]});
                    s.tool_layout=ToolLayout::import(&profile,&mut 0);
                    s.guides.compact=Some(true);
                    s.guides.custom_size=Some(true);
                    s.guides.button_size=Some(38);
                    s.key(&press("f6"),w,cx);
                    s.key(&press("j"),w,cx);
                    assert!(s.tool==Tool::Emoji);
                    s.key(&press("i"),w,cx);
                    assert!(s.tool==Tool::Picture && s.done.is_empty());
                    s.key(&press("r"),w,cx);
                    assert!(s.tool==Tool::Box);
                    s.key(&press("v"),w,cx);
                    assert!(s.tool==Tool::Move && s.done.is_empty());
                    s.key(&press("p"),w,cx);
                    assert!(s.tool==Tool::Pixel && s.done.is_empty());
                    s.key(&press("f5"),w,cx);
                    assert!(s.all_tools);
                    s.key(&press("f5"),w,cx);
                    assert!(!s.all_tools);
                    s.hint.clear();
                    cx.notify()
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/region-toolbar.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.toolbar_screen=Some(s.monitor);
                    s.guides.toolbar_position=Some((s.monitor.w-4,s.monitor.h-4));
                    cx.notify()
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/floating-bar.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.move_bar();
                    assert!(s.toolbar_screen.is_none());
                    s.guides.toolbar_position=None;
                    s.bottom=true;
                    cx.notify()
                });
                _selection.update(cx,|s,cx|{
                    s.tool_layout=None;
                    s.tool=Tool::Crop;
                    s.guides.compact=None;
                    s.guides.custom_size=None;
                    s.guides.tool_keys=None;
                    s.guides.button_size=None;
                    cx.notify()
                });
                _selection.update(cx,|s,cx|{
                    s.guides.square=Some(true);
                    s.guides.custom_info=Some(true);
                    s.guides.crosshair=Some(false);
                    s.toolbar_hidden=true;
                    s.hovered=None;
                    s.pointer=(s.desktop.w-2,s.desktop.h-1);
                    cx.notify()
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/lens-edge.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.guides.custom_info=None;
                    let press=|key|KeyDownEvent{keystroke:Keystroke::parse(key).unwrap(),is_held:false,prefer_character_input:false};
                    s.key(&press("ctrl-h"),w,cx);
                    assert!(!s.toolbar_hidden);
                    s.key(&press("f3"),w,cx);
                    s.key(&press("f4"),w,cx);
                    assert!(!s.guides.lens() && s.guides.lines());
                    let old=s.default;
                    s.default=Finish::Video;
                    s.hovered=None;
                    assert!(!s.active && !s.cleared);
                    for key in ["enter","ctrl-u","g","v","ctrl-c","ctrl-s","ctrl-shift-s","p","o","q","s","i","shift-u"] {
                        s.key(&press(key),w,cx);
                        assert!(!s.active && !s.asking && s.panel.is_none() && s.done.is_empty());
                    }
                    s.finish(Finish::Choose,w);
                    assert!(!s.asking && s.done.is_empty());
                    let back=mouse::BUTTONS[2];
                    let forward=mouse::BUTTONS[3];
                    s.guides.buttons=[Click::RemoveShape,Click::SwapToolType,Click::CaptureLastRegion,Click::CaptureSelection].map(Some);
                    s.mouse_action(forward,w,cx);
                    assert!(!s.active && s.done.is_empty());
                    s.key(&press("e"),w,cx);
                    s.mouse_action(MouseButton::Middle,w,cx);
                    assert!(s.tool==Tool::Arrow);
                    s.key(&press("b"),w,cx);
                    s.mouse_action(MouseButton::Middle,w,cx);
                    assert!(s.tool==Tool::Oval);
                    s.mouse_action(MouseButton::Middle,w,cx);
                    assert!(s.tool==Tool::Blur);
                    s.last=Some(Remembered::imported(highlighted));
                    s.default=Finish::Copy;
                    s.mouse_action(back,w,cx);
                    assert!(s.active && s.done.is_empty());
                    assert_eq!(s.scene.bounds(),highlighted);
                    s.default=Finish::Video;
                    s.mouse_action(forward,w,cx);
                    assert!(s.active && s.done.is_empty());
                    assert!(s.remove_shape((30,100),cx));
                    s.last=None;
                    s.mouse_action(back,w,cx);
                    assert!(!s.active && s.done.is_empty());
                    s.key(&press("space"),w,cx);
                    assert!(s.active && s.done.is_empty());
                    assert_eq!(s.scene.bounds(),Rect{x:0,y:0,..s.desktop});
                    s.key(&press("delete"),w,cx);
                    assert!(!s.active && s.tool==Tool::Crop);
                    s.hovered=Some(highlighted);
                    s.key(&press("enter"),w,cx);
                    assert!(s.done.is_empty() && !s.active);
                    s.default=old;
                    s.quick=true;
                    s.extend=true;
                    s.guides.multi=Some(true);
                    for x in [20,80]{
                        let area=Mark{points:vec![(x,30),(x+40,60)],..s.scene.crop.clone()};
                        s.accept_region(area,w,cx);
                        assert!(s.active && !s.cleared && s.tool==Tool::Crop && s.done.is_empty());
                    }
                    assert_eq!(s.scene.regions().count(),1);
                    assert_eq!(s.scene.bounds(),Rect{x:20,y:30,w:100,h:30});
                    s.scene.crop.tool=Tool::Oval;
                    let choice=Choice{scene:s.scene.clone(),rect:s.scene.bounds(),action:Finish::Copy};
                    let saved=choice.remembered();
                    s.last=Some(serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap());
                    s.set_area(highlighted,true,cx);
                    s.mouse_action(back,w,cx);
                    assert!(s.active && s.done.is_empty() && s.scene.crop.tool==Tool::Oval);
                    assert_eq!(s.scene.flatten(),choice.scene.flatten());
                    let initial=s.scene.crop.clone();
                    s.drag=Some(Drag::Move((40,45),initial.clone(),None));
                    s.move_to((45,46),Modifiers::default(),cx);
                    s.move_to((52,48),Modifiers::default(),cx);
                    let drag=s.drag.take().unwrap();
                    s.record_transform(drag);
                    let moved=s.scene.crop.clone();
                    assert_eq!(moved.bounds().x,initial.bounds().x+12);
                    s.key(&press("ctrl-z"),w,cx);
                    assert_eq!(s.scene.crop.points,initial.points);
                    s.key(&press("ctrl-y"),w,cx);
                    assert_eq!(s.scene.crop.points,moved.points);
                    s.key(&press("shift-right"),w,cx);
                    assert_eq!(s.scene.crop.bounds().x,moved.bounds().x+10);
                    s.key(&press("ctrl-z"),w,cx);
                    s.key(&press("ctrl-z"),w,cx);
                    assert_eq!(s.scene.flatten(),choice.scene.flatten());
                    s.last=None;
                    assert!(s.remove_shape((22,40),cx));
                    assert_eq!(s.scene.bounds(),Rect{x:80,y:30,w:40,h:30});
                    assert!(!s.remove_shape((22,40),cx));
                    s.key(&press("delete"),w,cx);
                    assert!(!s.active && s.scene.marks.is_empty());
                    s.quick=false;
                    s.hovered=Some(highlighted);
                    s.guides=Guides::default();
                    s.file=true;
                    s.hint.clear();
                });
                _selection.update(cx, |s, _| {
                    let saved=s.scene.crop.clone();
                    s.commit_highlight();
                    assert!(s.active && s.hovered.is_none());
                    assert_eq!(s.scene.bounds(),highlighted);
                    s.scene.crop=saved;
                });
            })?;
            _selection.update(cx, |s, _| {
                s.active=true;
                s.viewport=None;
                s.bottom=false;
                let r = s.scene.crop.bounds();
                s.monitor = Rect {
                    x: 0,
                    y: 0,
                    w: 1060,
                    h: 700,
                };
                s.desktop.x = 0;
                s.desktop.y = 0;
                s.scene.crop.points = vec![(12, 45), (r.w - 12, r.h - 50)];
                s.scene.marks.push(Mark {
                    tool: Tool::Arrow,
                    points: vec![(275, 175), (197, 137)],
                    color:0xffe491,
                    ..s.scene.crop.clone()
                });
                s.scene.marks.push(Mark{
                    tool:Tool::Balloon,
                    points:vec![(353,210);2],
                    text:tr!("Drag to select","Протяните рамку").into(),
                    ..s.scene.crop.clone()
                });
                s.scene.marks.push(Mark{
                    tool:Tool::Pointer,
                    points:vec![(148,148);2],
                    ..s.scene.crop.clone()
                });
                s.preview = Some(editor::render(s.scene.flatten()));
            });
            _handle.update(cx, |_, w, _| w.resize(size(px(1060.), px(700.))))?;
            cx.background_executor()
                .timer(std::time::Duration::from_millis(240))
                .await;
            _handle.update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save("target/editor.png")
                    .unwrap();
                _selection.update(cx,|s,cx|{
                    let press=|key|KeyDownEvent{keystroke:Keystroke::parse(key).unwrap(),is_held:false,prefer_character_input:false};
                    let original=tr!("Copy a link","Скопируйте 1 ссылку");
                    let replacement=tr!("this","эту");
                    let i=s.scene.marks.len();
                    s.history.add(&mut s.scene.marks,Mark{
                        tool:Tool::Text,
                        points:vec![(if crate::i18n::russian(){185}else{330},296);2],
                        text:original.into(),
                        color:0x15161a,
                        ..s.scene.crop.clone()
                    });
                    s.start_text(i,true,None);
                    s.key(&press("ctrl-home"),w,cx);
                    s.key(&press("ctrl-right"),w,cx);
                    s.key(&press("shift-right"),w,cx);
                    let mut input=press("t");
                    input.keystroke.key_char=Some(replacement.into());
                    s.key(&input,w,cx);
                    assert_eq!(s.scene.marks[i].text,tr!("Copy this link","Скопируйте эту ссылку"));
                    s.key(&press("ctrl-z"),w,cx);
                    assert_eq!(s.scene.marks[i].text,original);
                    s.key(&press("ctrl-y"),w,cx);
                    let weight=s.width;
                    s.adjust_text(2,cx);
                    s.adjust_text(0,cx);
                    assert_eq!(s.width,weight);
                    let layout=s.scene.label_layout(&s.scene.marks[i]);
                    let end=s.typing.as_ref().unwrap().head();
                    let start=layout.caret(end-replacement.len());
                    let last=layout.caret(end);
                    assert!(s.text_down(start,&MouseDownEvent::default(),cx));
                    assert!(s.text_drag(last,true,cx));
                    assert_eq!(&s.scene.marks[i].text[s.typing.as_ref().unwrap().range()],replacement);
                });
            })?;
            for _ in 0..120 {
                if !_selection.update(cx,|s,_|s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx,|_,w,cx|{
                _selection.update(cx,|s,_|{
                    assert!(!s.repainting);
                    let (_,preview)=s.scene.preview();
                    assert!(s.preview.as_ref().unwrap().as_bytes(0)==preview.as_bytes(0));
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/text-edit.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.end_text(false,cx);
                    let edited=s.scene.flatten();
                    s.undo(false,cx);
                    assert_eq!(s.scene.marks.len(),3);
                    s.undo(true,cx);
                    assert_eq!(s.scene.flatten(),edited);
                    s.undo(false,cx);
                    s.history=History::default();
                    s.text_style=Default::default();
                    s.color=0xff512d;
                });
            })?;
            _selection.update(cx, |s,cx| s.open_panel(true,cx));
            for _ in 0..80 {
                if !_selection.update(cx,|s,_|s.panel_rendering){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx, |_,w,cx|{
                _selection.update(cx,|s,_|s.check_panel());
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/effects.png").unwrap();
                _selection.update(cx,|s,cx|{
                    let p=s.panel.as_mut().unwrap();
                    let b=423.min(p.chain.size().1-26);
                    p.band=Some((b,b-62));
                    cx.notify();
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/strip.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.panel.as_mut().unwrap().band=Some((323,261));
                    s.finish(Finish::Copy,w);
                    assert!(s.done.is_empty());
                    s.release_panel(cx);
                });
            })?;
            _selection.update(cx, |s, cx| {
                s.tool=Tool::Move;
                let mut event=MouseDownEvent::default();
                s.scene.marks.push(s.scene.marks[0].clone());
                assert!(s.select_object((209,143),4,&event,cx));
                assert_eq!(s.selected,Some(3));
                s.drag=None;
                s.bottom=true;
                event.modifiers.alt=true;
                assert!(s.select_object((209,143),4,&event,cx));
                assert_eq!(s.selected,Some(0));
                s.scene.marks.pop();
                s.drag=None;
                cx.notify();
            });
            _handle.update(cx, |_,w,cx|{
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/layer.png").unwrap();
            })?;
            let target = _selection.update(cx, |s,_| {
                if s.desktop.h > 800 { Rect{x:255,y:570,w:96,h:96} }
                else if s.desktop.w < 700 { Rect{x:214,y:260,w:40,h:40} }
                else { Rect{x:318,y:252,w:96,h:96} }
            });
            let start=Rect{x:430,y:155,..target};
            _selection.update(cx, |s,cx|{
                s.load_picture(Input::File("assets/icon.png".into()),Placement::Frame(start),cx);
                assert!(s.loading);
            });
            for _ in 0..120 {
                if !_selection.update(cx, |s,_| s.loading || s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _selection.update(cx,|s,cx|{
                assert!(!s.loading && !s.repainting);
                assert_eq!(s.selection_index(),Some(3));
                assert!(s.scene.marks[3].tool==Tool::Picture);
                assert_eq!(s.scene.marks[3].bounds(),start);
                assert!(s.select_object((start.x+16,start.y+16),4,&MouseDownEvent::default(),cx));
                s.move_to((400,240),Modifiers::default(),cx);
                s.move_to((target.x+16,target.y+16),Modifiers::default(),cx);
                assert!(s.picture_dirty);
                assert_eq!(s.scene.marks[3].bounds(),target);
                let drag=s.drag.take().unwrap();
                s.record_transform(drag);
                s.hint.clear();
            });
            for _ in 0..120 {
                if !_selection.update(cx, |s,_| s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx, |_,w,cx|{
                _selection.update(cx, |s,_|{
                    assert!(!s.repainting);
                    let (bounds, image) = s.scene.preview();
                    assert_eq!(s.preview_bounds,Some(bounds));
                    assert!(s.preview.as_ref().unwrap().as_bytes(0).unwrap()==image.as_bytes(0).unwrap());
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/picture-layer.png").unwrap();
                _selection.update(cx,|s,cx|{
                    let press=|key|KeyDownEvent{keystroke:Keystroke::parse(key).unwrap(),is_held:false,prefer_character_input:false};
                    s.key(&press("ctrl-shift-e"),w,cx);
                    assert!(s.emoji.is_some());
                    s.key(&press("escape"),w,cx);
                    assert!(s.emoji.is_none() && s.selected==Some(3));
                    s.key(&press("ctrl-shift-e"),w,cx);
                    s.key(&press("right"),w,cx);
                    s.key(&press("left"),w,cx);
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/emoji.png").unwrap();
                if w.scale_factor()==1. && w.viewport_size()==size(px(1060.),px(700.)){
                    let position=point(px(373.),px(304.));
                    w.simulate_mouse_move(position,cx);
                    w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent{button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                    w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent{button:MouseButton::Left,position,click_count:1,modifiers:Default::default()}),cx);
                    assert!(_selection.read(cx).loading);
                }
                _selection.update(cx,|s,cx|{
                    if !s.loading {s.key(&KeyDownEvent{keystroke:Keystroke::parse("enter").unwrap(),is_held:false,prefer_character_input:false},w,cx);}
                    assert!(s.emoji.is_none() && s.loading);
                });
            })?;
            for _ in 0..120 {
                if !_selection.update(cx, |s,_| s.loading || s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx,|_,w,cx|{
                _selection.update(cx,|s,cx|{
                    assert!(!s.loading && !s.repainting && s.selected==Some(3));
                    assert!(s.scene.marks[3].picture.as_ref().unwrap().pixels().any(|c|c[0]>200 && c[1]>150 && c[2]<80));
                    assert_eq!(s.scene.marks.len(),4);
                    s.hint.clear();
                    cx.notify();
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/emoji-layer.png").unwrap();
                _selection.update(cx,|s,cx|{
                    s.undo(false,cx);
                    assert_eq!(s.scene.marks[3].bounds(),target);
                    s.undo(false,cx);
                    assert_eq!(s.scene.marks[3].bounds(),start);
                    s.undo(false,cx);
                    assert_eq!(s.scene.marks.len(),3);
                    s.drop_picture(&["assets/icon.png".into()],(240,190),cx);
                    assert!(s.loading);
                    s.key(&KeyDownEvent{keystroke:Keystroke::parse("escape").unwrap(),is_held:false,prefer_character_input:false},w,cx);
                });
            })?;
            for _ in 0..120 {
                if !_selection.update(cx, |s,_| s.loading || s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _selection.update(cx,|s,_|{
                assert!(!s.loading && !s.repainting);
                assert_eq!(s.scene.marks.len(),3);
                s.history=History::default();
            });
            _handle.update(cx, |_,w,cx| {
                _selection.update(cx, |s,cx| {
                    let before=s.scene.flatten();
                    s.tool=Tool::Move;
                    s.selected=Some(1);
                    assert!(s.layer_key("f2",false,false,false,cx));
                    s.scene.marks[1].text="Edited".into();
                    s.mouse_action(MouseButton::Right,w,cx);
                    assert!(s.typing.is_none() && s.scene.marks[1].text=="Edited");
                    s.undo(false,cx);
                    assert!(s.select_object((210,143),4,&MouseDownEvent::default(),cx));
                    s.move_to((270,201),Modifiers::default(),cx);
                    s.mouse_action(MouseButton::Right,w,cx);
                    assert!(s.drag.is_none());
                    s.mouse_action(MouseButton::Right,w,cx);
                    assert!(s.selected.is_none() && s.done.is_empty());
                    assert_eq!(s.scene.flatten(),before);
                    s.history=History::default();
                });
            })?;
            _selection.update(cx, |s, cx| {
                let before=s.scene.flatten();
                let center=(210,143);
                assert!(s.remove_shape(center,cx));
                assert_eq!(s.scene.marks.len(),2);
                s.undo(false,cx);
                assert_eq!(s.scene.flatten(),before);
                let label=s.scene.marks[1].text.clone();
                s.selected=Some(1);
                assert!(s.layer_key("f2",false,false,false,cx));
                s.scene.marks[1].text="New".into();
                s.end_text(false,cx);
                assert!(s.layer_key("d",true,false,false,cx));
                assert_eq!(s.selected,Some(3));
                assert!(s.layer_key("end",false,false,false,cx));
                assert!(s.layer_key("right",false,true,false,cx));
                assert_eq!(s.scene.marks[0].points[0],(375,222));
                assert!(s.layer_key("delete",false,false,false,cx));
                for _ in 0..5 { s.undo(false,cx); }
                assert_eq!(s.scene.marks[1].text,label);
                assert_eq!(before,s.scene.flatten());
                s.selected=Some(0);
                assert!(s.layer_key("x",true,false,false,cx));
                assert_eq!(s.scene.marks.len(),2);
                assert!(s.paste_layer(cx));
                assert!(s.scene.marks[2].tool==Tool::Arrow);
                s.undo(false,cx);
                s.undo(false,cx);
                assert_eq!(before,s.scene.flatten());
                s.layer_clipboard=None;
                s.history=History::default();
                s.selected=None;
                s.bottom=false;
                s.asking=true;
                cx.notify();
            });
            _handle.update(cx, |_,w,cx|{
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/actions.png").unwrap();
            })?;
            let original_marks=_selection.update(cx,|s,_|std::mem::take(&mut s.scene.marks));
            _handle.update(cx,|_,w,cx| {
                _selection.update(cx,|s,cx|{
                    let press=|key|KeyDownEvent{keystroke:Keystroke::parse(key).unwrap(),is_held:false,prefer_character_input:false};
                    s.asking=false;
                    s.key(&press("x"),w,cx);
                    s.key(&press("e"),w,cx);
                    assert!(s.patching() && s.patch_shape==Tool::Oval);
                    let m=Mark{tool:s.patch_shape,points:vec![(25,91),(203,161)],..s.scene.crop.clone()};
                    s.accept_area(m,w,cx);
                    assert!(s.scene.marks[0].shaped_patch());
                    assert!(!s.select_object((31,97),4,&MouseDownEvent::default(),cx));
                    assert!(s.select_object((110,125),4,&MouseDownEvent::default(),cx));
                    s.move_to((250,192),Modifiers::default(),cx);
                    s.move_to((356,228),Modifiers::default(),cx);
                    let drag=s.drag.take().unwrap();
                    s.record_transform(drag);
                    let moved=s.scene.flatten();
                    s.key(&press("ctrl-z"),w,cx);
                    assert!(s.scene.marks.is_empty());
                    s.key(&press("ctrl-y"),w,cx);
                    assert_eq!(moved,s.scene.flatten());
                    s.key(&press("shift-x"),w,cx);
                    s.key(&press("shift-l"),w,cx);
                    assert!(s.tool==Tool::Clone(None) && s.patch_shape==Tool::Polygon);
                    s.drag=Some(Drag::Draw(Mark{
                        tool:s.patch_shape,
                        points:vec![(216,91),(369,91),(347,161),(234,161),(234,161)],
                        ..s.scene.crop.clone()
                    }));
                    s.key(&press("enter"),w,cx);
                    assert!(matches!(s.scene.marks[1].tool,Tool::Clone(Some(_))));
                    assert!(s.select_object((280,130),4,&MouseDownEvent::default(),cx));
                    s.move_to((120,232),Modifiers::default(),cx);
                    let drag=s.drag.take().unwrap();
                    s.record_transform(drag);
                    s.key(&press("ctrl-z"),w,cx);
                    assert_eq!(moved,s.scene.flatten());
                    s.key(&press("ctrl-y"),w,cx);
                    assert_eq!(s.scene.marks.len(),2);
                    s.key(&press("shift-x"),w,cx);
                    s.key(&press("l"),w,cx);
                    assert!(s.patch_shape==Tool::Lasso);
                });
            })?;
            for _ in 0..120 {
                if !_selection.update(cx,|s,_|s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx,|_,w,cx|{
                _selection.update(cx,|s,_|{
                    let (bounds,image)=s.scene.preview();
                    assert!(!s.repainting && s.preview_bounds==Some(bounds));
                    assert!(s.preview.as_ref().unwrap().as_bytes(0).unwrap()==image.as_bytes(0).unwrap());
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/shape-patch.png").unwrap();
            })?;
            _handle.update(cx,|_,w,cx| {
                _selection.update(cx,|s,cx|{
                    let press=|key|KeyDownEvent{keystroke:Keystroke::parse(key).unwrap(),is_held:false,prefer_character_input:false};
                    let drag=|s:&mut Selection, start, end, cx:&mut Cx|{
                        assert!(s.select_object(start,4,&MouseDownEvent::default(),cx));
                        s.move_to(end,Modifiers::default(),cx);
                        let transform=s.drag.take().unwrap();
                        s.record_transform(transform);
                        s.refresh(cx);
                    };
                    s.scene.marks.clear();
                    s.history=History::default();
                    s.select_tool(Tool::Move);
                    s.file=false;
                    s.active=false;
                    s.quick=true;
                    s.key(&press("shift-x"),w,cx);
                    assert!(s.patching());
                    let capture=s.scene.crop.clone();
                    s.accept_area(capture,w,cx);
                    assert!(s.active && s.patching() && s.scene.marks.is_empty());
                    s.quick=false;
                    s.file=true;
                    let crop=s.scene.bounds();
                    s.scene.marks.push(Mark {
                        tool:Tool::Hide,points:vec![(crop.x,208),(crop.x+crop.w,crop.y+crop.h)],..s.scene.crop.clone()
                    });
                    let narrow=crop.w < 760;
                    let (width,top,stretch,height)=if narrow {(136,254,210,90)}else{(196,304,312,116)};
                    let piece=Mark{tool:Tool::Crop,points:vec![(18,88),(18+width,162)],..s.scene.crop.clone()};
                    s.accept_area(piece,w,cx);
                    drag(s,(80,125),(107,top+37),cx);
                    s.key(&press("ctrl-d"),w,cx);
                    s.key(&press("ctrl-d"),w,cx);
                    assert_eq!(s.scene.marks.len(),4);
                    let bounds=|s:&Selection| [1usize,2,3].map(|i| s.scene.marks[i].bounds());
                    let initial=bounds(s);
                    let third=45+2*(width+8);
                    assert_eq!(initial.map(|r| (r.x,r.y)),[(45,top),(45+width+8,top),(third,top)]);
                    if narrow {
                        s.key(&press("ctrl-d"),w,cx);
                        let wrapped=s.scene.marks[4].bounds();
                        let next_row=if top+82+74<=crop.y+crop.h {top+82}else{top-82};
                        assert_eq!((wrapped.x,wrapped.y),(third,next_row));
                        s.key(&press("ctrl-z"),w,cx);
                        assert_eq!(s.scene.marks.len(),4);
                    }
                    let scale=|s:&mut Selection,i:usize,handle:usize,end,cx:&mut Cx|{
                        let r=s.scene.marks[i].bounds();
                        let center=(r.x+r.w/2,r.y+r.h/2);
                        drag(s,center,center,cx);
                        let grip=layers::handles(&s.scene.marks[i])[handle];
                        drag(s,grip,end,cx);
                    };
                    scale(s,1,5,(45+width-24,top+37),cx);
                    assert_eq!(bounds(s),[Rect{w:width-24,..initial[0]},initial[1],initial[2]]);
                    scale(s,2,6,(initial[1].x+width/2,top+height),cx);
                    let two=bounds(s);
                    let before=s.scene.flatten();
                    assert_eq!(two[1],Rect{h:height,..initial[1]});
                    scale(s,3,3,(third+stretch,top+94),cx);
                    assert_eq!(bounds(s),[two[0],two[1],Rect{w:stretch,h:94,..initial[2]}]);
                    let resized=s.scene.flatten();
                    let sample=|x:i32,y:i32|((x-crop.x) as u32,(y-crop.y) as u32);
                    let source=resized[sample(42,112)];
                    for r in bounds(s) {
                        assert_eq!(resized[sample(r.x+r.w/8,r.y+r.h/3)],source);
                        assert_ne!(resized[sample(r.x+r.w+2,r.y+12)],source);
                    }
                    assert!(resized!=before);
                    s.key(&press("ctrl-z"),w,cx);
                    assert_eq!(bounds(s),two);
                    assert!(s.scene.flatten()==before);
                    s.key(&press("ctrl-y"),w,cx);
                    assert!(s.scene.flatten()==resized);
                    let center=(third+stretch/2,top+47);
                    drag(s,center,center,cx);
                    assert_eq!(s.selection_index(),Some(3));
                    // Repeated paste keeps the same clipboard origin. Cycle
                    // under the top copy, then nudge only the lower layer.
                    s.key(&press("ctrl-c"),w,cx);
                    for _ in 0..6 {
                        assert!(s.paste_layer(cx));
                    }
                    let mut positions=std::collections::HashSet::new();
                    for layer in &s.scene.marks[3..] {
                        let r=layer.bounds();
                        assert!(positions.insert((r.x,r.y)));
                        assert!(r.x>=crop.x && r.y>=crop.y && r.x+r.w<=crop.x+crop.w && r.y+r.h<=crop.y+crop.h);
                    }
                    for _ in 0..5 { s.key(&press("ctrl-z"),w,cx); }
                    let pasted=s.scene.marks[4].bounds();
                    drag(s,(pasted.x+pasted.w/2,pasted.y+pasted.h/2),center,cx);
                    let top_layer=s.scene.marks[4].bounds();
                    assert_eq!(top_layer,s.scene.marks[3].bounds());
                    let alt=MouseDownEvent {modifiers:Modifiers{alt:true,..Default::default()},..Default::default()};
                    assert!(s.select_object(center,4,&alt,cx));
                    let transform=s.drag.take().unwrap();
                    s.record_transform(transform);
                    assert_eq!(s.selection_index(),Some(3));
                    s.key(&press("left"),w,cx);
                    assert_eq!(s.scene.marks[3].bounds().x,top_layer.x-1);
                    assert_eq!(s.scene.marks[4].bounds(),top_layer);
                    s.key(&press("ctrl-z"),w,cx);
                    s.layer_clipboard=None;
                    s.scene.marks.truncate(4);
                    s.history=History::default();
                    s.quick=true;
                    s.extend=false;
                    s.accept_region(Mark{tool:Tool::Crop,points:vec![(crop.x,208),(crop.x+crop.w,crop.y+crop.h)],..s.scene.crop.clone()},w,cx);
                    assert!(s.scene.clips_patch_source());
                    assert_eq!(s.scene.flatten()[((third-crop.x+20) as u32,(top-208+20) as u32)].0,[16,17,20,255]);
                    s.quick=false;
                    s.key(&press("ctrl-z"),w,cx);
                    assert!(s.scene.flatten()==resized);
                    s.key(&press("ctrl-y"),w,cx);
                    assert!(s.scene.clips_patch_source());
                    s.key(&press("ctrl-z"),w,cx);
                    drag(s,center,center,cx);
                    assert_eq!(s.selection_index(),Some(3));
                });
            })?;
            for _ in 0..120 {
                if !_selection.update(cx,|s,_|s.repainting){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx,|_,w,cx|{
                _selection.update(cx,|s,_|{
                    let (bounds,image)=s.scene.preview();
                    assert!(!s.repainting && s.preview_bounds==Some(bounds));
                    assert!(s.preview.as_ref().unwrap().as_bytes(0).unwrap()==image.as_bytes(0).unwrap());
                });
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/patch-resize.png").unwrap();
            })?;
            _selection.update(cx, |s, cx| {
                s.asking=false;
                s.selected=None;
                s.history=History::default();
                s.scene.marks=original_marks;
                s.preview_bounds=None;
                let area = s.scene.crop.bounds();
                s.scene.marks.truncate(1);
                s.scene.crop.tool = Tool::Rounded;
                s.scene.crop.points = vec![(20, 50), (area.w / 2, area.h - 12)];
                s.scene.marks.push(Mark {
                    tool: Tool::Polygon,
                    points: vec![
                        (area.w / 2 + 40, 68),
                        (area.w - 16, 108),
                        (area.w - 44, area.h - 40),
                        (area.w / 2 + 36, area.h - 8),
                    ],
                    ..s.scene.crop.clone()
                });
                s.tool = Tool::Move;
                if let Some(img) = s.preview.replace(editor::render(s.scene.flatten())) {
                    cx.drop_image(img, None)
                }
            });
            _handle.update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save("target/combined.png")
                    .unwrap();
            })?;
            _selection.update(cx, |s, cx| {
                s.bottom=true;
                s.scene.crop.tool=Tool::Crop;
                s.scene.crop.points=vec![(20,50),(s.desktop.w-20,s.desktop.h-30)];
                s.scene.marks=vec![Mark{tool:Tool::Hide,points:vec![(140,270),(315,291)],..s.scene.crop.clone()}];
                let (area,preview)=s.scene.preview();
                s.preview_bounds=Some(area);
                if let Some(old)=s.preview.replace(preview){cx.drop_image(old,None)}
                s.tool=Tool::Ruler;
                s.ruler=Some(Mark{tool:Tool::Ruler,points:vec![(250,178),(395,235)],..s.scene.crop.clone()});
                s.hint=interaction::measured((250,178),(395,235));
                s.viewport=Some((1.6,-168,-136));
                s.monitor.w=610;
                s.monitor.h=620;
                cx.notify();
            });
            _handle.update(cx, |_,w,_|w.resize(size(px(610.),px(620.))))?;
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            _handle.update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/ruler.png").unwrap();
            })?;
            _selection.update(cx, |s, cx| {
                s.tool=Tool::Move;
                s.selected=Some(0);
                s.hint.clear();
                cx.notify();
            });
            _handle.update(cx, |_,w,cx|{
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/layer-small.png").unwrap();
            })?;
            _selection.update(cx, |s,cx|s.open_panel(false,cx));
            for _ in 0..80 {
                if !_selection.update(cx,|s,_|s.panel_rendering){break}
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            _handle.update(cx, |_,w,cx|{
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap().save("target/effects-small.png").unwrap();
                _selection.update(cx,|s,cx|s.release_panel(cx));
            })?;
            _selection.update(cx, |s,cx|{
                s.scene.crop.shift(1, 1);
                s.refresh(cx);
            });
            _handle.update(cx, |_, w, cx| {
                _selection.update(cx, |s, _| s.finish(Finish::Copy, w))
            })?;
        }
        drop(_selection);
        Ok(rx.recv().await.ok())
    })
}
type Cx<'a> = Context<'a, Selection>;
impl Selection {
    fn layout(&self) -> (f32, i32, i32) {
        if let Some(viewport) = self.viewport {
            return viewport;
        }
        if !self.file {
            return (1., 0, 0);
        }
        let m = self.monitor;
        let pic = self.desktop;
        let zoom = ((m.w - 32) as f32 / pic.w as f32)
            .min((m.h - 160) as f32 / pic.h as f32)
            .clamp(0.01, 2.);
        (
            zoom,
            (m.w - (pic.w as f32 * zoom) as i32) / 2,
            (m.h - (pic.h as f32 * zoom) as i32 + 110) / 2,
        )
    }
    fn point(&self) -> Pt {
        let d = self.desktop;
        let (x, y) = native::cursor();
        let (z, l, t) = self.layout();
        if self.tool == Tool::Pick {
            return (
                (((x - d.x - l) as f32 / z).floor() as i32).clamp(0, d.w - 1),
                (((y - d.y - t) as f32 / z).floor() as i32).clamp(0, d.h - 1),
            );
        }
        let boundary = self.tool.selects()
            || matches!(
                self.tool,
                Tool::Hide
                    | Tool::Cut
                    | Tool::Lift(_)
                    | Tool::Clone(_)
                    | Tool::Erase
                    | Tool::Ruler
                    | Tool::Picture
                    | Tool::Emoji
            )
            || matches!(self.drag, Some(Drag::Resize(..) | Drag::Scale(..)));
        (
            image_coordinate(x - d.x - l, d.w, z, boundary),
            image_coordinate(y - d.y - t, d.h, z, boundary),
        )
    }
    fn highlight(&self) -> Option<Rect> {
        self.hovered
            .filter(|_| self.tool == Tool::Crop && !self.active && self.drag.is_none())
    }
    fn commit_highlight(&mut self) {
        if let Some(r) = self.highlight() {
            self.scene.crop.points = vec![(r.x, r.y), (r.x + r.w, r.y + r.h)];
            self.hovered = None;
            self.active = true;
            self.cleared = false;
            self.tool = Tool::Move;
        }
    }
    fn finish(&mut self, action: Finish, w: &mut Window) {
        if self.loading {
            return;
        }
        if !matches!(action, Finish::Measure | Finish::Pick)
            && !has_area(self.active, self.cleared, self.highlight())
        {
            self.hint = tr!(
                "Draw a region · Tab then Space for the desktop",
                "Выделите область · Tab и Пробел для всего экрана"
            )
            .into();
            w.refresh();
            return;
        }
        self.commit_highlight();
        if action == Finish::Choose {
            self.asking = true;
            w.refresh();
            return;
        }
        if !action.allowed(self.file, &self.scene) {
            self.hint = tr!(
                "Live capture requires a rectangle without annotations",
                "Для съёмки в реальном времени нужен прямоугольник без разметки"
            )
            .into();
            w.refresh();
            return;
        }
        let mut r = self.scene.bounds();
        if r.w < 2 || r.h < 2 {
            return;
        }
        let origin = self.review.unwrap_or(self.desktop);
        r.x += origin.x;
        r.y += origin.y;
        let mut scene = self.scene.clone();
        if let Some(panel) = &self.panel {
            if self.panel_rendering || panel.band.is_some() || action.live() {
                return;
            }
            scene.effects = Some(panel.chain.clone());
        }
        let _ = self.done.try_send(Choice {
            scene,
            rect: r,
            action,
        });
        w.remove_window();
    }
    fn sample(&self, p: Pt) -> Option<u32> {
        let preview = if self.repainting {
            None
        } else {
            self.preview.as_deref()
        };
        self.scene.sample(p, preview)
    }
    fn refresh(&mut self, cx: &mut Cx) {
        if self.panel.is_some() {
            cx.notify();
            return;
        }
        self.generation += 1;
        if (self.scene.plain()
            || self.preview_bounds.is_some_and(|p| {
                let r = self.scene.bounds();
                p.x < r.x || p.y < r.y || p.x + p.w > r.x + r.w || p.y + p.h > r.y + r.h
            }))
            && let Some(img) = self.preview.take()
        {
            self.preview_bounds = None;
            cx.drop_image(img, None);
        }
        cx.notify();
        if self.repainting || self.scene.plain() {
            return;
        }
        self.repainting = true;
        // Render at most one frame per editor. Intermediate edits coalesce until it finishes.
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(32))
                    .await;
                let Ok(Some((generation, scene))) = weak.update(cx, |s, _| {
                    if s.scene.plain() || s.panel.is_some() {
                        s.repainting = false;
                        return None;
                    }
                    s.picture_dirty = false;
                    Some((s.generation, s.scene.clone()))
                }) else {
                    return;
                };
                let (bounds, image) = cx.background_spawn(async move { scene.preview() }).await;
                let Ok(true) = weak.update(cx, |s, cx| {
                    if s.generation != generation {
                        return true;
                    }
                    if let Some(old) = s.preview.replace(image) {
                        cx.drop_image(old, None)
                    }
                    s.preview_bounds = Some(bounds);
                    s.repainting = s.picture_dirty;
                    cx.notify();
                    s.picture_dirty
                }) else {
                    return;
                };
            }
        })
        .detach()
    }
    fn undo(&mut self, redo: bool, cx: &mut Cx) {
        if self.typing.is_some() {
            return self.undo_text(redo, cx);
        }
        self.selected = None;
        self.hint.clear();
        self.history.apply_scene(&mut self.scene, redo);
        self.refresh(cx)
    }
    fn begin(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Cx) {
        w.focus(&self.focus, cx);
        self.clear_pending = false;
        if self.loading || matches!(self.drag, Some(Drag::Pan(..))) {
            return;
        }
        if self.tool == Tool::Pan && self.drag.is_none() {
            self.start_pan(cx);
            return;
        }
        let p = self.point();
        if self.text_down(p, e, cx) {
            return;
        }
        self.end_text(false, cx);
        self.remember_tool();
        self.ctrl_anchor = None;
        if let Some(Drag::Draw(m)) = &mut self.drag
            && m.tool == Tool::Polygon
        {
            if e.click_count >= 2 {
                self.close_polygon(w, cx);
            } else {
                *m.points.last_mut().unwrap() = p;
                m.points.push(p);
                cx.notify();
            }
            return;
        }
        self.extend = e.modifiers.control
            || (self.guides.multiple()
                && !self.file
                && !self.default.live()
                && self.tool.selects());
        if self.extend && self.tool == Tool::Move {
            self.tool = Tool::Crop
        }
        let r = self.scene.crop.bounds();
        let radius = (9. / self.layout().0).round().max(1.) as i32;
        if self.tool == Tool::Pick {
            let Some(value) = self.sample(p) else { return };
            self.color = value;
            let color = format!("#{value:06X}");
            cx.write_to_clipboard(ClipboardItem::new_string(color.clone()));
            self.hint = tr_format!("{color} copied", "{color} скопирован");
            if self.default == Finish::Pick {
                self.finish(Finish::Pick, w);
                return;
            }
            cx.notify();
            return;
        }
        if self.tool == Tool::Move && !self.active && self.scene.marks.is_empty() {
            self.tool = Tool::Crop
        }
        if self.tool == Tool::Move {
            if self.select_object(p, radius, e, cx) {
                return;
            }
            let inside_crop = mouse::inside(&self.scene.crop, p);
            if e.click_count == 2 && inside_crop {
                if self.auto_panel {
                    self.open_panel(false, cx)
                } else {
                    self.finish(self.default, w)
                }
                return;
            }
            for (x, y) in [
                (r.x, r.y),
                (r.x + r.w, r.y),
                (r.x, r.y + r.h),
                (r.x + r.w, r.y + r.h),
            ] {
                if (p.0 - x).abs() <= radius && (p.1 - y).abs() <= radius {
                    self.drag = Some(Drag::Resize(
                        (2 * r.x + r.w - x, 2 * r.y + r.h - y),
                        self.scene.crop.clone(),
                    ));
                    return;
                }
            }
            if inside_crop {
                self.drag = Some(Drag::Move(p, self.scene.crop.clone(), None));
                return;
            }
            self.tool = Tool::Crop;
        }
        self.selected = None;
        let mut m = Mark {
            patch: None,
            picture: None,
            style: self.text_style,
            tool: if self.patching() && !self.active {
                Tool::Crop
            } else if self.patching() {
                self.patch_shape
            } else {
                self.tool
            },
            points: vec![p, p],
            color: self.color,
            width: self.width,
            text: String::new(),
        };
        if matches!(
            m.tool,
            Tool::Text | Tool::Step | Tool::Pointer | Tool::Balloon
        ) {
            if m.tool == Tool::Step {
                m.text = layers::next_step(&self.scene.marks)
            } else if m.tool == Tool::Pointer {
                self.tool = Tool::Move;
            }
            let label = matches!(m.tool, Tool::Text | Tool::Balloon);
            self.history.add(&mut self.scene.marks, m);
            if label {
                self.start_text(self.scene.marks.len() - 1, true, None);
            } else if self.tool == Tool::Move {
                self.selected = Some(self.scene.marks.len() - 1);
            }
            self.refresh(cx);
            return;
        }
        if self.tool == Tool::Crop && !self.active {
            self.hovered = self.targets.at(p, e.modifiers.alt);
        } else {
            self.hovered = None;
        }
        self.drag = Some(Drag::Draw(m));
        cx.notify()
    }
    fn motion(&mut self, mods: Modifiers, cx: &mut Cx) {
        let pointer = native::cursor();
        if self.pointer != pointer {
            self.pointer = pointer;
            if self.show_guides() {
                cx.notify()
            }
        }
        if let Some(Drag::Pan(start, origin)) = self.drag {
            self.pan(start, origin);
            cx.notify();
            return;
        }
        let p = self.point();
        if !self.text_drag(p, false, cx) {
            self.move_to(p, mods, cx);
        }
    }
    fn move_to(&mut self, p: Pt, mods: Modifiers, cx: &mut Cx) {
        let Some(drag) = &mut self.drag else {
            let next = if self.tool == Tool::Crop && !self.active {
                self.targets.at(p, mods.alt)
            } else {
                None
            };
            if self.hovered != next {
                self.hovered = next;
                cx.notify()
            }
            if self.tool == Tool::Pick {
                self.hint = self
                    .sample(p)
                    .map_or_else(String::new, |rgb| format!("#{rgb:06X} ({}, {})", p.0, p.1));
                cx.notify()
            }
            return;
        };
        match drag {
            Drag::Pan(..) => return,
            Drag::Draw(m) => {
                if m.tool == Tool::Polygon {
                    *m.points.last_mut().unwrap() = p;
                } else if matches!(m.tool, Tool::Pen | Tool::Lasso) {
                    if m.points.last() != Some(&p) {
                        m.points.push(p)
                    }
                } else {
                    if mods.control && !self.extend {
                        if let Some(prev) = self.ctrl_anchor.replace(p) {
                            layers::translate(m, p.0 - prev.0, p.1 - prev.1, self.desktop);
                        }
                    } else {
                        self.ctrl_anchor = None;
                        let p = if mods.shift {
                            layers::snap(
                                m.points[0],
                                p,
                                self.desktop,
                                matches!(m.tool, Tool::Line | Tool::Arrow | Tool::Ruler),
                            )
                        } else {
                            p
                        };
                        m.points[1] = drag_endpoint(m.points[0], p, self.desktop)
                    }
                }
            }
            Drag::Move(start, m, index) => {
                let r = m.bounds();
                let mut next = m.clone();
                next.shift(
                    (p.0 - start.0).clamp(-r.x, self.desktop.w - r.x - r.w),
                    (p.1 - start.1).clamp(-r.y, self.desktop.h - r.y - r.h),
                );
                if let Some(i) = index {
                    self.scene.marks[*i] = next
                } else {
                    self.scene.crop = next
                }
            }
            Drag::Scale(index, handle, m) => {
                self.scene.marks[*index] = layers::scaled(m, *handle, p, self.desktop, mods.shift);
            }
            Drag::Resize(corner, m) => {
                let p = if mods.shift {
                    layers::snap(*corner, p, self.desktop, false)
                } else {
                    p
                };
                let r = Rect::from_points(*corner, p);
                if r.w > 1 && r.h > 1 {
                    self.scene.crop = m.clone();
                    self.scene.crop.resize(r);
                }
            }
        }
        if matches!(drag, Drag::Scale(_, _, m) | Drag::Move(_, m, Some(_)) if m.tool == Tool::Picture || m.patch_source().is_some())
        {
            // Present the in-flight frame and coalesce fast pointer events into the next one.
            if self.repainting {
                self.picture_dirty = true;
            } else {
                self.refresh(cx);
                return;
            }
        }
        cx.notify()
    }
    fn close_polygon(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(Drag::Draw(mut m)) = self.drag.take() {
            m.points.pop();
            m.points.dedup();
            if m.points.len() >= 3 {
                self.accept_area(m, w, cx);
            }
            self.refresh(cx)
        }
    }
    fn patching(&self) -> bool {
        matches!(self.tool, Tool::Lift(None) | Tool::Clone(None))
    }
    fn accept_area(&mut self, m: Mark, w: &mut Window, cx: &mut Cx) {
        if !self.patching() {
            self.accept_region(m, w, cx);
            return;
        }
        // A patch tool chosen before the first drag reserves that drag for
        // the capture bounds. Even QuickCapture must wait for the edits.
        if !self.active {
            let r = m.bounds();
            if r.w >= 2 && r.h >= 2 {
                self.history.clear_regions(&mut self.scene.marks);
                self.scene.crop = m;
                self.active = true;
                self.cleared = false;
                self.hovered = None;
                self.hint.clear();
                cx.notify();
            }
            return;
        }
        let Some(patch) = m.into_patch(self.tool == Tool::Clone(None)) else {
            self.hint = tr!("Draw a larger patch", "Выделите фрагмент побольше").into();
            return;
        };
        self.history.add(&mut self.scene.marks, patch);
        self.selected = Some(self.scene.marks.len() - 1);
        self.tool = Tool::Move;
        self.hint.clear();
    }
    fn accept_region(&mut self, m: Mark, w: &mut Window, cx: &mut Cx) {
        let r = m.bounds();
        if r.w < 2 || r.h < 2 {
            return;
        }
        self.selected = None;
        if self.active && self.extend {
            self.history.add(&mut self.scene.marks, m);
        } else if self.active
            && m.tool == Tool::Crop
            && !self.scene.shaped()
            && self
                .scene
                .marks
                .iter()
                .any(|mark| mark.patch_source().is_some())
        {
            let previous = std::mem::replace(&mut self.scene.crop.points, m.points);
            self.history.resized_crop(previous, &self.scene.crop);
        } else {
            self.history.clear_regions(&mut self.scene.marks);
            self.scene.crop = m;
        }
        self.active = true;
        self.cleared = false;
        self.tool = if self.extend && self.guides.multiple() && !self.file && !self.default.live() {
            Tool::Crop
        } else {
            Tool::Move
        };
        self.hint.clear();
        if self.scene.clips_patch_source() {
            cx.notify()
        } else if self.auto_panel && !self.extend {
            self.open_panel(false, cx)
        } else if (self.quick || self.default == Finish::Choose) && !self.extend {
            self.finish(self.default, w)
        } else {
            cx.notify()
        }
    }
    fn record_transform(&mut self, drag: Drag) {
        match drag {
            Drag::Move(_, before, None) => {
                let (x, y) = before.points[0];
                let (a, b) = self.scene.crop.points[0];
                self.history.moved_crop(a - x, b - y, false);
            }
            Drag::Resize(_, before) => self.history.resized_crop(before.points, &self.scene.crop),
            Drag::Move(_, before, Some(index)) => {
                self.history.moved(&self.scene.marks, index, &before, false);
            }
            Drag::Scale(index, _, before) if self.scene.marks[index].points != before.points => {
                self.history.record(Change::Replace(index, before));
            }
            _ => {}
        }
    }
    fn end(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.typing.is_some() && self.text_drag(self.point(), true, cx) {
            return;
        }
        if matches!(&self.drag,Some(Drag::Draw(m)) if m.tool==Tool::Polygon) {
            return;
        }

        if self.drag.is_none() {
            return;
        }
        self.motion(w.modifiers(), cx);
        let drag = self.drag.take();
        if matches!(drag, Some(Drag::Pan(..))) {
            cx.notify();
            return;
        }
        if let Some(Drag::Draw(mut m)) = drag {
            if m.tool == Tool::Crop
                && !self.active
                && let Some(r) = targets::clicked(m.bounds(), self.hovered.take())
            {
                m.points = vec![(r.x, r.y), (r.x + r.w, r.y + r.h)];
            }
            if m.tool == Tool::Ruler {
                let dimensions = interaction::measured(m.points[0], m.points[1]);
                self.hint = tr_format!(
                    "{dimensions} · Ctrl+C to copy",
                    "{dimensions} · Ctrl+C для копирования"
                );
                self.ruler = Some(m);
                cx.notify();
                return;
            }
            let r = m.bounds();
            if m.tool == Tool::Emoji {
                self.pick_emoji(Placement::drawn(r), cx);
                return;
            }
            if m.tool == Tool::Picture {
                self.pick_picture(Placement::drawn(r), cx);
                return;
            }
            if m.tool.selects() {
                let patch = self.patching();
                self.accept_area(m, w, cx);
                if !patch
                    && self.quick
                    && self.default != Finish::Choose
                    && !self.extend
                    && !self.scene.clips_patch_source()
                    && self.default.allowed(self.file, &self.scene)
                {
                    return;
                }
            } else {
                self.history.add(&mut self.scene.marks, m);
                if self.tool == Tool::Move {
                    self.selected = Some(self.scene.marks.len() - 1);
                }
            }
        } else if let Some(drag) = drag {
            self.record_transform(drag);
        }
        self.refresh(cx)
    }
    fn cancel_drag(&mut self, cx: &mut Cx) {
        match self.drag.take() {
            Some(Drag::Scale(i, _, m) | Drag::Move(_, m, Some(i))) => self.scene.marks[i] = m,
            Some(Drag::Resize(_, m) | Drag::Move(_, m, None)) => self.scene.crop = m,
            Some(Drag::Pan(_, (x, y))) => self.viewport = Some((self.layout().0, x, y)),
            _ => {}
        }
        self.ctrl_anchor = None;
        self.refresh(cx);
    }
    fn start_pan(&mut self, cx: &mut Cx) {
        if self.drag.is_none() && !self.asking {
            let (_, x, y) = self.layout();
            self.drag = Some(Drag::Pan(native::cursor(), (x, y)));
            cx.notify();
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        if self.emoji.is_some() {
            return self.emoji_key(e, cx);
        }
        if self.loading {
            if e.keystroke.key == "escape" {
                self.cancel_picture(cx);
            }
            return;
        }
        if self.asking {
            return self.choose_key(&e.keystroke, w, cx);
        }
        let key = e.keystroke.key.as_str();
        let ctrl = e.keystroke.modifiers.control;
        let clear = key == "delete"
            && e.keystroke.modifiers.shift
            && self.typing.is_none()
            && self.drag.is_none();
        if self.clear_pending && !clear {
            self.clear_pending = false;
            self.hint.clear();
            cx.notify();
            if key == "escape" {
                return;
            }
        }
        if clear {
            if e.is_held || !self.scene.marks.iter().any(|m| !m.tool.selects()) {
                return;
            }
            if self.clear_pending {
                self.history.clear_annotations(&mut self.scene.marks);
                self.selected = None;
                self.clear_pending = false;
                self.hint.clear();
                self.refresh(cx);
            } else {
                self.clear_pending = true;
                self.hint=tr!("Shift+Del again to remove all annotations including redactions · Esc to cancel","Ещё раз Shift+Del удалит всю разметку и маски · Esc для отмены").into();
                cx.notify();
            }
            return;
        }
        if ctrl && self.drag.is_none() && matches!(key, "z" | "y") {
            self.undo(key == "y" || e.keystroke.modifiers.shift, cx);
            return;
        }
        if self.typing.is_some() {
            return self.text_key(e, cx);
        }
        if self.move_pointer(key, e.keystroke.modifiers, cx) {
            return;
        }
        if ctrl && key == "h" {
            if !e.is_held {
                self.toolbar_hidden = !self.toolbar_hidden;
                cx.notify()
            }
            return;
        }
        if matches!(key, "f3" | "f4") && !ctrl {
            if !e.is_held {
                if key == "f3" {
                    self.guides.magnifier = Some(!self.guides.lens())
                } else {
                    self.guides.crosshair = Some(!self.guides.lines())
                }
                self.pointer = native::cursor();
                cx.notify()
            }
            return;
        }
        if let Some(Drag::Draw(m)) = &mut self.drag
            && m.tool == Tool::Polygon
        {
            match key {
                "enter" => self.close_polygon(w, cx),
                "escape" => self.drag = None,
                "backspace" | "delete" if m.points.len() > 2 => {
                    m.points.remove(m.points.len() - 2);
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        if self.drag.is_some() {
            if key == "escape" {
                self.cancel_drag(cx);
            }
            return;
        }
        if self.layer_key(key, ctrl, e.keystroke.modifiers.shift, e.is_held, cx) {
            return;
        }
        if self.toolbar_key(e, cx) {
            return;
        }
        if self.tool == Tool::Crop
            && !self.file
            && !ctrl
            && !e.keystroke.modifiers.alt
            && !e.keystroke.modifiers.platform
            && !matches!(self.default, Finish::Measure | Finish::Pick)
            && matches!(key, "space" | "`" | "~" | "ё" | "Ё" | "backquote")
        {
            if !e.is_held {
                self.capture_display(key != "space", w, cx)
            }
            return;
        }
        match key {
            "escape" if self.patching() => self.select_tool(Tool::Move),
            "escape" => w.remove_window(),
            "u" if !ctrl && e.keystroke.modifiers.shift => self.open_panel(false, cx),
            "0" => {
                self.viewport = None;
                self.hint.clear();
            }
            "v" if ctrl => {
                if e.keystroke.modifiers.shift || !self.paste_layer(cx) {
                    self.paste(cx)
                }
            }
            "u" if ctrl => self.finish(Finish::Upload, w),
            "n" => self.tool = Tool::Step,
            "c" if ctrl && !e.keystroke.modifiers.shift && self.tool == Tool::Ruler => {
                self.copy_measurement(false, w, cx)
            }
            "enter" if self.default == Finish::Measure || self.tool == Tool::Ruler => {
                self.copy_measurement(true, w, cx)
            }
            "enter" if self.default == Finish::Pick => {
                let Some(rgb) = self.sample(self.point()) else {
                    return;
                };
                cx.write_to_clipboard(ClipboardItem::new_string(format!("#{rgb:06X}")));
                self.finish(Finish::Pick, w)
            }
            "enter" if self.auto_panel => self.open_panel(false, cx),
            "enter" => self.finish(self.default, w),
            "c" if ctrl => self.finish(Finish::Copy, w),
            "s" if ctrl && e.keystroke.modifiers.shift => self.finish(Finish::SaveAs, w),
            "s" if ctrl => self.finish(Finish::Save, w),
            "delete" if matches!(self.tool, Tool::Crop | Tool::Move) && !self.file => {
                self.set_area(
                    Rect {
                        x: 0,
                        y: 0,
                        ..self.desktop
                    },
                    false,
                    cx,
                );
                self.hint = tr!(
                    "Draw a new region · Space for the full screen",
                    "Выделите область · Пробел для всего экрана"
                )
                .into();
            }
            "delete" | "backspace" => self.undo(false, cx),
            "tab" => self.select_tool(Tool::Crop),
            "o" if ctrl => {
                if !e.is_held {
                    if e.keystroke.modifiers.shift {
                        self.replace_picture(cx);
                    } else {
                        self.pick_picture(Placement::Center, cx);
                    }
                }
            }
            "o" => self.finish(Finish::Ocr, w),
            "q" => self.finish(Finish::ScanQr, w),
            "p" => self.finish(Finish::Pin, w),
            "s" => self.finish(Finish::Scroll, w),
            "i" if e.keystroke.modifiers.shift => {
                self.tool = Tool::Picture;
                self.hint.clear();
            }
            "i" => self.finish(Finish::Interval, w),
            "g" => self.finish(Finish::Gif, w),
            "v" => self.finish(Finish::Video, w),
            "h" => self.move_bar(),
            "x" if e.keystroke.modifiers.shift => self.select_tool(Tool::Clone(None)),
            "x" => self.select_tool(Tool::Lift(None)),
            "a" => self.tool = Tool::Arrow,
            "b" => self.tool = Tool::Blur,
            "r" => self.tool = Tool::Box,
            "f" => self.tool = Tool::Pen,
            "t" if e.keystroke.modifiers.shift => self.tool = Tool::Balloon,
            "t" => self.tool = Tool::Text,
            "d" if !ctrl => self.tool = Tool::Ruler,
            "j" => self.tool = Tool::Pan,
            "k" => self.tool = Tool::Pointer,
            "w" => self.tool = Tool::Erase,
            "m" => {
                self.tool = Tool::Move;
                self.hint = tr!(
                    "Click an object · Alt+click to select underneath",
                    "Выберите объект · Alt+клик для выбора под ним"
                )
                .into();
            }
            "l" if e.keystroke.modifiers.shift => self.select_tool(Tool::Polygon),
            "l" => self.select_tool(Tool::Lasso),
            "u" => self.select_tool(Tool::Rounded),
            "e" if ctrl && e.keystroke.modifiers.shift => {
                if let Some(i) = self
                    .selection_index()
                    .filter(|&i| self.scene.marks[i].picture.is_some())
                {
                    self.pick_emoji(Placement::Replace(i), cx);
                }
            }
            "e" if e.keystroke.modifiers.shift && !ctrl => {
                self.tool = Tool::Emoji;
                self.hint.clear()
            }
            "e" => self.select_tool(Tool::Oval),
            "left" | "right" | "up" | "down" if self.active => {
                let r = self.scene.crop.bounds();
                let step = if e.keystroke.modifiers.shift { 10 } else { 1 };
                let (dx, dy) = match key {
                    "left" => (-step, 0),
                    "right" => (step, 0),
                    "up" => (0, -step),
                    _ => (0, step),
                };
                let dx = dx.clamp(-r.x, self.desktop.w - r.x - r.w);
                let dy = dy.clamp(-r.y, self.desktop.h - r.y - r.h);
                self.scene.crop.shift(dx, dy);
                self.history.moved_crop(dx, dy, e.is_held);
                self.refresh(cx)
            }
            _ => {}
        }
        if self.tool != Tool::Move {
            self.selected = None;
        }
        cx.notify()
    }
}
fn button(
    cx: &Cx,
    name: impl Into<SharedString>,
    i: I,
    active: bool,
    cb: impl Fn(&mut Selection, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    sized_button(cx, name.into(), i, active, 30., cb)
}
fn sized_button(
    cx: &Cx,
    name: SharedString,
    i: I,
    active: bool,
    side: f32,
    cb: impl Fn(&mut Selection, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    let history = matches!(i, I::Undo2 | I::Redo2);
    div()
        .id(name.clone())
        .aria_label(name.clone())
        .size(px(side))
        .flex_shrink_0()
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(if active { 0x161619 } else { 0xe8ecf1 }))
        .when(active, |b| b.bg(rgb(0xff8a30)))
        .cursor_pointer()
        .hover(|b| b.bg(rgb(0x42454e)).text_color(rgb(0xffffff)))
        .active(|b| b.opacity(0.7))
        .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
        .on_click(cx.listener(move |s, _, w, cx| {
            if s.loading {
                return;
            }
            if !history || s.typing.is_none() {
                s.end_text(false, cx);
                s.clear_pending = false;
                s.hint.clear();
            }
            cb(s, w, cx);
            cx.notify()
        }))
        .child(Icon::new(i).size(px((side * 0.57).clamp(12., 44.))))
}
fn strip() -> Div {
    div()
        .occlude()
        .flex()
        .items_center()
        .gap(px(2.))
        .flex_wrap()
        .justify_center()
        .p_1()
        .rounded_lg()
        .bg(rgb(0x15161a))
        .border_1()
        .border_color(rgb(0x34363e))
}
impl Selection {
    fn copy_measurement(&mut self, close: bool, w: &mut Window, cx: &mut Cx) {
        if let Some(m) = &self.ruler {
            let value = interaction::measured(m.points[0], m.points[1]);
            cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
            self.hint = tr_format!("{value} · Copied", "{value} · Скопировано");
            if close {
                self.finish(Finish::Measure, w)
            }
        } else {
            self.tool = Tool::Ruler;
            self.hint = tr!("Drag to measure a distance", "Протяните линию для замера").into();
        }
    }
    fn move_bar(&mut self) {
        self.toolbar_screen = None;
        self.bottom = !self.bottom;
    }
    fn bar(&self, cx: &Cx, scale: f32) -> AnyElement {
        use Tool::*;
        let floating = self
            .guides
            .toolbar_position
            .zip(self.toolbar_screen)
            .map(|(p, screen)| toolbar::floating_bounds(p, screen, self.desktop, scale));
        let limit = floating.map_or_else(
            || px((self.monitor.w as f32 / scale - 16.).max(60.)),
            |(_, width, _)| width,
        );
        let tools = self.tool_strip(cx, scale, limit);
        let mut actions = strip().max_w(limit);
        if !self.patching() && self.imported_tools().is_none() {
            actions = self.patch_commands(actions, cx);
        }
        for (i, c) in [0xff512d, 0xffdb46, 0x33d595, 0x569bff, 0xffffff, 0x111016]
            .into_iter()
            .enumerate()
        {
            actions = actions.child(
                div()
                    .id(("color", i))
                    .size(px(17.))
                    .rounded_full()
                    .bg(rgb(c))
                    .cursor_pointer()
                    .aria_label(tr_format!("Color #{c:06X}", "Цвет #{c:06X}"))
                    .tooltip(move |w, cx| Tooltip::new(format!("#{c:06X}")).build(w, cx))
                    .border_2()
                    .border_color(rgb(if self.color == c { 0xbbbdcd } else { 0x34363e }))
                    .hover(|b| b.opacity(0.7))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.color = c;
                        if s.text_tool().is_some() {
                            s.style_label(cx)
                        } else {
                            s.restyle(cx);
                        }
                        cx.notify()
                    })),
            );
        }
        actions = actions
            .child(button(
                cx,
                tr!(
                    "Cut out and effects · Shift+U",
                    "Вырезать полосу и эффекты · Shift+U"
                ),
                I::Settings2,
                false,
                |s, _, cx| s.open_panel(false, cx),
            ))
            .child(button(
                cx,
                tr!(
                    "Insert clipboard image · Ctrl+V",
                    "Вставить из буфера · Ctrl+V"
                ),
                I::Clipboard,
                false,
                |s, _, cx| s.paste(cx),
            ));
        if let Some(tool) = self.text_tool() {
            actions = actions.child(self.text_controls(cx, tool));
        } else {
            actions = actions.child(button(
                cx,
                tr!("Stroke width", "Толщина"),
                I::Settings,
                false,
                |s, _, cx| {
                    s.width = s.width % 8 + 2;
                    s.restyle(cx);
                    s.hint = tr_format!("Stroke width {} px", "Толщина {} px", s.width)
                },
            ));
        }
        actions = actions
            .child(button(
                cx,
                tr!("Undo · Ctrl+Z", "Отменить · Ctrl+Z"),
                I::Undo2,
                false,
                |s, _, cx| s.undo(false, cx),
            ))
            .child(button(
                cx,
                tr!("Redo · Ctrl+Y", "Повторить · Ctrl+Y"),
                I::Redo2,
                false,
                |s, _, cx| s.undo(true, cx),
            ));
        for (a, n, i) in [
            (
                Finish::Copy,
                tr!("Copy image · Ctrl+Shift+C", "Снимок в буфер · Ctrl+Shift+C"),
                I::Copy,
            ),
            (
                Finish::Ocr,
                tr!("Recognize text · O", "Распознать текст · O"),
                I::ScanText,
            ),
            (
                Finish::ScanQr,
                tr!("Scan QR code · Q", "Прочитать QR · Q"),
                I::QrCode,
            ),
            (
                Finish::Pin,
                tr!("Pin to screen · P", "Закрепить · P"),
                I::Pin,
            ),
            (
                Finish::Gif,
                tr!("Record GIF · G", "Записать GIF · G"),
                I::Image,
            ),
            (
                Finish::Video,
                tr!("Record MP4 · V", "Записать MP4 · V"),
                I::Video,
            ),
            (
                Finish::Scroll,
                if self.auto_scroll {
                    tr!("Start auto-scroll · S", "Начать автопрокрутку · S")
                } else {
                    tr!(
                        "Scroll down, then pause for 3 seconds · S",
                        "Листайте вниз, затем остановитесь на 3 с · S"
                    )
                },
                I::ArrowDown,
            ),
            (
                Finish::Interval,
                tr!("Timed captures · I", "Серия с интервалом · I"),
                I::Timer,
            ),
            (
                Finish::Upload,
                tr!("Upload · Ctrl+U", "Загрузить · Ctrl+U"),
                I::CloudUpload,
            ),
            (
                Finish::SaveAs,
                tr!("Save as… · Ctrl+Shift+S", "Сохранить как… · Ctrl+Shift+S"),
                I::FolderOpen,
            ),
            (
                Finish::Save,
                tr!("Save · Ctrl+S", "Сохранить · Ctrl+S"),
                I::Save,
            ),
        ] {
            if self.file && a.live() {
                continue;
            }
            let ruler = a == Finish::Copy && self.tool == Ruler;
            let name = if ruler {
                tr!("Copy measurement · Ctrl+C", "Копировать размеры · Ctrl+C")
            } else {
                n
            };
            actions = actions.child(button(
                cx,
                self.action_label(name),
                i,
                self.default == a,
                move |s, w, cx| {
                    if ruler {
                        s.copy_measurement(false, w, cx)
                    } else {
                        s.finish(a, w)
                    }
                },
            ))
        }
        actions = actions
            .child(button(
                cx,
                self.move_label(),
                I::ChevronDown,
                false,
                |s, _, _| s.move_bar(),
            ))
            .child(button(
                cx,
                tr!("Close · Esc", "Закрыть · Esc"),
                I::X,
                false,
                |_, w, _| w.remove_window(),
            ));
        let r = match &self.drag {
            Some(Drag::Draw(m)) => m.bounds(),
            _ => self.scene.bounds(),
        };
        let selected_patch = self
            .selection_index()
            .is_some_and(|i| self.scene.marks[i].patch_source().is_some());
        let hint = if let Some(r) = self.highlight() {
            tr_format!(
                "{} × {} · Click to select · Alt for window · Drag for area",
                "{} × {} · Клик — выбрать · Alt — окно · Потяните для рамки",
                r.w,
                r.h
            )
        } else if self.tool == Emoji && self.hint.is_empty() {
            tr!(
                "Click or draw a box to choose an emoji",
                "Кликните или нарисуйте рамку для эмодзи"
            )
            .into()
        } else if self.tool == Picture && self.hint.is_empty() {
            tr!(
                "Click or drag a box to place an image · Ctrl+O to center",
                "Кликните или нарисуйте рамку для картинки · Ctrl+O по центру"
            )
            .into()
        } else if self.tool == Ruler && self.hint.is_empty() {
            tr!(
                "Drag to measure · Ctrl+C to copy · Esc to close",
                "Протяните линию · Ctrl+C для копирования · Esc для выхода"
            )
            .into()
        } else if self.tool == Pan && self.hint.is_empty() {
            tr!(
                "Drag to pan · Wheel to zoom · 0 to reset",
                "Тяните для сдвига · Колесо — масштаб · 0 — сброс"
            )
            .into()
        } else if self.patching() && self.hint.is_empty() {
            self.patch_hint()
        } else if self.tool == Polygon {
            tr!(
                "Click vertices · double-click or Enter to close · Backspace to remove a vertex",
                "Нажимайте в вершинах · двойной клик или Enter замыкает · Backspace удаляет точку"
            )
            .into()
        } else if !self.hint.is_empty() {
            self.hint.clone()
        } else if self.scene.clips_patch_source() {
            tr!(
                "Source outside the crop · Expand the frame to restore the missing pixels",
                "Источник фрагмента за рамкой · Расширьте рамку, чтобы вернуть пиксели"
            )
            .into()
        } else if selected_patch {
            tr!(
                "Drag edges · Shift locks ratio · Arrows 1 px · Ctrl+D copy · Alt+click below",
                "Тяните край · Shift — пропорции · Стрелки 1 пкс · Ctrl+D — копия · Alt+клик — ниже"
            )
            .into()
        } else if self.default == Finish::Scroll && self.auto_scroll {
            tr!(
                "Enter to auto-scroll · repeat shortcut to save · Esc to cancel",
                "Enter — автопрокрутка · повторное сочетание — сохранить · Esc — отменить"
            )
            .into()
        } else if self.default == Finish::Scroll {
            tr!(
                "Enter to start · scroll down · pause for 3 seconds to finish · Esc to cancel",
                "После Enter прокручивайте вниз · пауза 3 с завершает снимок · Esc отменяет"
            )
            .into()
        } else if self.default == Finish::Interval {
            tr!(
                "Enter to start timed captures · Esc to stop",
                "После Enter начнётся серия снимков · Esc останавливает"
            )
            .into()
        } else if self.guides.multiple() && self.tool == Crop && !self.file && !self.default.live()
        {
            tr!(
                "Draw regions · M to move · Enter to finish",
                "Выделяйте области · M для перемещения · Enter для завершения"
            )
            .into()
        } else if self.active || self.drag.is_some() {
            tr_format!(
                "{} × {}   ·   Ctrl + drag to add a region    Enter to finish    H for toolbar",
                "{} × {}   ·   Ctrl + выделение добавит область    Enter — готово    H — панель",
                r.w,
                r.h
            )
        } else {
            tr!(
                "Drag to select · Space for desktop · ~ for monitor · F3 magnifier · F4 crosshair",
                "Выделите область · Пробел — экран · ~ — монитор · F3 — лупа · F4 — прицел"
            )
            .into()
        };
        let m = self.monitor;
        let d = self.desktop;
        let bar = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(
                tools
                    .id("region-tools")
                    .max_h(px((m.h as f32 / scale * 0.38).max(64.)))
                    .overflow_y_scroll()
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            )
            .child(actions)
            .when_some(self.selection_index(), |b, i| {
                b.child(self.layer_bar(i, cx).max_w(limit))
            })
            .when(
                self.selection_index().is_none() || selected_patch || !self.hint.is_empty(),
                |b| {
                    b.child(
                        strip()
                            .px_3()
                            .text_size(px(12.))
                            .text_color(rgb(0xffffff))
                            .max_w(limit)
                            .child(hint),
                    )
                },
            );
        if let Some((at, width, height)) = floating {
            return anchored()
                .position(at)
                .anchor(Anchor::TopCenter)
                .snap_to_window()
                .child(
                    bar.id("floating-tools")
                        .w(width)
                        .max_h(height)
                        .overflow_y_scroll()
                        .on_scroll(|_, _, cx| cx.stop_propagation()),
                )
                .into_any_element();
        }
        bar.absolute()
            .left(px((m.x - d.x) as f32 / scale))
            .w(px(m.w as f32 / scale))
            .when(!self.bottom, |b| {
                b.top(px((m.y - d.y) as f32 / scale + 14.))
            })
            .when(self.bottom, |b| {
                b.bottom(px(if self.file {
                    14.
                } else {
                    (d.y + d.h - m.y - m.h) as f32 / scale + 14.
                }))
            })
            .into_any_element()
    }
}
impl Render for Selection {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let scale = w.scale_factor();
        if let Some(panel) = &self.panel {
            return self.panel_view(panel, cx, scale).into_any_element();
        }
        let d = self.desktop;
        let (zoom, left, top) = self.layout();
        let to_px = move |v: i32| px(v as f32 * zoom / scale);
        let mut layer = div()
            .absolute()
            .left(px(left as f32 / scale))
            .top(px(top as f32 / scale))
            .w(to_px(d.w))
            .h(to_px(d.h))
            .track_focus(&self.focus)
            .bg(rgb(0x121212))
            .on_key_down(cx.listener(Self::key))
            .on_modifiers_changed(cx.listener(|s, e: &ModifiersChangedEvent, _, cx| {
                if s.tool == Tool::Crop && !s.active && s.drag.is_none() && !s.asking {
                    s.motion(e.modifiers, cx);
                }
            }))
            .child(
                img(self.scene.frame.clone())
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            );
        let draft = match &self.drag {
            Some(Drag::Draw(m)) => Some(m),
            _ => None,
        };
        let selecting =
            (!self.patching() || !self.active) && draft.is_some_and(|m| m.tool.selects());
        let crop = draft.filter(|_| selecting).unwrap_or(&self.scene.crop);
        let Rect { x, y, w: width, h } = crop.bounds();
        let rect = |a, b, c, e| {
            div()
                .absolute()
                .left(to_px(a))
                .top(to_px(b))
                .w(to_px(c))
                .h(to_px(e))
        };
        let selected = self.scene.bounds();
        let detected = self.highlight();
        let coverage = if let Some(r) = detected {
            r
        } else if selecting {
            crop.bounds()
        } else {
            selected
        };
        let Rect {
            x: sx,
            y: sy,
            w: sw,
            h: sh,
        } = self.preview_bounds.unwrap_or(selected);
        let shade = rgba(0x05070a00 | (self.guides.dim_percent() * 255 / 100) as u32);
        if self.active || detected.is_some() || selecting {
            let Rect { x, y, w: width, h } = coverage;

            for (a, b, c, e) in [
                (0, 0, d.w, y),
                (0, y, x, h),
                (x + width, y, d.w - x - width, h),
                (0, y + h, d.w, d.h - y - h),
            ] {
                layer = layer.child(rect(a, b, c, e).bg(shade));
            }
        } else if self.guides.dim_all.unwrap_or(false) && !self.file {
            layer = layer.child(rect(0, 0, d.w, d.h).bg(shade));
        }
        if let Some(r) = detected {
            layer = layer.child(
                rect(r.x, r.y, r.w, r.h)
                    .border_2()
                    .border_color(rgb(0xff852b)),
            )
        }
        if let Some(image) = &self.preview
            && (matches!(
                &self.drag,
                None | Some(Drag::Pan(..))
                    | Some(Drag::Move(_, _, Some(_)))
                    | Some(Drag::Scale(..))
            ) || draft.is_some() && !selecting)
        {
            layer = layer.child(
                rect(sx, sy, sw, sh)
                    .bg(rgb(0x27292f))
                    .child(img(image.clone()).size_full().object_fit(ObjectFit::Fill)),
            )
        }
        let moving = match &self.drag {
            Some(Drag::Move(_, _, Some(i))) => Some(&self.scene.marks[*i]),
            Some(Drag::Scale(i, ..)) => Some(&self.scene.marks[*i]),
            _ => None,
        };
        let selected_patch = self
            .selection_index()
            .map(|i| &self.scene.marks[i])
            .filter(|m| m.shaped_patch());
        for mark in [
            Some(crop),
            draft.filter(|_| !selecting),
            moving.or(selected_patch),
            self.ruler
                .as_ref()
                .filter(|_| self.tool == Tool::Ruler && draft.is_none()),
        ]
        .into_iter()
        .flatten()
        .chain(self.scene.regions())
        {
            let points = mark.outline();
            let color = if mark.shaped_patch() {
                0x55ccff
            } else {
                mark.color
            };
            layer = layer.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let mut line = PathBuilder::stroke(px(2.));
                        for (i, (a, b)) in points.iter().enumerate() {
                            let p = bounds.origin + point(to_px(*a), to_px(*b));
                            if i == 0 {
                                line.move_to(p)
                            } else {
                                line.line_to(p)
                            }
                        }
                        if let Ok(path) = line.build() {
                            w.paint_path(path, rgb(color))
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        if let Some(edit) = &self.typing {
            let layout = self.scene.label_layout(&self.scene.marks[edit.index]);
            for b in layout.selection(edit.range()) {
                layer = layer.child(rect(b.x, b.y, b.w, b.h).bg(rgba(0x329dff78)));
            }
            let (x, y) = layout.caret(edit.head());
            layer = layer.child(
                div()
                    .absolute()
                    .left(to_px(x) - px(1.))
                    .top(to_px(y))
                    .w(px(3.))
                    .h(to_px(layout.line_height).max(px(4.)))
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0x161619)),
            );
        } else if let Some(i) = self.selection_index() {
            let mark = &self.scene.marks[i];
            let r = self.scene.object_bounds(mark);
            layer = layer.child(rect(r.x, r.y, r.w, r.h).border_1().border_color(
                if mark.shaped_patch() {
                    rgba(0x55ccff99)
                } else {
                    rgba(0x55ccffff)
                },
            ));
            for (handle, (a, b)) in layers::handles(mark).into_iter().enumerate() {
                let (width, height) = match handle {
                    4 | 6 => (15., 7.),
                    5 | 7 => (7., 15.),
                    _ => (9., 9.),
                };
                layer = layer.child(
                    div()
                        .absolute()
                        .left(to_px(a) - px((width - 1.) / 2.))
                        .top(to_px(b) - px((height - 1.) / 2.))
                        .w(px(width))
                        .h(px(height))
                        .rounded_sm()
                        .bg(rgb(0x55ccff))
                        .border_1()
                        .border_color(rgb(0x15161a)),
                );
            }
        } else if self.active && self.tool == Tool::Move {
            for (a, b) in [(x, y), (x + width, y), (x, y + h), (x + width, y + h)] {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(to_px(a) - px(4.))
                        .top(to_px(b) - px(4.))
                        .size(px(9.))
                        .rounded_sm()
                        .bg(rgb(0xff8a30)),
                );
            }
        }
        if self.drag.is_some()
            && !matches!(self.drag, Some(Drag::Pan(..)))
            && !(self.show_guides() && (self.guides.lens() || self.guides.info.unwrap_or(true)))
        {
            let polygon = draft.is_some_and(|m| m.tool == Tool::Polygon);
            let ruler = draft.filter(|m| m.tool == Tool::Ruler);
            let (a, b) = self.point();
            let bounds = draft
                .or(moving)
                .map_or_else(|| crop.bounds(), |m| self.scene.object_bounds(m));
            let tooltip_width = if ruler.is_some() { 300. } else { 155. };
            let view = if self.file { self.monitor } else { d };
            let x = (a as f32 * zoom + 16.)
                .min(view.w as f32 - left as f32 - tooltip_width * scale)
                .max(-left as f32);
            let y = (b as f32 * zoom + 16.)
                .min(view.h as f32 - top as f32 - 40. * scale)
                .max(-top as f32);
            layer = layer.child(
                strip()
                    .absolute()
                    .left(px(x / scale))
                    .top(px(y / scale))
                    .text_size(px(12.))
                    .text_color(rgb(0xffffff))
                    .px_2()
                    .child(if let Some(r) = ruler {
                        interaction::measured(r.points[0], r.points[1])
                    } else if polygon {
                        tr!("Enter · Esc", "Enter · Esc").to_owned()
                    } else {
                        format!("{} × {} px", bounds.w, bounds.h)
                    }),
            );
        }
        layer = layer.child(
            div()
                .absolute()
                .size_full()
                .cursor(if matches!(self.drag, Some(Drag::Move(_, _, Some(_)))) {
                    CursorStyle::ClosedHand
                } else if self.tool == Tool::Pan {
                    CursorStyle::OpenHand
                } else {
                    CursorStyle::Crosshair
                })
                .on_mouse_down(MouseButton::Left, cx.listener(Self::begin)),
        );
        div()
            .size_full()
            .relative()
            .bg(rgb(0x0c0d10))
            .overflow_hidden()
            .id("picture-drop")
            .on_drag_move::<ExternalPaths>(cx.listener(|_, _, _, cx| cx.notify()))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| {
                s.drop_picture(paths.paths(), s.point(), cx);
            }))
            .map(|mut view| {
                for button in mouse::BUTTONS {
                    view = view.on_mouse_down(
                        button,
                        cx.listener(move |s, _, w, cx| s.mouse_action(button, w, cx)),
                    );
                }
                view
            })
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| s.wheel(e, cx)))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| s.motion(e.modifiers, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, w, cx| s.end(w, cx)))
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|s, _, w, cx| {
                    if matches!(s.drag, Some(Drag::Pan(..))) {
                        s.end(w, cx)
                    }
                }),
            )
            .child(layer)
            .when(self.show_guides(), |b| b.child(self.guide_view(scale)))
            .when(cx.has_active_drag() && self.picture_ready(), |b| {
                b.child(self.picture_target(w.mouse_position()))
            })
            .when(
                self.drag.is_none() && !self.asking && !self.toolbar_hidden && self.emoji.is_none(),
                |b| b.child(self.bar(cx, scale)),
            )
            .when(self.asking, |b| b.child(self.choices(cx, scale)))
            .when_some(self.emoji.as_ref(), |b, p| {
                b.child(self.emoji_view(p, cx, scale))
            })
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{
        Choice, Finish, History, Input, Mark, Rect, Remembered, Scene, Tool, drag_endpoint, editor,
        image_coordinate,
    };

    pub(super) fn selection() -> Scene {
        Scene {
            effects: None,
            font: Default::default(),
            frame: editor::render(image::RgbaImage::from_pixel(
                100,
                80,
                image::Rgba([90, 68, 51, 255]),
            )),
            crop: Mark {
                patch: None,
                picture: None,
                style: Default::default(),
                tool: Tool::Crop,
                points: vec![(70, 60), (20, 10)],
                text: String::new(),
                color: 0,
                width: 3,
            },
            marks: vec![],
        }
    }

    #[test]
    fn pasted_pixels_are_shared_across_resize_undo_and_redo() {
        let mut scene = selection();
        let mut history = History::default();
        let src = std::sync::Arc::new(image::RgbaImage::from_pixel(
            8,
            8,
            image::Rgba([1, 2, 3, 255]),
        ));
        let mark = Mark {
            tool: Tool::Picture,
            points: vec![(24, 14), (32, 22)],
            picture: Some(src.clone()),
            ..scene.crop.clone()
        };
        let old = mark.bounds();
        history.add(&mut scene.marks, mark);
        scene.marks[0].points[1] = (40, 30);
        history.record(super::Change::Size(0, old));
        let resized = scene.flatten();
        assert_eq!(resized[(16, 16)].0, [1, 2, 3, 255]);
        history.apply(&mut scene.marks, false);
        assert_eq!(scene.marks[0].bounds(), old);
        assert_ne!(scene.flatten(), resized);
        history.apply(&mut scene.marks, false);
        history.apply(&mut scene.marks, true);
        history.apply(&mut scene.marks, true);
        assert_eq!(scene.flatten(), resized);
        assert!(std::sync::Arc::ptr_eq(
            scene.marks[0].picture.as_ref().unwrap(),
            &src
        ));
    }
    #[test]
    fn outer_pixel_reaches_exclusive_crop_and_redaction_edges() {
        let mut scene = selection();
        let last = (
            image_coordinate(99, 100, 1., true),
            image_coordinate(79, 80, 1., true),
        );
        scene.crop.points = vec![last, (0, 0)];
        scene.marks.push(Mark {
            tool: Tool::Hide,
            ..scene.crop.clone()
        });
        let output = scene.flatten();
        assert_eq!(output.dimensions(), (100, 80));
        assert!(output.pixels().all(|p| p.0 == [16, 17, 20, 255]));
        assert_eq!(image_coordinate(49, 100, 0.5, true), 100);
        assert_eq!(image_coordinate(199, 100, 2., true), 100);
        assert_eq!(image_coordinate(99, 100, 1., false), 99);
        assert_eq!(image_coordinate(-1, 100, 1., true), 0);

        scene.marks.clear();
        let frame = scene.crop.bounds();
        for start in [(last.0, 0), (0, last.1)] {
            scene.marks.push(Mark {
                tool: Tool::Hide,
                points: vec![start, drag_endpoint(start, last, frame)],
                ..scene.crop.clone()
            });
        }
        let out = scene.flatten();
        assert_eq!(out[(99, 54)].0, [16, 17, 20, 255]);
        assert_eq!(out[(53, 79)].0, [16, 17, 20, 255]);
        assert_eq!(out[(98, 78)].0, [90, 68, 51, 255]);
    }

    #[test]
    fn replacing_multiple_regions_preserves_annotation_history() {
        let mut s = selection();
        let mut h = History::default();
        h.add(
            &mut s.marks,
            Mark {
                tool: Tool::Oval,
                ..s.crop.clone()
            },
        );
        let mask = Mark {
            tool: Tool::Hide,
            points: vec![(20, 20), (35, 40)],
            ..s.crop.clone()
        };
        h.add(&mut s.marks, mask.clone());
        s.marks[1].shift(10, 10);
        h.moved(&s.marks, 1, &mask, false);
        h.clear_regions(&mut s.marks);
        h.apply(&mut s.marks, false);
        assert_eq!(s.marks[0].bounds(), mask.bounds());
        h.apply(&mut s.marks, false);
        assert!(s.marks.is_empty());
        h.apply(&mut s.marks, true);
        assert_eq!(s.marks.len(), 1);
        assert!(s.marks[0].tool == Tool::Hide);
    }
    #[test]
    fn undo_move_and_redo_preserve_mask_order_and_crop() {
        let mut s = selection();
        let mut h = History::default();
        let mask = Mark {
            tool: Tool::Hide,
            points: vec![(35, 25), (50, 40)],
            ..s.crop.clone()
        };
        let crop = s.crop.bounds();
        h.add(&mut s.marks, mask.clone());
        h.add(
            &mut s.marks,
            Mark {
                tool: Tool::Arrow,
                points: vec![(53, 28), (60, 42)],
                ..s.crop.clone()
            },
        );
        let before = s.flatten();
        s.marks[0].shift(4, 2);
        h.moved(&s.marks, 0, &mask, false);
        let after = s.flatten();
        assert_ne!(before, after);
        h.apply(&mut s.marks, false);
        assert_eq!(s.marks.len(), 2);
        assert_eq!(s.flatten(), before);
        for _ in 0..3 {
            h.apply(&mut s.marks, false);
        }
        assert!(s.marks.is_empty());
        assert_eq!(s.crop.bounds(), crop);
        for _ in 0..3 {
            h.apply(&mut s.marks, true);
        }
        assert_eq!(s.flatten(), after);
        h.apply(&mut s.marks, false);
        s.marks[0].shift(1, 1);
        h.moved(&s.marks, 0, &mask, false);
        h.apply(&mut s.marks, true);
        assert_eq!(s.marks[0].bounds().x, 36);
    }

    #[test]
    fn patch_placement_undo_is_one_step_and_redo_preserves_redaction() {
        let mut s = selection();
        let mut h = History::default();
        let mark = Mark {
            tool: Tool::Hide,
            points: vec![(25, 16), (35, 26)],
            ..s.crop.clone()
        };
        h.add(&mut s.marks, mark.clone());
        let masked = s.flatten();
        for (tool, copy) in [
            (Tool::Crop, false),
            (Tool::Crop, true),
            (Tool::Oval, false),
            (Tool::Oval, true),
        ] {
            let patch = Mark {
                tool,
                ..mark.clone()
            }
            .into_patch(copy)
            .unwrap();
            h.add(&mut s.marks, patch.clone());
            s.marks[1].shift(20, 0);
            h.moved(&s.marks, 1, &patch, false);
            let moved = s.flatten();
            assert_eq!(moved[(30, 11)].0, [16, 17, 20, 255]);
            if tool == Tool::Oval {
                assert_eq!(moved[(25, 6)], masked[(25, 6)]);
                assert!(!super::layers::hit(&patch, mark.bounds(), (25, 16), 4));
                assert!(super::layers::hit(&patch, mark.bounds(), (30, 21), 4));
            } else {
                assert_eq!(moved[(26, 7)].0, [16, 17, 20, 255]);
            }
            h.apply(&mut s.marks, false);
            assert_eq!(s.marks.len(), 1);
            assert_eq!(s.flatten(), masked);
            h.apply(&mut s.marks, true);
            assert_eq!(s.flatten(), moved);
            h.apply(&mut s.marks, false);
        }
    }

    #[test]
    fn cancellation_keeps_previous_region_and_restores_only_visible_windows() {
        let rect = Rect {
            x: -180,
            y: 120,
            w: 50,
            h: 50,
        };
        let mut choice = Choice {
            scene: selection(),
            rect,
            action: Finish::Save,
        };
        choice.scene.crop.tool = Tool::Oval;
        let mut last = None;
        crate::selection_finished(&mut last, Some(&choice), false, || panic!(), || panic!());
        let previous = last.clone();
        let mut shown = false;
        crate::selection_finished(&mut last, None, true, || shown = true, || panic!());
        assert!(shown);
        assert_eq!(last, previous);
        crate::selection_finished(&mut last, None, false, || panic!(), || panic!());
        assert_eq!(last, previous);

        choice.scene.crop.tool = Tool::Crop;
        choice.rect.x = 0;
        for action in [Finish::Video, Finish::Gif, Finish::Scroll, Finish::Interval] {
            choice.action = action;
            let mut minimized = false;
            crate::selection_finished(
                &mut last,
                Some(&choice),
                true,
                || panic!(),
                || minimized = true,
            );
            assert!(minimized);
            assert_eq!(last, previous);
        }
    }

    #[test]
    fn repeat_keeps_coordinates_but_reviews_new_pixels_before_export() {
        let rect = Rect {
            x: -180,
            y: 120,
            w: 50,
            h: 50,
        };
        let mut choice = Choice {
            scene: selection(),
            rect,
            action: Finish::Save,
        };
        let plain = choice.remembered();
        assert!(plain.review_input(true, 750).is_none());
        let old: Remembered = serde_json::from_value(serde_json::to_value(rect).unwrap()).unwrap();
        assert_eq!(plain, old);

        for tool in [Tool::Oval, Tool::Lasso, Tool::Hide, Tool::Cut, Tool::Arrow] {
            choice.scene = selection();
            if tool.selects() {
                choice.scene.crop.tool = tool;
            } else {
                choice.scene.marks.push(Mark {
                    tool,
                    text: "do not persist".into(),
                    ..choice.scene.crop.clone()
                });
            }
            let last = choice.remembered();
            let json = serde_json::to_value(&last).unwrap();
            assert_eq!(json.get("contours").is_some(), tool.selects());
            assert!(!json.to_string().contains("do not persist"));
            assert_eq!(json["review"], true);
            let saved = serde_json::from_value::<Remembered>(json).unwrap();
            for selection in [last, saved] {
                assert!(matches!(selection.review_input(true, 750),
                    Some(Input::Review { saved, cursor: true, delay_ms: 750 }) if saved.rect == rect));
            }
        }
    }

    #[test]
    fn initial_desktop_is_never_an_implicit_capture() {
        let target = Rect {
            x: 0,
            y: 0,
            w: 640,
            h: 480,
        };
        assert!(!super::has_area(false, false, None));
        assert!(!super::has_area(false, true, None));
        assert!(!super::has_area(false, true, Some(target)));
        assert!(super::has_area(false, false, Some(target)));
        assert!(super::has_area(true, false, None));
    }

    #[test]
    fn live_actions_accept_only_clean_screen_rectangles() {
        for action in [Finish::Video, Finish::Gif, Finish::Scroll, Finish::Interval] {
            let mut s = selection();
            assert!(action.allowed(false, &s));
            assert!(!action.allowed(true, &s));
            for shape in [Tool::Oval, Tool::Lasso] {
                s.crop.tool = shape;
                assert!(!action.allowed(false, &s));
            }
            s.crop.tool = Tool::Crop;
            let mut h = History::default();
            for tool in [
                Tool::Hide,
                Tool::Cut,
                Tool::Arrow,
                Tool::Blur,
                Tool::Clone(Some(s.crop.bounds())),
            ] {
                h.add(
                    &mut s.marks,
                    Mark {
                        tool,
                        ..s.crop.clone()
                    },
                );
                assert!(!action.allowed(false, &s));
                assert!(Finish::Save.allowed(false, &s));
                h.apply(&mut s.marks, false);
                assert!(action.allowed(false, &s));
            }
        }
    }

    #[test]
    fn decode_clipboard_image() {
        let mut buffer = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 242]));
        img.write_to(&mut buffer, image::ImageFormat::Png).unwrap();
        assert_eq!(Input::Clipboard(buffer.into_inner()).decode().unwrap(), img);
        assert!(Input::Clipboard(vec![0, 1]).decode().is_err());
    }
}
#[cfg(feature = "visual-tests")]
pub fn preview_pins(cx: &mut App) -> Task<anyhow::Result<()>> {
    pins::exercise(cx)
}
pub use pins::{PinOptions, center_pin, close_pins, has_visible_windows, pin};
