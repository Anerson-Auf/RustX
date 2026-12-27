use super::Pt;
use std::fmt::Write;

mod colors;

pub const DEFAULT: &str = "X: $x, Y: $y$nR: $r, G: $g, B: $b$nHex: $hex";

fn nearest(rgb: [u8; 3]) -> &'static str {
    let mut best = ("Black", rgb.into_iter().map(u16::from).sum::<u16>());
    for &(color, name) in colors::NAMES {
        let [_, r, g, b] = color.to_be_bytes();
        let delta = rgb
            .into_iter()
            .zip([r, g, b])
            .map(|(x, y)| u16::from(x.abs_diff(y)))
            .sum();
        if delta < best.1 {
            best = (name, delta);
        }
    }
    best.0
}

fn decimal(output: &mut String, value: f64, precision: i32) {
    let factor = 10_f64.powi(precision.clamp(0, 15));
    let _ = write!(output, "{}", (value * factor).round() / factor);
}

fn consume(text: &mut &str, key: &str) -> bool {
    if text
        .get(..key.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(key))
    {
        *text = &text[key.len()..];
        true
    } else {
        false
    }
}

pub fn render(format: &str, (x, y): Pt, color: Option<u32>) -> String {
    let mut output = String::with_capacity(format.len() + 32);
    let [_, r, g, b] = color.unwrap_or_default().to_be_bytes();
    let mut parts = format.split('$');
    output.push_str(parts.next().unwrap_or_default());
    for mut token in parts {
        let start = output.len();
        if consume(&mut token, "name") {
            output.push_str(nearest([r, g, b]));
        } else if token.starts_with("HEX") {
            let _ = write!(output, "{r:02X}{g:02X}{b:02X}");
            token = &token[3..];
        } else if consume(&mut token, "hex") {
            let _ = write!(output, "{r:02x}{g:02x}{b:02x}");
        } else if let Some(i) = ["c100", "m100", "y100", "k100"]
            .iter()
            .position(|k| consume(&mut token, k))
        {
            let max = r.max(g).max(b);
            let value = if i == 3 {
                f64::from(255 - max) / 255.
            } else {
                f64::from(max - [r, g, b][i]) / f64::from(max.max(1))
            };
            decimal(&mut output, 100. * value, 2);
        } else if let Some(i) = ["r", "g", "b"].iter().position(|k| consume(&mut token, k)) {
            let channel = [r, g, b][i];
            if token.starts_with("HEX") {
                let _ = write!(output, "{channel:02X}");
                token = &token[3..];
            } else if consume(&mut token, "hex") {
                let _ = write!(output, "{channel:02x}");
            } else if consume(&mut token, "1") {
                let mut precision = 3;
                if let Some((digits, rest)) =
                    token.strip_prefix('{').and_then(|v| v.split_once('}'))
                    && let Ok(n) = digits.parse::<i32>()
                {
                    precision = n;
                    token = rest;
                }
                decimal(&mut output, f64::from(channel) / 255., precision);
            } else {
                consume(&mut token, "255");
                let _ = write!(output, "{channel}");
            }
        } else {
            if consume(&mut token, "x") {
                let _ = write!(output, "{x}");
            } else if consume(&mut token, "y") {
                let _ = write!(output, "{y}");
            } else if consume(&mut token, "n") {
                output.push('\n');
            } else {
                output.push('$');
            }
            output.push_str(token);
            continue;
        }
        if color.is_none() {
            output.truncate(start);
            output.push('—');
        }
        output.push_str(token);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT, render};
    #[test]
    fn channels_precision_and_coordinate_prefixes() {
        let pixel = Some(0xff800a);
        assert_eq!(
            render(DEFAULT, (-12, 33), pixel),
            "X: -12, Y: 33\nR: 255, G: 128, B: 10\nHex: ff800a"
        );
        assert_eq!(
            render(
                "$r255:$G255:$b $rhex$gHEX$bHEX $HEX $r1/$g1{2}/$b1",
                (0, 0),
                pixel
            ),
            "255:128:10 ff800A FF800A 1/0.5/0.039"
        );
        assert_eq!(
            render("$name $c100 $m100 $y100 $k100 $y", (1, 2), Some(0)),
            "Black 0 0 0 100 2"
        );
        assert_eq!(
            render("$name $c100 $m100 $y100 $k100", (0, 0), Some(0xff0000)),
            "Red 0 100 100 0"
        );
    }
    #[test]
    fn missing_pixel_never_reports_a_color() {
        assert_eq!(
            render("$x,$y$n$hex $r1{2} $name $k100 $?", (42, -3), None),
            "42,-3\n— — — — $?"
        );
    }
}
