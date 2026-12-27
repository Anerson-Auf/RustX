use super::{Parts, encoding::Palette};
use anyhow::Result;
use std::{fs, path::Path};

// Bound the palette histogram to 64^3 RGB buckets even on long, noisy
// recordings. Apply that palette to the original lossless frames.
const HISTOGRAM: &str = "format=bgra,lutrgb=r=round(val*63/255)*255/63:g=round(val*63/255)*255/63:b=round(val*63/255)*255/63:a=255";

impl Parts {
    pub(super) fn adaptive_gif(&self) -> bool {
        self.extension == "gif" && self.encoding.palette() != Palette::Fast
    }

    pub(super) fn render_gif(
        &self,
        list: &Path,
        out: &Path,
        events: Option<&async_channel::Sender<super::Event>>,
    ) -> Result<()> {
        let mode = self.encoding.palette();
        let palette = self.dir.join("palette.png");
        let mut cmd = Self::concat(list);
        // Reloading also clears paletteuse's reverse lookup cache every frame.
        let mut apply = format!("paletteuse=new=1:dither={}", self.encoding.dither());
        if self.encoding.dither() == 1 {
            apply.push_str(&format!(":bayer_scale={}", self.encoding.bayer_scale()));
        }
        let graph = if mode == Palette::Single {
            // Each frame produces its own palette, so the two branches stay in sync.
            format!(
                "[0:v]split[raw][hist];[hist]{HISTOGRAM},palettegen=stats_mode=single[p];[raw][p]{apply}[gif]"
            )
        } else {
            // full/diff only emit a palette at EOF. A split here would queue
            // the entire recording in the other branch waiting for it.
            let generate = if mode == Palette::Diff {
                // palettegen counts the previous value of each changed pixel.
                // Flush the final scene with a transparent sentinel only in
                // this analysis pass. It never reaches the GIF encoder.
                "tpad=stop=1:stop_mode=add:color=black@0,palettegen=stats_mode=diff"
            } else {
                "palettegen=stats_mode=full"
            };
            let mut first = Self::concat(list);
            first.args([
                "-an",
                "-vf",
                &format!("{HISTOGRAM},{generate}"),
                "-frames:v",
                "1",
                "-update",
                "1",
            ]);
            self.finish(
                first,
                &palette,
                tr!(
                    "Cannot create the GIF palette",
                    "Не удалось создать палитру GIF"
                ),
                None,
            )?;
            cmd.args(["-protocol_whitelist", "file", "-threads", "1", "-i"])
                .arg(&palette);
            format!("[0:v][1:v]{apply}[gif]")
        };
        cmd.args([
            "-filter_complex",
            &graph,
            "-map",
            "[gif]",
            "-an",
            "-c:v",
            "gif",
            "-loop",
            "0",
        ]);
        let result = self.finish(
            cmd,
            out,
            tr!(
                "Cannot save GIF. Check FFmpeg or try Fast mode.",
                "Не удалось сохранить GIF. Проверьте FFmpeg или выберите быстрый режим."
            ),
            events,
        );
        if mode != Palette::Single {
            fs::remove_file(palette)?;
        }
        result
    }
}
