<img src="docs/readme/cover.webp" width="100%" alt="RustX">

<p align="center">
  <strong>Screen capture and recording for Windows</strong><br>
  Select a region, mark up a screenshot and send it to your own server.
</p>

<p align="center">
  <a href="https://github.com/Anerson-Auf/RustX/releases/latest"><img src="docs/readme/download.svg" width="195" alt="Download RustX"></a><br>
  <sub>Windows x64 · Run the setup.exe asset to install for your account.</sub>
</p>

<img src="docs/readme/windows.png" width="100%" alt="RustX capture controls and sample history">

**Capture a region.** Press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>F8</kbd> to freeze the screen. Draw a rectangle, ellipse or freehand selection. Drag the selection to move it or pull a corner to resize it. Press Enter to save. Enable **Save selection on release** for a single-drag capture.

**Capture without freezing the screen.** Choose the first icon under **Region**, or assign **Live region** to a shortcut. Drag and release to capture the current frame. Hold Shift as you release to adjust the box. Use arrows to move, Ctrl + arrows to resize and Enter to capture. For a local result, press E to edit, C to copy, P to pin, G for GIF or V for MP4.

**Select a window in one click.** Point at a window or a native control. Click the highlighted area to select it, or hold Alt to highlight the whole window. Drag to draw your own rectangle. The result includes any other windows covering that area. Turn detection off in Settings or for an individual shortcut.

**Line up the edges.** In region capture, the magnifier shows the pixel under the pointer, its screen coordinates and its HEX color. Use the arrow keys to move one pixel at a time. Hold Shift to move ten. F3 toggles the magnifier and F4 toggles the screen crosshair.

**Use the side buttons.** In **Settings → Region capture → Options → Mouse**, assign X1 to **Switch tools** and X2 to **Capture selection**. Draw an ellipse, press X1 to switch to the arrow tool, mark a detail and press X2 to finish. RustX also imports mouse assignments from ShareX.

**Keep your favorite tools together.** Open **Settings → Region capture → Options → Toolbar**. Select a tool and use the arrows to move it. Hide tools you rarely use, or turn on **Compact toolbar** to keep a single row. Press F5 during capture to reveal everything.

<details><summary>Customize the region toolbar</summary>

<img src="docs/readme/tool-order.png" width="100%" alt="Toolbar settings with the arrow tool selected and its imported shortcuts">

ShareX layouts carry over on import. Enable **ShareX tool keys** to use their shortcuts too. For example, an imported V can select the Move tool. Press F6 to switch back to the RustX keys for this capture.

<img src="docs/readme/region-toolbar.png" width="100%" alt="Compact selection toolbar with groups for region shapes and annotations">

RustX can reopen the toolbar at its saved ShareX position. Turn off **Use ShareX position** to center it on the active monitor. Press **H** to move it for the current capture.

</details>

<details><summary>View the magnifier and region settings</summary>

<img src="docs/readme/lens.png" width="100%" alt="Pixel grid beside the capture pointer with screen coordinates and the current color">

By default, hold Ctrl and scroll to resize the lens. Add Shift to change how many pixels it shows. These adjustments last for the current capture. Choose **Settings → Region capture → Options** to change the defaults.

<img src="docs/readme/guides.png" width="100%" alt="Region capture settings for the lens, crosshair, dimming and active monitor">

Enable **ShareX pixel format** to show coordinates, RGB and HEX together or use your [imported pixel template](docs/sharex.md).

If you usually work on one display, enable **Capture only the active monitor**. RustX freezes just the display under the pointer and allocates a smaller frame on multi-monitor desktops. Enable **Select multiple regions** to add regions without holding Ctrl. Press Enter to finish.

<img src="docs/readme/mouse.png" width="100%" alt="Right, middle and side button assignments and wheel controls">

**Remove or cancel** removes the annotation or region under the pointer. Clicking empty space cancels the capture. If you reassign the middle button, use **J** to pan.

</details>

**Edit a screenshot.** Add arrows, labels and numbered steps. Use **Redact** to cover sensitive information with a solid fill. Press <kbd>X</kbd>, select a patch and drag it to move those pixels. Shift + X moves a copy. Cutouts and shaped selections use transparent PNG. Drop an image onto RustX or press Ctrl + V on the Capture page to edit a copy from the clipboard.

**Make a row of copies.** Select the screenshot area, press **Shift + X** and draw a box around a detail. Drag it into place. Press **Ctrl + D** for each extra copy. Drag a side handle to change only the width or height, or a corner to change both. Hold Shift to keep the proportions. **Original size** restores the selected copy.

<img src="docs/readme/patch-resize.png" width="100%" alt="Copies of the same detail with independent widths and heights in the region editor">

When two copies overlap, use **Alt + click** to select the one underneath. Move it one pixel at a time with the arrow keys, or ten with Shift.

**Move an irregular detail.** Press **X** to cut or **Shift + X** to copy. Press **L** and draw around the detail, then drag it into place. For straight sides, use **Shift + L**, click the vertices and press Enter to close the polygon. Use **E** for an ellipse, **U** for rounded corners or Tab for a rectangle. Ctrl + Z undoes the first move and the cut together.

<details><summary>See an elliptical cutout and a polygon copy</summary>

<img src="docs/readme/shape-patch.png" width="100%" alt="Region editor with an elliptical part of a button moved and a polygon copied beneath the original">

</details>

**Place another image.** Press <kbd>Shift</kbd> + <kbd>I</kbd> and click inside the capture or draw a box before choosing a file. Ctrl + O places the file in the center of the first region. You can also drop a file onto the canvas or paste from the clipboard.

**Add an emoji.** Press <kbd>Shift</kbd> + <kbd>E</kbd>, then click or draw a box. Choose a category, type an English name or paste one emoji. Click the waving hand to change skin tone. The emoji becomes a picture layer you can move, resize and duplicate.

<details><summary>Choose and replace an emoji</summary>

<img src="docs/readme/emoji.png" alt="Emoji picker with categories, search and keyboard selection" width="100%">

Use Tab to change categories, Page Up or Page Down to browse, and the arrow keys to select. Press Enter to insert or Esc to cancel. Select a picture and press Ctrl + Shift + E to replace it with an emoji. Ctrl + Z restores the previous layer.

<img src="docs/readme/emoji-layer.png" alt="An emoji selected for resizing on the canvas" width="100%">

</details>

<details><summary>View the region editor</summary>

<img src="docs/readme/editor.png" alt="A region selected in the editor with an arrow annotation" width="100%">

Press **M** and click an object. Drag a blue handle to resize it, or drag an endpoint to change an arrow. Use the palette to recolor a drawing. Double-click a label or speech balloon to edit the text. Press Esc to discard your text changes.

**Edit a label.** Click to place the caret and drag to select words. Use **−** and **+** for 10–96 px text. On a plain label, cycle **Plain**, **Fill** and **Outline** for contrast. Shift + Enter starts a new line. Enter applies the edit.

<details><summary>Replace selected text in a screenshot</summary>

<img src="docs/readme/text-edit.png" width="100%" alt="A selected word inside a screenshot annotation">

</details>

<img src="docs/readme/layer.png" alt="Arrow endpoints and controls for the selected layer" width="100%">

Drag a corner to resize a picture. Hold Shift to change its proportions, or use Shift + wheel over the picture to zoom it. Ctrl + Shift + O fits a replacement into the selected layer without changing the order. Ctrl + Z restores the previous picture.

<img src="docs/readme/picture-layer.png" alt="An inserted picture with corner handles and layer controls" width="100%">

</details>

**Remove a section from the middle.** Press <kbd>Shift</kbd> + <kbd>U</kbd> in the editor. Choose **Rows** (H) and drag vertically across the unwanted rows. Choose **Cols** (V) and drag horizontally to remove columns. Release to join the edges. Undo with Ctrl + Z and redo with Ctrl + Y.

<details><summary>View cut out and image effects</summary>

<img src="docs/readme/strip.png" width="100%" alt="Orange band covering a row to remove from a screenshot">

Zoom with the wheel, pan with the middle mouse button and press 0 to fit the preview. These controls leave the exported size unchanged. Use R or Shift + R to rotate. For a transparent frame, round the corners and add padding. Choose a background swatch to fill the transparent areas.

**Tools → Image effects** opens an existing file. **Frame image** adds rounded corners, padding and a gradient. Press Ctrl + O to append a ShareX `.sxie` preset. [See supported effects](docs/sharex.md#image-effects).

Press Enter to save a new file, Ctrl + C to copy or P to pin. Saving from the effects panel stays local even with automatic uploads enabled. Use Ctrl + U to save and upload. Esc cancels a drag or discards the effects and returns to the annotations.

</details>

**Edit a photo in layers.** Choose **Tools → Photo editor**. Open an image with Ctrl + O, paste another as a layer and drag it into position. Select an area with M and add an adjustment to change just that part. Press D to hide pixels on the mask or R to bring them back.

<details><summary>Photo editor, adjustments and masks</summary>

<img src="docs/readme/photo.png" width="100%" alt="Editing vibrance on a separate layer above two landscape layers">

Ctrl + S saves a [layered .sxpe project](docs/sharex.md#photo-editor), including hidden content. To share the visible result, export PNG, WebP or JPEG. Press Ctrl + C to copy the composite.

</details>

**Draw pixel art.** Choose **Tools → Pixel editor**. Start with a blank grid or open a small image, GIF or [ShareX pixel project](docs/sharex.md#pixel-editor). Press M to select, V to move and Esc to clear the selection. Ctrl + D duplicates the current frame. Press Space to preview the animation.

<details><summary>Pixel editor, layers and animation</summary>

<img src="docs/readme/pixels.png" width="100%" alt="A five-frame sunset animation with two layers in the pixel editor">

Use the wheel to zoom around the pointer and the middle button to pan. Hold Alt to sample a color. Right-click draws with the second color and X swaps the two. The mirror button reflects brush strokes across either axis or both.

Ctrl + S writes a new `.sxpixel` project. **PNG** exports the current frame, **GIF** creates a looping animation and **Sheet** lays out the frames left to right in a single PNG. All three exports stay local.

</details>

**Browse images.** Click a screenshot filename in History or choose **Tools → Image viewer**. Open a single picture to browse its folder, or select several files to keep that selection together. Use ← and → to switch images, scroll to zoom at the pointer and drag to pan. Press 1 for actual pixels, 0 to fit, P to pin or E to edit a copy.

**Remove a background.** Choose **Tools → Remove background**. For flat colors, click **Remove** or use the eyedropper to select a patch. For photos, open a [compatible ONNX model](docs/sharex.md#background-removal). Both run locally. Compare the cutout with the original and press Ctrl + S to save a transparent PNG.

**Ask about an image.** Choose **Tools → Analyze image**. Enter a vision model, a question and your API key. You can also use a local Chat Completions server. Review the destination before sending. The provider receives the entire frame, including areas outside the current zoom. [Providers and import settings](docs/sharex.md#image-analysis).

**Check what a file reveals.** Open **Tools → Metadata** or press I in the viewer. Filter by tag or value with Ctrl + F. Click a row to copy its value, or click the copy icon to copy the filtered list. **Clean PNG** saves a new image in the capture folder. For recordings, **Clean AV copy** keeps audio and video and drops subtitles, chapters and attachments. [Formats and limits](docs/sharex.md#viewer-and-metadata).

<details><summary>Image viewer, background removal, analysis and metadata</summary>

<img src="docs/readme/viewer.png" width="100%" alt="Image viewer with navigation, zoom, pin and edit controls">
<img src="docs/readme/cutout.png" width="100%" alt="Background removal with color tolerance, ONNX model selection and PNG export">
<img src="docs/readme/analysis-review.png" width="100%" alt="Reviewing the complete frame and prompt before a request to a local vision server">
<img src="docs/readme/metadata.png" width="100%" alt="File properties and embedded PNG tags with a button to save a clean copy">

</details>

**Process a batch of images.** In **Tools → Batch images**, choose **Resize**, **Split grid**, **Watermark**, **Create ICO** or **Convert**. Select up to 32 files. Drop more into the preview or use the arrows to check another image. In smaller windows, open the **File** tab to set the format and filename. Click the folder below the preview to change the destination, then press Ctrl + S to save copies.

<details><summary>View image tools and export options</summary>

<img src="docs/readme/resize.png" width="100%" alt="Preview of a resized image with four resize modes and a target size in pixels">

**Resize.** Fit adds padding. Fill crops around the center. Stretch changes the aspect ratio. Inside keeps the proportions and uses the requested size as a bounding box. Choose PNG or WebP to preserve transparency.

**Split grid.** Enter the number of columns and rows. The dashed lines show the cuts. RustX includes the last row and column of pixels even when the dimensions do not divide evenly.

<img src="docs/readme/split.png" width="100%" alt="Preview of a three-column, two-row split">

**Watermark.** Enter text or select a logo. Choose one of nine positions or drag the mark anywhere in the preview. Adjust the size, margin, opacity and angle. The same relative position applies to every image in the batch.

<img src="docs/readme/watermark.png" width="100%" alt="A text watermark in the lower right corner with position, size, angle and opacity controls">

**Create ICO.** Pick the sizes you need. RustX packs the selected sizes into one Windows icon per source image.

Use `$filename` for the source name without its extension and `$index` for the file number. For example, `$index-$filename` produces `01-cover.png` for the first image named `cover.jpg` when exporting to PNG. Esc cancels an export. Completed files stay in the output folder.

</details>

**Give each shortcut its own settings.** In **Settings**, click the sliders beside a shortcut. For example, use one region shortcut to copy a screenshot without writing a file. Use another to open the editor, save a PNG and copy its path. Set **Default** on any option to follow future changes to the global settings.

**Send screenshots and recordings to different servers.** Open **Destinations** beside the shortcut name. Pick an image server, then select **Files & recordings** and choose where GIFs and MP4s should go. **No server** leaves that type unassigned. For an older import with a single server, set the three destinations here or import the original ShareX folder again. [How RustX reads ShareX destinations](docs/sharex.md#shortcut-destinations)

<details><summary>View shortcut settings</summary>

<img src="docs/readme/workflow.png" alt="Capture options for a single keyboard shortcut" width="100%">

Choose **Photo editor** as the result to work with the capture as a layer before saving. RustX asks before replacing an edited document. [Photo editor shortcuts and limits](docs/sharex.md#photo-editor)

<img src="docs/readme/routes.png" alt="Separate image, recording and text servers for the same region shortcut" width="100%">

</details>

**Decide after capture.** Set **Result → Ask each time** in Settings or for an individual shortcut. Pick an action with keys 1–7. **Save locally** and **Save as…** keep screenshots on your computer even if automatic uploads are enabled. Press Esc to return to the editor.

<details><summary>View the action menu</summary>

<img src="docs/readme/actions.png" alt="Choices after capturing a region" width="100%">

</details>

**Work at pixel level.** Zoom with the wheel and drag with the middle button to pan. Press <kbd>0</kbd> to reset the view. Press **D** and drag to measure the width, height, distance and angle. Ctrl + C copies the measurement. The ruler stays out of the saved image.

**Insert an image.** In the editor, press Ctrl + V to paste a picture. Drag to position it and use Shift + wheel over the picture to resize it. The editor limits retained picture layers to 32 MiB and scales down incoming images to fit the remaining space.

**Keep a reference visible.** Press <kbd>P</kbd> to pin a selection. On the Capture page, use the pin icon for an image in History, a file or the clipboard. Drag to move it, scroll to zoom and hold Ctrl while scrolling to adjust opacity. Double-click to shrink it to a thumbnail or restore it.

<details><summary>Pinned image controls</summary>

<img src="docs/readme/pin.png" alt="Pinned reference with the toolbar visible" width="520">

| Shortcut | Action |
| --- | --- |
| Ctrl + C | Copy the original image with transparency, at full resolution |
| Ctrl + S | Save the original in your capture folder. Transparent pins use PNG |
| E | Open the original in the editor. The pinned image stays unchanged |
| Arrow keys | Move one pixel, or ten with Shift |
| + / − | Zoom. Hold Ctrl to change opacity |
| Space | Switch between the thumbnail and the previous size |
| Middle click or 0 | Reset zoom and opacity |
| T / B | Toggle always on top or the border |
| Right-click or Esc | Close this pin |

Use **Settings → Pinned images** to adjust how new pins open. To dismiss all pins, choose **Capture → Pin to screen → Close all pins**.

</details>

**Combine regions.** Draw a selection, hold Ctrl and drag to include another area. The space between selections is transparent. Use **U** for rounded corners or **Shift + L** for a polygon. Click each vertex and press Enter to close the shape. Press Enter again to save. With quick capture enabled, hold Ctrl for the first selection too.

**Choose a window or display.** Click the ellipsis next to **Display**. An imported ShareX custom window shortcut looks for one visible window with the exact title. If two windows share that title, use the list to pick one.

**Reuse an outline.** Capture a region once, then choose **Settings → Saved region → Use last selection**. RustX remembers ellipses, rounded rectangles, polygons, freehand outlines and the gaps between multiple selections. You can also save a different selection on each custom region shortcut.

The next capture uses fresh pixels. Check the preview and cover sensitive details again before saving or uploading. RustX stores the outline without annotations, pasted images or redactions. Plain rectangles without edits still capture immediately.

**Pin and copy.** Under **Settings → After capture**, choose **Pin and copy** to keep a floating image and paste the same screenshot into another app. This action writes no file.

**Record GIF or MP4.** Install [FFmpeg](https://ffmpeg.org/download.html) with gdigrab on your PATH. The first recording shortcut checks for desktop capture support before you draw a region. You can also select an unmarked rectangle in the screenshot editor and press <kbd>G</kbd> or <kbd>V</kbd>. The default MP4 encoder is libx264. Audio is off by default.

**Keep a silent shortcut.** Open the shortcut settings for an MP4 recording. Under **MP4 audio**, choose **Off** to record silently even when the global microphone is on. A second shortcut can use **Choose input** to record from a specific DirectShow device. **Default** follows your global setting.

**Give yourself time to switch windows.** In **Settings → Recording**, choose a countdown. While the countdown has focus, press Enter to start early or Esc to cancel. If you switch windows, use the recording toggle to cancel. The countdown runs once and does not count towards the recording limit. Set a different delay for a specific GIF or MP4 shortcut under **Settings → Shortcuts → Record**.

<img src="docs/readme/countdown.png" width="416" alt="Three seconds before recording a 1920 × 1080 MP4, with Cancel and Start now controls">

**Choose an MP4 encoder.** In **Settings → Recording**, choose H.264 or H.265 and select CPU, NVIDIA NVENC, AMD AMF or Intel Quick Sync. Click **Test encoder** to encode four generated frames without reading the screen or microphone. If a hardware encoder fails, check the driver or switch to CPU. [See how ShareX presets are imported](docs/sharex.md#mp4-encoders).

**Adjust MP4 quality.** For CPU recording, start with `veryfast` and CRF 20. Try `ultrafast` to reduce CPU usage or CRF 18 for sharper detail. Hardware encoders keep separate target bitrates. The AAC bitrate applies only when you select an audio input. Use **Default** beside a shortcut setting to follow the global value.

<details><summary>View the shortcut settings</summary>

<img src="docs/readme/recorder.png" width="100%" alt="Frame rate, x264 preset, quality and AAC bitrate for a recording shortcut">

For example, you can keep H.264 as the default and use H.265 with NVENC for one recording shortcut.

<img src="docs/readme/nvenc.png" width="100%" alt="A shortcut set to HEVC with the NVIDIA hardware encoder and its P4 preset">

</details>

**Choose a GIF size.** In **Settings → Recording**, choose 640, 960 or 1280 pixels wide, or **Original** for small text. A recording shortcut can use its own width. Smaller selections keep their size. To limit memory use, RustX scales down frames over 2,073,600 pixels or 4,096 pixels on either side.

**Choose GIF colors.** Under **Settings → Recording → GIF palette**, leave **Fast** on to save immediately. Try **Changes** for app demos, **Full** for a consistent palette across scenes or **Per frame** when the colors change completely. These three modes use temporary disk space and finish encoding after you stop.

<details><summary>GIF settings for a shortcut</summary>

<img src="docs/readme/gif-palette.png" width="100%" alt="A GIF shortcut with Changes, Bayer dithering and scale 2 selected">

For diagrams with flat colors, try turning dithering off. For gradients, choose **Bayer** and start at scale 2. Increase the scale if the pattern looks too strong. [ShareX GIF settings and temporary files](docs/sharex.md#gif-palettes)

</details>

**Show clicks in a tutorial.** Open **Settings → Recording → Click highlights**. Choose a ripple or circle, set a color for each mouse button and enable automatic highlighting during recordings. You can hide the pointer independently. For a live demo, switch highlights on and off from **Tools** or assign a shortcut.

<details><summary>View click settings</summary>

<img src="docs/readme/clicks.png" width="100%" alt="Click highlights with timing, intensity and mouse button colors">

</details>

**Pause and resume.** Use the top bar or assign a shortcut in **Settings → Shortcuts → Record**. Pausing releases the screen and audio inputs. Resume uses the same coordinates. Choose **Save** or press the original toggle shortcut to finish. The trash button pauses the recording and asks for confirmation. **Keep** leaves it paused.

**Change the recording area.** Use the crop icon in the top bar, the tray menu or a **Change recording area** shortcut. RustX pauses the GIF or MP4 before showing the outline. Drag inside to move it, drag a corner to resize or draw a new box outside. Arrow keys move the box by one pixel. Hold Ctrl to resize and Shift for ten-pixel steps. Press Enter to resume or Esc to stay paused with the previous area.

The first selection sets the output size. RustX fits later selections into that frame and fills unused space with black. Moving a box without resizing it preserves the scale.

<details><summary>View the recording controls</summary>

<img src="docs/readme/paused.png" width="100%" alt="Paused recording with the crop button between Resume and Save">

</details>

Scrolling and timed captures also require an unmarked rectangle. For MP4, RustX pads odd frame dimensions with black pixels without capturing outside the selection.

**Control recordings.** In **Settings → Recording**, choose separate frame rates for GIF and MP4. Pick a stop time from 3 to 60 seconds or stop manually. For MP4 audio, choose a DirectShow input. Select **Disable** to go back to silent video. GIF never captures audio.

**Record the active window or a saved area.** Assign the corresponding MP4 or GIF shortcut under **Record**. Check the preview and press Enter to start. Recording uses the marked screen coordinates. If you move the window, the recording area stays put. A separate **Stop recording** shortcut ends either format without starting another recording.

**Follow a moving window.** Under **Settings → Shortcuts → Record**, assign **MP4 · follow window** or **GIF · follow window**. Focus the target and press the shortcut. You can drag the window between displays. Keep it visible and at its original size. Closing, minimizing or resizing it ends the take. Requires [FFmpeg 7.0 or later with gdigrab](docs/sharex.md#window-recording).

Interrupted recordings stay local. Look for `RustX-partial-` in History if the target window disappeared. To review a finished GIF or MP4 when automatic uploads are enabled, open its shortcut settings and choose **Before upload → Ask first**.

<details><summary>Set up a GIF that follows a window</summary>

<img src="docs/readme/follow-window.png" width="100%" alt="GIF shortcut that follows the foreground window">

</details>

**Trim a recording.** Select the scissors beside a GIF or MP4 in History. You can also drop a file onto **Tools** or choose **Trim video** or **Trim GIF**. Install `ffmpeg` and `ffprobe` on your PATH. The preview plays silently. MP4 keeps the first audio track unless you choose **Mute**.

<details><summary>View the timeline and keyboard controls</summary>

<img src="docs/readme/trim.png" width="100%" alt="Video timeline with a crop rectangle, orange range markers and the current frame">

| Action | Control |
| --- | --- |
| Set the range | Drag the orange handles, or use I for the first frame and O for the last |
| Play or pause | Space |
| Step or skip a second | Left or Right, hold Shift for one second |
| Jump to a range boundary | Home or End |
| Crop | Draw on the frame. Drag inside to move it. Shift + drag redraws it |
| Clear the crop or reset both crop and range | C or R |
| Save a local copy | Enter |
| Cancel export or leave the editor | Esc |

</details>

**Export a clip or still.** Choose MP4, GIF or PNG. PNG saves the current frame. For sensitive footage, keep **Keyframes** off. Fast stream copying can include earlier frames. **Lossless** appears for GIF selections that can start independently. Cropping requires re-encoding. **Save copy** keeps the original file and never uploads the result.

**Create a contact sheet.** Open **Tools → Contact sheet**, select a file and adjust the time range. Pick a grid from 2×2 to 5×5 to save evenly spaced frames in one PNG.

**Capture a scrolling page.** Select only the scrolling content and press <kbd>S</kbd>. Scroll down in small steps with overlap between frames. Pause for three seconds to finish. If consecutive frames stop matching or the capture reaches a size or frame limit, RustX keeps the matched portion and tells you where it stopped. Click **↓** to try again.

Use PNG for very long pages. If the image reaches the WebP or JPEG height limit, RustX saves the part that fits. A mouse click or a modifier key can interrupt auto-scrolling. Check the message before moving on.

**Let RustX scroll.** Add an **Auto-scroll capture** shortcut in Settings. Focus the page, press the shortcut, select just the scrolling area and press Enter. Leave sticky headers and sidebars outside the selection. Press the same shortcut again to save, or Esc to cancel. Apps that ignore window scroll messages still work with manual capture.

**Keep capture tools within reach.** Choose **Tools → Actions toolbar**. Drag the handle on the left to move the strip. Use the settings icon beside **Actions toolbar** to choose commands, add separators, lock the position or show it at startup.

<img src="docs/readme/toolbar.png" alt="Floating toolbar with region, desktop, window, recording, pin, OCR and clipboard actions">

**Inspect a window.** Choose **Tools → Inspect window**. Select a window from the list or click **Pick in 3 s** and point at it. Copy the process name, class, coordinates and DPI. Choose **Borderless** to expand the window across its display or **Always on top** to keep it visible. Use **Restore** to undo changes. RustX also tries to restore changed windows on normal exit.

<details><summary>Window details and toolbar settings</summary>

<img src="docs/readme/inspect.png" alt="Sample window details and restore controls" width="100%">
<img src="docs/readme/toolbars.png" alt="Customizing the floating toolbar" width="100%">

</details>

**Check a connection.** Open **Tools → Network monitor** in its own window. Choose an ICMP target and click **Start**, or select **Traffic only** for local adapter speeds without sending requests. Click the chart and use ← and → to inspect individual readings. Ctrl + S saves the selected range as CSV. [How RustX counts missed replies](docs/sharex.md#network-monitor).

<details><summary>Latency and traffic charts</summary>

<img src="docs/readme/network.png" alt="Example latency history with a short outage and a recovery" width="100%">
<img src="docs/readme/traffic.png" alt="Example receive and send rates with an individual sample selected" width="100%">

</details>

**Check a display.** Open **Tools → Monitor test**. Keys 1–5 switch between grayscale, RGB, gradient, pixel patterns and motion. Adjust the selected value with ↑ and ↓. Hold Shift for larger steps. Space pauses motion, H hides the controls, M switches displays and Esc exits.

<details><summary>Gradient controls</summary>

<img src="docs/readme/gradient.png" alt="Two-color gradient with separate channel and direction controls">

</details>

**Take timed screenshots.** Set the interval and frame count in Settings. Select a region and press <kbd>I</kbd>. Press Esc or use the **Stop timed captures** shortcut to finish early. Completed screenshots stay in History.

**Move from ShareX.** Use **Servers → From ShareX** to import configurations from Documents, or **Import file** for a single `.sxcu` profile or backup. RustX reads custom HTTP uploaders, shared folders, FTP, FTPS, SFTP and Amazon S3 settings. It can reuse valid access tokens for Dropbox, Google Drive, OneDrive, Box, Google Cloud Storage, Imgur and GitHub Gist. Re-enter protected or expired tokens. Review image, file and text destinations before enabling automatic uploads. [See supported settings, requirements and limits](docs/sharex.md).

**Set up a server.** Open **Servers → New**, choose a template and save the profile. Select a destination for each content type. [Self-hosted options](docs/sharex.md#self-hosted-services) include Nextcloud, ownCloud, Seafile, Immich, Plik, Chevereto, Pomf and Hastebin.

**Use your own storage.** Enter the host and a destination folder for SFTP, FTPS or FTP. For Amazon S3 or Backblaze B2, choose a bucket. For Azure Blob Storage, choose an account and container. A prefix such as `screens/%y/%mo` groups uploads by year and month. A link to a private object still requires permission to read it. [Storage settings and requirements](docs/sharex.md#storage-accounts)

<details><summary>Configure Amazon S3, Backblaze B2 or Azure Blob Storage</summary>

<img src="docs/readme/s3.png" width="100%" alt="Amazon S3 settings with masked access keys, a monthly prefix and public read disabled">

<img src="docs/readme/b2.png" width="100%" alt="Backblaze B2 bucket, masked key ID and application key, object prefix and example link">

<img src="docs/readme/azure.png" width="100%" alt="Azure account, container and cloud selection with a custom link root">

Leave **Public read** off for private uploads. To share the configuration without the keys, choose **Export options → Without credentials**.

</details>

**Keep photos private or send a temporary link.** Immich returns a link to your library unless you enable sharing. For a one-time download, open **Servers → New → Plik**, enable **One download** and set a lifetime. Turn on **Password link** to add a login and password.

<details><summary>Edit a self-hosted server</summary>

<img src="docs/readme/plik.png" width="100%" alt="Plik profile with one download, a password and a 1.5 hour lifetime">

**Use a separate folder for captures.** Enter the installation URL, app password and existing folder in Nextcloud. Turn on **Public link** only if you want to share files outside your account. Press Ctrl + S to save.

<img src="docs/readme/nextcloud.png" width="100%" alt="Nextcloud settings with a Screenshots folder and seven-day public links">

**Reuse a setup.** Select the download icon and choose **Without credentials**. The template retains server paths and link options. Review those paths before sharing it. **Full profile** writes passwords and keys in plain text.

</details>

**Share a public link.** Choose **Servers → New → Public links** for ImgFish, vgy.me, Uguu or transfer.sh. You can use your own compatible Uguu or transfer.sh endpoint. Check the destination before sending. Anyone with the resulting link may be able to open the file. [See the supported settings](docs/sharex.md#public-links).

**Use a photo account.** Add ImageShack or Flickr under **Public links**. You will need your own developer credentials. Flickr imports start private. ImageShack images can still be viewed by direct link when unlisted.

<details><summary>Choose Flickr visibility and metadata</summary>

<img src="docs/readme/flickr.png" width="100%" alt="Flickr account, photo metadata and visibility">

</details>

<details><summary>View server templates</summary>

<img src="docs/readme/providers.png" alt="Server templates for HTTP, self-hosted services, storage and cloud accounts" width="100%">

Set an ImgFish ID length or choose anonymous upload. For transfer.sh, leave either limit blank to use the server default.

<img src="docs/readme/imgfish.png" alt="ImgFish profile with a masked API key and a 16-character ID" width="100%">

<img src="docs/readme/transfer-sh.png" alt="A transfer.sh server with a seven-day lifetime and a three-download limit" width="100%">

**Cloud accounts.** Choose who can open a Box link or preview a Cloud Storage object URL. To share the settings without the access token, click the download icon and choose **Without token**. Review the folder and bucket names before sharing.

<img src="docs/readme/box.png" alt="Box folder and company sharing settings" width="100%">

<img src="docs/readme/gcs.png" alt="Google Cloud Storage object prefix, access and link preview" width="100%">

</details>

**Copy to a shared folder.** Choose **Servers → New → Shared folder**. Browse to an existing folder or enter a network path. Use `shots/%y/%mo` to sort files by month. If a web server already serves that directory, choose HTTPS and enter the public host and path. Check the sample path and link, save the profile, then assign it to images, files or text.

<details><summary>Preview a shared folder and public URL</summary>

<img src="docs/readme/shared-folder.png" alt="A Windows network share with a month-based subfolder and the corresponding public HTTPS link" width="100%">

For an imported profile, click the pencil, check the paths and click **Save** before the first transfer. A blank link root produces a `file://` URL that can reveal the folder path. Existing files are never replaced. [Shared folder settings](docs/sharex.md#shared-folders).

</details>

**Test an uploader offline.** Open a custom HTTP profile and click the play icon. Paste a sample JSON, XML or plain text response and click **Parse**. To test header expressions, include the HTTP status line, headers and a blank line before the body. Esc returns to the unsaved profile. RustX sends no request and does not save the sample.

<details><summary>View the response tester</summary>

<img src="docs/readme/response.png" alt="Sample JSON mapped to an image URL, thumbnail and private deletion link" width="100%">

</details>

**Share a folder listing.** Choose **Tools → Index folder**, select a local folder and choose TXT, HTML, XML or JSON. Set the depth and whether to include files, sizes and hidden entries. **Review list** creates an editable draft with the names of the selected entries. Check the names, remove anything private, then copy the text, save it locally with Ctrl + S or send it to a text server with Ctrl + Enter. [Import folder preferences](docs/sharex.md#folder-index).

<details><summary>Folder options and JSON draft</summary>

<img src="docs/readme/index-folder.png" width="100%" alt="Folder depth, hidden files, size and output format options">
<img src="docs/readme/index-review.png" width="100%" alt="Reviewing the JSON listing before saving or sending it">

</details>

**Send a folder or several files.** Choose **Capture → Files**. Drop a folder or select up to 100 files. Check each destination, click a server to change it or use **Set for all**. The × beside a file removes it from the queue and leaves it on disk. Click **Upload** to start.

<details><summary>View the upload queue</summary>

<img src="docs/readme/queue.png" width="100%" alt="Upload queue with a destination and size beside each file">

RustX sends one file at a time. **Stop** finishes the current transfer and keeps the remaining files in the queue. Copy individual links or use **Copy links** for the whole list. Retrying skips completed uploads. If the server accepted a request but returned no usable link, check the server before resending.

</details>

**Review a clipboard upload.** Choose **Clipboard** on the Capture page. Check the image or text and use the server button to change the destination for this upload. For text, click the pen to edit the draft. Files copied in Explorer open in the upload queue. Click **Upload** to send. Press Esc to cancel before sending.

<details><summary>View a clipboard review</summary>

<img src='docs/readme/clipboard.png' width='100%' alt='Clipboard text preview with an edit button and destination switcher'>

</details>

**Choose servers by extension.** Under **Settings → File rules**, list image and text extensions. Other files go to the file server. A shortcut or a watched folder can use different lists. To keep local names private, enable **Rename files on upload** and use a pattern such as `%ra{12}`. The queue shows the outgoing name before you send. For a single batch, click **Random names** (the crossed-out eye in a compact window). Click again to restore the previous names.

<details><summary>View filename patterns and extension rules</summary>

<img src="docs/readme/file-rules.png" width="100%" alt="File rules for a shortcut with a filename preview and separate image and text extensions">

[Supported ShareX fields and name tokens](docs/sharex.md#file-rules)

</details>

**Watch a folder.** Go to **Settings → Watch folders → Manage folders**. Add a local folder, set a filter such as `*.png;*.webp` and click **Start review**. The folder button in the top bar opens the inbox. Click **Review** to choose destinations in the queue.

<details><summary>View folder rules</summary>

<img src="docs/readme/folders.png" width="100%" alt="A folder in review mode with a filename filter and subfolder setting">

For unattended uploads, pick a specific server, click **Auto-upload** and check its address before enabling it. Future matching files are sent without further prompts. Files already in the inbox still need review. [Read the limits and exclusions](docs/sharex.md#watch-folders).

</details>

**Upload from a URL.** Open **Capture → Files → From URL** and paste one direct file link per line. **Download** fetches temporary copies. Check their sizes and destinations in the queue, then click **Upload**. Closing the queue removes the temporary copies. You can also bind **Upload from URL** under **Settings → Add shortcut → App**.

<details><summary>View the URL importer</summary>

<img src="docs/readme/url-input.png" width="100%" alt="Two direct links ready for download and review">

</details>

**Edit text before sending.** On the Capture page, click the **T** icon or assign **Upload text** under **Settings → Add shortcut → App**. The editor starts with the clipboard text selected. Type to replace it or edit the current text. Click the server name to switch destinations for this upload. Ctrl + Enter sends the reviewed text. Ctrl + S saves a local `.txt` copy. An unsuccessful upload leaves your draft open.

<details><summary>View the text editor</summary>

<img src="docs/readme/text-draft.png" width="100%" alt="Text draft with character and byte counts, optional remote filename and server selection">

</details>

**Share code or logs.** Add Pastebin or Paste.ee under **Servers → New**, enter your own API key and choose **Text**. Review the draft for secrets before sending. [Visibility, expiration and imported keys](docs/sharex.md#text-services)

If a service accepts an upload but returns no usable link, check your account before sending another copy. **Retry** skips these entries in the queue.

<details><summary>Use uPaste with a personal API key</summary>

<img src="docs/readme/upaste.png" width="100%" alt="uPaste API profile with syntax and expiration settings">

</details>

**Encrypt a paste before sending.** Choose **Servers → New → Text sharing → PrivateBin**. Set the server and expiry. To limit access, choose **Burn after reading** or add a paste password. Send the entire link, including the part after `#`. Send any password through a separate channel.

<details><summary>Configure a PrivateBin server</summary>

<img src="docs/readme/privatebin.png" width="100%" alt="PrivateBin profile with Markdown, expiration and a masked paste password">

</details>

**Send a one-time link.** Select **Onetime Secret** under **Servers → New → Text sharing**. Choose a region and an expiration time. After uploading, copy the link yourself or show a QR code. Disable link previews in the receiving chat. A preview could use the link before the recipient opens it. For public snippets, choose **Paste2**.

<details><summary>Compare text destinations and the one-time result</summary>

<img src="docs/readme/one-time.png" width="100%" alt="Onetime Secret region and expiration settings">
<img src="docs/readme/one-time-result.png" width="100%" alt="One-time result with copy and QR controls">
<img src="docs/readme/paste2.png" width="100%" alt="Public Paste2 destination with a title and syntax setting">

</details>

**Upload an MP4 to YouTube.** Add a YouTube account under **Servers → New** and enter an access token with upload permission. Select it for **Files & recordings** on the recording shortcut. Imported profiles start private. Check the [visibility and video settings](docs/sharex.md#cloud-accounts) before sending.

<details><summary>Set video details and visibility</summary>

<img src="docs/readme/youtube.png" width="100%" alt="YouTube video metadata and visibility settings">

</details>

<details><summary>Set visibility and expiration</summary>

<img src="docs/readme/pastebin.png" width="100%" alt="Private Pastebin profile for Rust snippets with a raw link and one-week expiration">

<img src="docs/readme/paste-ee.png" width="100%" alt="Paste.ee profile with server-side encryption and a one-hour expiration request">

</details>

**Shorten a link.** Import your ShareX settings or select a template under **Servers → New → Short links**. Choose **Links** for that profile, then copy a URL and click **Shorten clipboard URL**. Check the destination before clicking **Shorten**. The service receives the full URL, including query parameters. RustX copies the short link to your clipboard.

**Share a link.** In the result window, click **Share URL** to choose a service for this link. Open an email draft, a social post or an image search. Set a default under **Settings → After upload** or choose a separate service for a shortcut. Opening a service passes the full URL, including query parameters.

**Send a file to another device.** Import your [Pushbullet profile](docs/sharex.md#url-sharing) or choose **Servers → New → Pushbullet**. Enter the token and the destination device ID. Choose **Files**, **Text** or **Share URL**. Anyone with a file's direct download URL can access it.

<details><summary>Choose a service or set up Pushbullet</summary>

<img src="docs/readme/share-url.png" width="100%" alt="Share URL picker with Reddit selected for one link and the destination host visible">

<img src="docs/readme/pushbullet.png" width="100%" alt="Pushbullet profile with a masked token and a single destination device">

</details>

**Send a finished link to a webhook.** Choose **Servers → New → Share URL** and set the endpoint, or import a [ShareX sharing profile](docs/sharex.md#url-sharing). Select **Share URL** on that profile. On the result screen, check the server and click **Send URL**. The original file stays where it is.

**Copy a link as Markdown, HTML, BBCode or wiki markup.** Click **…** beside an uploaded item in History or the queue. Pick a format, check the preview and press Ctrl + C. Choose **Tools → Format clipboard URL** to format an existing link locally. Both **Format clipboard URL** and **Last upload** can be bound under **Settings → Add shortcut → App**.

<details><summary>View link formats</summary>

<img src="docs/readme/links.png" alt="Markdown preview with a thumbnail linking to the original image" width="100%">

**Settings → After upload** controls the default format, automatic copying, QR codes and the result screen. To review before copying, turn on **Show upload result** and turn off **Copy link after upload**. Automatic shortening requires separate permission for the selected service.

</details>

**Bring your history.** Click the download icon next to **History** and choose ShareX's `History.json`. RustX keeps up to 100 recent entries without copying the original files. The filter beside History cycles through images, recordings and uploaded items. For new uploads, the key icon copies a private deletion link when the uploader provides one. Keep that link to yourself.

**Use local tools.** Compare two images of the same size, highlight changed pixels, join up to 32 images, strip metadata or create a thumbnail. Copy a HEX palette or a file's SHA-256 digest. These tools, scrolling captures and timed sequences save locally even when automatic uploads are enabled.

**After capture.** Choose what to copy in Settings. Options include the image, a file you can paste into Explorer, its file or folder path, OCR text and QR contents. You can also pin the screenshot, save a 512 px thumbnail, reveal the file in Explorer or show a QR code for an uploaded link. An uploaded link can replace the clipboard contents if **Copy link after upload** is enabled.

**Convert without preview.** Under **Tools**, enter a start time and length in seconds. Click MP4 or GIF and choose the source file. Leave the length empty to encode to the end or choose **Frame** to export a PNG at the selected time. Esc stops conversion. The original stays untouched.

**Choose a language.** RustX follows Windows by default. Russian language variants use Russian. Other languages fall back to English. Override the setting at **Settings → Language** or **Настройки → Язык**. Changes apply immediately.

<details>
<summary><strong>Keyboard shortcuts</strong></summary>

| Global shortcut | Action |
| --- | --- |
| Ctrl + Alt + F8 | Select a region |
| Ctrl + Alt + F9 | Capture the desktop |
| Ctrl + Alt + F10 | Capture the active window |
| Ctrl + Alt + F11 | Start or stop recording |

Choose **Settings → Shortcuts → Add shortcut**. Select Capture, Record, Editor, Tools or App, choose an action and press the keys. Change shortcuts in Settings if another app has registered them. You can assign multiple shortcuts to the same action and choose different servers. Minimize to the system tray to keep shortcuts active. Left-click the tray icon to restore RustX. Right-click for the action menu or hold Shift and right-click to capture a region.

**Keep RustX in the tray.** With **Settings → Close to tray** enabled, closing the window keeps your shortcuts active. Open RustX again to show the same window. Right-click the tray icon and choose **Quit RustX** to exit.

**Start at sign-in.** Check **Settings → Start with Windows** to start in the tray for your Windows account. This is off by default. Clear the checkbox to remove the startup entry. If RustX doesn't start, check **Settings → Apps → Startup** in Windows.

Installers from v0.9 onward remove their own startup entry on uninstall. If you installed an earlier version and updated in the app, clear **Start with Windows** before uninstalling. In-app updates replace the executable and keep the original uninstaller.

Use **Pause shortcuts** in Settings or the tray menu to release global shortcuts. A shortcut assigned to **Pause or resume shortcuts** stays active. **Pause in fullscreen** suppresses most commands while keeping the keys registered. [See exceptions and ShareX import options](docs/sharex.md#desktop-tools).

| In the editor | Action |
| --- | --- |
| Tab, E, L | Rectangle, ellipse, lasso |
| Space, ~ in rectangle mode | Capture the frozen desktop or the monitor under the pointer. In recording mode, confirm with Enter |
| F3, F4 | Toggle the magnifier or crosshair for this capture |
| F5, F6 | Show all tools or restore the layout, switch imported tool keys on or off |
| Ctrl + wheel, Ctrl + Shift + wheel | Resize the magnifier or adjust its zoom |
| Delete in region capture | Clear a rectangle or combined selection while keeping annotations. A selected object takes priority |
| U, Shift + L | Rounded rectangle, polygon. Backspace removes the last vertex |
| Ctrl + drag | Add a region to the current selection |
| Hold Ctrl after starting a rectangle | Move the draft without changing its size |
| Shift + drag | Draw a square or circle, or snap a line to a 45° increment |
| M, arrow keys | Move by dragging or nudge a pixel at a time. Hold Shift for ten pixels |
| Alt + click in Move mode | Cycle through overlapping objects |
| Ctrl + D, Delete | Duplicate or delete the selected object |
| Ctrl + C, Ctrl + X, Ctrl + V with a layer selected | Copy, cut or paste a layer inside this editor. Copying something else in Windows replaces that choice |
| Shift + Delete twice | Remove annotations, including redactions. Ctrl + Z restores them together |
| Ctrl + ↑, Ctrl + ↓ | Move one layer forward or backward |
| Home, End | Bring to the front or send to the back |
| F2, Ctrl + A while editing | Edit a label, select its text for replacement |
| A, R, F, T, B | Arrow, rectangle, pen, text, blur |
| Shift + T, K, N | Add a speech balloon, cursor or numbered step |
| Shift + E, Ctrl + Shift + E | Place an emoji or replace the selected picture with one |
| Shift + Enter, Ctrl + V while typing | Insert a line break or paste text |
| Click, drag, Shift + arrows | Place the caret or select part of a text annotation |
| Ctrl + arrows, Home, End | Move by word or go to a line boundary |
| Ctrl + A, C, X while typing | Select all text, copy or cut the selection |
| Ctrl + Z, Ctrl + Y while typing | Undo or redo a text edit |
| W | Smart eraser for simple backgrounds. Use Redact for sensitive data |
| J, middle drag, 0 | Pan tool, temporary pan, reset view |
| D | Measure a line |
| Ctrl + Shift + V, Shift + wheel | Insert a clipboard picture, resize a picture |
| X, Shift + X | Move or clone pixels. Choose the shape with Tab, E, U, L or Shift + L |
| S, I | Scrolling or timed capture |
| G, V, P | GIF, MP4, pin to screen |
| H, Ctrl + H | Move the toolbar to the opposite edge, hide or restore it |
| Ctrl + Z, Ctrl + Y | Undo or redo layer edits and selection moves or resizes. Each drag or held arrow counts as one step. History holds up to 256 steps |
| O, Q | Copy recognized text or the contents of a QR code |
| Ctrl + Shift + C | Copy the entire selection without saving. Ctrl + C also works when no layer or ruler is selected |
| Ctrl + U | Upload the edited image |
| Ctrl + S | Save with the configured capture actions |
| Ctrl + Shift + S | Save as PNG, WebP, JPEG or BMP using a new name |
| Esc | Cancel a drag or text edit, deselect an object, or close the editor |

</details>

<details>
<summary><strong>Storage and updates</strong></summary>

Screenshots go to `Pictures\RustX` by default. History stores the last 100 paths and links. Removing a history entry leaves the file on disk. Windows DPAPI protects settings and history in `%LOCALAPPDATA%\RustX\config.dpapi`.

In-app updates use [GitHub CLI](https://cli.github.com/) signed in with `gh auth login`. Installed copies check for updates at startup. Click the update button to download the new executable, verify its signature and restart. RustX downloads to the installation drive and reads the file in 64 KiB blocks for verification. It restores the previous version if startup fails. You can also download the latest installer from Releases.

</details>

<details>
<summary><strong>Build and release</strong></summary>

Install the Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK.

```powershell
cargo run --locked --release -p rustx --bin rustx -j 2
cargo test --locked --release -p rustx --bin rustx -j 2
```

[Windows release guide](docs/release.md)

**Check pin memory usage.** Build with `--features visual-tests` and run the test executable with `--measure --pin-cycles` from the project directory. The hidden GPUI preview creates 50 synthetic 3840 × 2160 frames, moves a patch, renders each 960 × 540 pin and checks that closing it releases the image. Compare the process working set at the log markers for cycles 10, 30 and 50. Add `--fresh-pins` for a run that creates a new window on every cycle. This measures the preview process including graphics resources. It does not measure screen capture or FFmpeg.

</details>
