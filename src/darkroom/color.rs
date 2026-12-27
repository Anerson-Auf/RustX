use super::*;
use serde::{Deserialize, Serialize};
type Rgb = [f32; 3];
fn unit(v: f32) -> f32 {
    v.clamp(0., 1.)
}
fn lum([r, g, b]: Rgb) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}
fn range([r, g, b]: Rgb) -> (f32, f32) {
    (r.min(g).min(b), r.max(g).max(b))
}
fn hsl([r, g, b]: Rgb) -> Rgb {
    let (lo, hi) = range([r, g, b]);
    let l = (lo + hi) * 0.5;
    let d = hi - lo;
    if d == 0. {
        return [0., 0., l];
    }
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        2. + (b - r) / d
    } else {
        4. + (r - g) / d
    };
    [
        h.rem_euclid(6.) * 60.,
        unit(d / (1. - (2. * l - 1.).abs())),
        l,
    ]
}
fn from_hsl([h, s, l]: Rgb) -> Rgb {
    let amp = s * l.min(1. - l);
    [0., 8., 4.].map(|n| {
        let k = (n + h / 30.).rem_euclid(12.);
        l - amp * (k - 3.).min(9. - k).clamp(-1., 1.)
    })
}
macro_rules! modes{
($( $v:ident => $en:literal,$ru:literal; )*)=>{
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
pub enum Blend{$($v,)*}
impl Blend{
pub const ALL:&'static[Self]=&[$(Self::$v,)*];
pub fn label(self)->&'static str{match self{$(Self::$v=>tr!($en,$ru),)*}}
}
}}
modes! {
Normal=>"Normal","Обычный";
Multiply=>"Multiply","Умножение";
Screen=>"Screen","Экран";
Overlay=>"Overlay","Перекрытие";
SoftLight=>"Soft light","Мягкий свет";
HardLight=>"Hard light","Жёсткий свет";
Darken=>"Darken","Затемнение";
Lighten=>"Lighten","Осветление";
Difference=>"Difference","Разница";
Exclusion=>"Exclusion","Исключение";
ColorBurn=>"Color burn","Затемнение основы";
LinearBurn=>"Linear burn","Линейное затемнение";
ColorDodge=>"Color dodge","Осветление основы";
LinearDodge=>"Linear dodge","Линейное осветление";
VividLight=>"Vivid light","Яркий свет";
LinearLight=>"Linear light","Линейный свет";
PinLight=>"Pin light","Точечный свет";
HardMix=>"Hard mix","Жёсткое смешение";
Subtract=>"Subtract","Вычитание";
Divide=>"Divide","Деление";
DarkerColor=>"Darker color","Темнее";
LighterColor=>"Lighter color","Светлее";
Hue=>"Hue","Тон";
Saturation=>"Saturation","Насыщенность";
Color=>"Color","Цвет";
Luminosity=>"Luminosity","Яркость";
PassThrough=>"Pass through","Сквозной";
}
fn burn(a: f32, b: f32) -> f32 {
    if a >= 1. {
        1.
    } else if b == 0. {
        0.
    } else {
        unit(1. - (1. - a) / b)
    }
}
fn dodge(a: f32, b: f32) -> f32 {
    if a == 0. {
        0.
    } else if b >= 1. {
        1.
    } else {
        unit(a / (1. - b))
    }
}
fn hard(a: f32, b: f32) -> f32 {
    if b <= 0.5 {
        2. * a * b
    } else {
        1. - 2. * (1. - a) * (1. - b)
    }
}
fn vivid(a: f32, b: f32) -> f32 {
    if b < 0.5 {
        burn(a, 2. * b)
    } else {
        dodge(a, 2. * b - 1.)
    }
}
impl Blend {
    pub(super) fn mix(self, base: Rgb, top: Rgb) -> Rgb {
        use Blend::*;
        match self {
            Normal | PassThrough => top,
            DarkerColor => {
                if lum(base) < lum(top) {
                    base
                } else {
                    top
                }
            }
            LighterColor => {
                if lum(base) > lum(top) {
                    base
                } else {
                    top
                }
            }
            Hue | Color | Saturation | Luminosity => {
                let [h, s, l] = hsl(base);
                let [u, v, w] = hsl(top);
                from_hsl(match self {
                    Hue => [u, s, l],
                    Color => [u, v, l],
                    Saturation => [h, v, l],
                    _ => [h, s, w],
                })
            }
            _ => std::array::from_fn(|i| {
                let (a, b) = (base[i], top[i]);
                unit(match self {
                    Multiply => a * b,
                    Screen => a + b - a * b,
                    Darken => a.min(b),
                    Lighten => a.max(b),
                    Overlay => hard(b, a),
                    HardLight => hard(a, b),
                    Difference => (a - b).abs(),
                    Exclusion => a + b - 2. * a * b,
                    SoftLight => {
                        if b < 0.5 {
                            a - (1. - 2. * b) * a * (1. - a)
                        } else {
                            let d = if a < 0.25 {
                                ((16. * a - 12.) * a + 4.) * a
                            } else {
                                a.sqrt()
                            };
                            a + (2. * b - 1.) * (d - a)
                        }
                    }
                    ColorBurn => burn(a, b),
                    ColorDodge => dodge(a, b),
                    LinearBurn => a + b - 1.,
                    LinearDodge => a + b,
                    LinearLight => a + 2. * b - 1.,
                    VividLight => vivid(a, b),
                    PinLight => {
                        if b < 0.5 {
                            a.min(2. * b)
                        } else {
                            a.max(2. * b - 1.)
                        }
                    }
                    HardMix => {
                        if vivid(a, b) < 0.5 {
                            0.
                        } else {
                            1.
                        }
                    }
                    Subtract => a - b,
                    Divide => {
                        if b <= 0. {
                            1.
                        } else {
                            a / b
                        }
                    }
                    _ => unreachable!(),
                })
            }),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Setting {
    BrightnessContrast,
    Exposure,
    Vibrance,
    HueSaturation,
    BlackAndWhite,
    Desaturate,
    Invert,
    Posterize,
    Threshold,
}
pub type Param = (&'static str, &'static str, f32, f32, f32);
impl Setting {
    pub const ALL: [Self; 9] = [
        Self::BrightnessContrast,
        Self::Exposure,
        Self::Vibrance,
        Self::HueSaturation,
        Self::BlackAndWhite,
        Self::Desaturate,
        Self::Invert,
        Self::Posterize,
        Self::Threshold,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::BrightnessContrast => tr!("Brightness & contrast", "Яркость и контраст"),
            Self::Exposure => tr!("Exposure", "Экспозиция"),
            Self::Vibrance => tr!("Vibrance", "Сочность"),
            Self::HueSaturation => tr!("Hue & saturation", "Тон и насыщенность"),
            Self::BlackAndWhite => tr!("Black & white", "Чёрно-белое"),
            Self::Desaturate => tr!("Grayscale", "Обесцветить"),
            Self::Invert => tr!("Invert", "Инверсия"),
            Self::Posterize => tr!("Posterize", "Постеризация"),
            Self::Threshold => tr!("Threshold", "Порог"),
        }
    }
    pub fn params(self) -> Vec<Param> {
        let sat = (
            "saturation",
            tr!("Saturation", "Насыщенность"),
            -100.,
            100.,
            0.,
        );
        match self {
            Self::BrightnessContrast => vec![
                ("brightness", tr!("Brightness", "Яркость"), -150., 150., 0.),
                ("contrast", tr!("Contrast", "Контраст"), -100., 100., 0.),
            ],
            Self::Exposure => vec![
                ("exposure", tr!("Stops", "Ступени"), -5., 5., 0.),
                ("offset", tr!("Offset", "Смещение"), -0.5, 0.5, 0.),
                ("gamma", tr!("Gamma", "Гамма"), 0.1, 3., 1.),
            ],
            Self::HueSaturation => vec![
                ("hue", tr!("Hue", "Тон"), -180., 180., 0.),
                sat,
                ("lightness", tr!("Lightness", "Светлота"), -100., 100., 0.),
            ],
            Self::Vibrance => vec![("vibrance", self.label(), -100., 100., 0.), sat],
            Self::Posterize => vec![("levels", tr!("Levels", "Уровни"), 2., 64., 4.)],
            Self::Threshold => vec![("level", self.label(), 0., 255., 128.)],
            Self::BlackAndWhite => vec![
                ("reds", tr!("Reds", "Красные"), -100., 200., 40.),
                ("yellows", tr!("Yellows", "Жёлтые"), -100., 200., 60.),
                ("greens", tr!("Greens", "Зелёные"), -100., 200., 40.),
                ("cyans", tr!("Cyans", "Голубые"), -100., 200., 60.),
                ("blues", tr!("Blues", "Синие"), -100., 200., 20.),
                ("magentas", tr!("Magentas", "Пурпурные"), -100., 200., 80.),
            ],
            _ => Vec::new(),
        }
    }
}
#[derive(Clone)]
pub struct Adjustment {
    pub kind: Setting,
    pub values: [f32; 6],
    pub(super) raw: Arc<Value>,
}
impl Adjustment {
    pub fn label(&self) -> &'static str {
        self.kind.label()
    }
    pub fn new(kind: Setting) -> Self {
        let mut values = [0.; 6];
        for (i, p) in kind.params().iter().enumerate() {
            values[i] = p.4
        }
        Self {
            kind,
            values,
            raw: Arc::new(json!({"Kind":kind,"Values":{}})),
        }
    }
    pub(super) fn read(raw: Value) -> Result<Self> {
        let mut a = Self::new(serde_json::from_value(raw["Kind"].clone())?);
        for (i, p) in a.kind.params().iter().enumerate() {
            if let Some(v) = raw["Values"][p.0].as_f64() {
                ensure!(v.abs() <= 10000., "Invalid adjustment");
                a.values[i] = v as f32
            }
        }
        ensure!(raw["Values"].is_object(), "Missing adjustment parameters");
        a.raw = Arc::new(raw);
        Ok(a)
    }
    pub(super) fn write(&self) -> Value {
        let mut v = (*self.raw).clone();
        for (i, p) in self.kind.params().iter().enumerate() {
            v["Values"][p.0] = json!(self.values[i]);
        }
        v
    }
    pub(super) fn prepare(&self) -> impl Fn(Rgb) -> Rgb + use<> {
        let kind = self.kind;
        let values = self.values;
        let [x, y, z, ..] = values;
        let flag = |name: &str| self.raw["Values"][name].as_f64().unwrap_or(0.) > 0.;
        let colorize = flag("colorize");
        let legacy = flag("legacy");
        let tint = if flag("tint") {
            self.raw["Color"]
                .as_str()
                .and_then(crate::pixels::parse)
                .map(|p| hsl(rgb(p)))
        } else {
            None
        };
        let mut lut = [0.; 256];
        if matches!(kind, Setting::Exposure | Setting::BrightnessContrast) {
            for (i, v) in lut.iter_mut().enumerate() {
                let n = i as f32 / 255.;
                *v = if kind == Setting::Exposure {
                    unit(
                        (n.powf(2.2) * x.exp2() + y)
                            .max(0.)
                            .powf(1. / (2.2 * z.max(0.01))),
                    )
                } else {
                    let b = if legacy {
                        n + x / 300.
                    } else if x >= 0. {
                        1. - (1. - n).powf(1. + x / 100.)
                    } else {
                        n.powf(1. - x / 100.)
                    };
                    let factor = if y >= 0. {
                        1. / (1. - 0.0099 * y).max(0.01)
                    } else {
                        1. + y / 100.
                    };
                    unit((b - 0.5) * factor + 0.5)
                }
            }
        }
        move |c: Rgb| match kind {
            Setting::Exposure | Setting::BrightnessContrast => {
                c.map(|n| lut[(unit(n) * 255.).round() as usize])
            }
            Setting::Invert => c.map(|n| 1. - n),
            Setting::Desaturate => [lum(c); 3],
            Setting::Threshold => [if lum(c) * 255. >= x { 1. } else { 0. }; 3],
            Setting::Posterize => {
                let n = x.floor().clamp(2., 255.) - 1.;
                c.map(|v| (v * n).round() / n)
            }
            Setting::Vibrance => {
                let (lo, hi) = range(c);
                let skin = if c[0] > c[1] && c[1] > c[2] { 0.5 } else { 1. };
                let amount = 1. + (x * (1. - hi + lo) * skin + y) / 100.;
                let l = lum(c);
                c.map(|v| unit(l + (v - l) * amount))
            }
            Setting::HueSaturation => {
                let [h, s, l] = hsl(c);
                let l = unit(l + z / 100. * if z >= 0. { 1. - l } else { l });
                if colorize {
                    from_hsl([x, unit(0.25 + y * 0.0075), l])
                } else {
                    from_hsl([
                        h + x,
                        unit(s + y / 100. * s * if y >= 0. { 2. * (1. - s) } else { 1. }),
                        l,
                    ])
                }
            }
            Setting::BlackAndWhite => {
                let sector = hsl(c)[0] / 60.;
                let i = sector.floor() as usize % 6;
                let weight = values[i] + (values[(i + 1) % 6] - values[i]) * sector.fract();
                let (lo, hi) = range(c);
                let gray = unit(lo + (hi - lo) * weight / 100.);
                if let Some([h, s, _]) = tint {
                    from_hsl([h, s, gray])
                } else {
                    [gray; 3]
                }
            }
        }
    }
}
pub(super) fn rgb(c: Color) -> Rgb {
    [c[0], c[1], c[2]].map(|x| x as f32 / 255.)
}
