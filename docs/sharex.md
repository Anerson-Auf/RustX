# ShareX compatibility

Choose **Servers → From ShareX** to read the ShareX folder in Windows Documents. Choose **Import file** for a single profile, settings file or backup. RustX leaves the original files unchanged.

| Input | Imported data |
| --- | --- |
| `.sxcu` | [Custom uploader](https://getsharex.com/docs/custom-uploader), including endpoint, headers, arguments and response template |
| `.sxie`, standalone effect JSON | Open in the effects panel or under **Settings → After capture**, separately from server profiles |
| `UploadersConfig.json` | Custom HTTP, [shared folders](#shared-folders), FTP, FTPS, SFTP, S3, B2, Azure and other supported accounts. Separate destinations for images, files, [text](#text-services), [URL shortening](#url-shortener-profiles) and [URL sharing](#url-sharing) |
| `ApplicationConfig.json` | Image format, JPEG quality, cursor, delay, output folder, supported after-capture actions, destinations, MP4 and GIF frame rates, fixed duration |
| `HotkeysConfig.json` | Supported capture, region, display, window and recording shortcuts. Import uploader settings in the same batch to preserve overrides |
| `.sxb`, `.zip` | The three JSON files above, read directly from the archive |

Identical profiles are merged. Empty endpoints are skipped without shifting later destination indices. An unnamed profile displays the server origin without its path or query. Automatic uploads turn off after importing, editing or switching destinations. Review each destination before turning them on again.

Importing a standalone `.sxcu` keeps your existing destinations. A backup can replace them with its own selections. When the specified account is missing, or the same index could refer to either a custom HTTP uploader or FTP, RustX leaves the destination unassigned. Choose an account in **Servers** before uploading.

A backup must contain at most one copy of each settings file. If it contains two `UploadersConfig.json` files, even in different folders, extract one consistent set of settings before importing. A shortcut index can refer to a different account in each copy.

Hover over the status line to read the full import report. The skipped count includes individual settings as well as profiles and shortcuts. For example, two blank uploader endpoints and a Bitly selection without an access token count as three skips even when every shortcut imports successfully. The report lists categories without including credential values or URLs.

A single `.sxcu` must contain a valid uploader. RustX preserves extra fields such as `Hotkeys` inside the profile without applying them to the app. Named and numeric `DestinationType` flags survive export. In a backup, an invalid destination index leaves that destination unassigned. Capture, clipboard and file shortcuts can keep their other destinations. A text-only upload or URL shortening shortcut with an unavailable override is skipped. Local window and display tools ignore uploader overrides.

## Supported destinations

Use this table to check a [ShareX 22 profile](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/Enums.cs) before moving. Each row counts entries in the corresponding ShareX destination list, including the custom option. **File uploader** routes an image or text file to the selected file service. A supported destination can still require a new key, token or account setting.

| Destination | Supported options | ShareX 22 entries |
| --- | --- | ---: |
| Image | Imgur, ImageShack, Flickr, Chevereto, vgy.me, custom uploader, file uploader | 7 of 8 |
| Text | Pastebin, Paste2, Paste.ee, GitHub Gist, uPaste, Hastebin, Onetime Secret, PrivateBin, custom uploader, file uploader | 10 of 12 |
| File | Dropbox, FTP (including FTPS and SFTP), OneDrive, Google Drive, puush, Box, Amazon S3, Google Cloud Storage, Azure Blob Storage, Backblaze B2, ownCloud / Nextcloud, Immich, Pushbullet, ImgFish, Pomf, Uguu, Seafile, s-ul, LobFile, transfer.sh, Plik, YouTube, shared folder, custom uploader | 24 of 31 |
| Short link | Bitly, is.gd, v.gd, TinyURL, YOURLS, Polr, Kutt, Zero Width Shortener, custom shortener | 9 of 14 |
| Share URL | Email draft, Facebook, Reddit, Pinterest, Tumblr, LinkedIn, VK, Pushbullet, Google Lens, Bing Visual Search, custom sharing service | 11 of 13 |

These counts describe import and request handling. External services can change or close. Test a new destination with a non-sensitive example before enabling automatic uploads.

## Shortcut destinations

Open **Settings → Shortcuts**, choose the settings icon beside the shortcut, then **Destinations**. Select **Images**, **Files & recordings** or **Text**. Choosing a server stores the three displayed destinations for this shortcut. **No server** leaves that type unassigned. **Reset all to defaults** follows the current global settings again. Changing destinations turns off automatic uploads.

An imported region shortcut can use separate accounts for images and recordings. Choosing G or V in the region editor uses the file destination. An omitted destination in a partial task reads the corresponding default provider during import. If an explicit selection is unavailable, choose a compatible profile in **Destinations**. A shortcut imported before v0.1.40 may have a single server override. Import the original settings folder again or set the three destinations manually to restore separate routes.

RustX reads the named destination fields and the numeric values in ShareX 14–22 settings with an `ApplicationVersion` or `Version` string. The numbers vary across releases. Compare the [20.2 definitions](https://github.com/ShareX/ShareX/blob/v20.2.0/ShareX.UploadersLib/Enums.cs) with [22.5](https://github.com/ShareX/ShareX/blob/v22.5.0/ShareX.UploadersLib/Enums.cs). Numeric destinations without a recognized version stay unassigned. Recognizing a provider name does not add support for its API.

## Desktop tools

**Auto-scroll capture** is a separate RustX shortcut. Imported `ScrollingCapture` shortcuts keep manual scrolling. Start with a visible foreground window and select at least 32 × 240 pixels inside the client area, under 10 megapixels. Press Enter to begin. RustX sends scroll messages to the selected window and stops on a change of window or loss of overlap. Up to 120 scroll steps, one minute and 96 MB of stitched RGB data are allowed. A format's maximum height can end the capture sooner. No automatic upload runs.

| ShareX action | RustX behavior |
| --- | --- |
| `InspectWindow`, `BorderlessWindow` | Open the window list with details for the active window when available. Choose the target before applying a change. |
| `ActiveWindowBorderless`, `ActiveWindowTopMost` | Toggle the frame or topmost state of the foreground window. Windows may block changes to elevated apps. |
| `MonitorTest` | Open five test patterns on the display under the pointer. Esc or switching away closes the test. |
| `NetworkMonitor` | Open the connection chart in a separate window. Press Start to measure. A second shortcut press brings the same window forward. |
| `ToggleActionsToolbar`, `ToggleTrayMenu` | Toggle the floating toolbar or open the RustX tray menu. |
| `DisableHotkeys`, `ExitShareX` | Toggle global shortcuts or ask to quit RustX. |

**Toolbar.** RustX reads up to 32 entries from `ActionsToolbarList` in order, even in a settings file without `DefaultTaskSettings`. `None` adds a separator. Unknown actions and extra entries count as skipped. If no usable actions remain, RustX keeps the current toolbar. It reads `ActionsToolbarPosition`, `ActionsToolbarLockPosition`, `ActionsToolbarStayTopMost` and `ActionsToolbarRunAtStartup`. The startup flag opens the toolbar when RustX starts. Windows may still include the toolbar in captures on some systems.

**Window settings.** RustX reads `ExcludeTaskbarArea` and `AutoCloseWindow` from `ToolsSettings.BorderlessWindowSettings`. Shortcuts with `UseDefaultToolsSettings` set to false can override these defaults. RustX ignores stored window titles. Frame changes are temporary. Apps can redraw their own borders or refuse a restore.

**Shortcut settings.** `DisableHotkeys` releases all shortcuts except the pause toggle. `DisableHotkeysOnFullscreen` leaves keys registered and suppresses most actions. Pause, stop and abort recording, stop timed captures, stop uploads, toggle shortcuts and toggle the active window frame remain available.

The shortcut importer recognizes all 85 non-empty action names in the [ShareX HotkeyType list used for testing](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX/Enums.cs). Some actions share a RustX tool. Import tests check the binding for each action. They do not execute the commands or validate every task option.

**Custom windows.** For a [CustomWindow shortcut](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX/CaptureHelpers/CaptureCustomWindow.cs), RustX reads `CaptureSettings.CaptureCustomWindow` from the default task or the shortcut override. Only a single visible, non-minimized window with the exact title qualifies. If the title changes during the delay or capture, RustX cancels the shot. Use **Ask each time** in the shortcut settings to restore the window list. A missing title also opens the list.

**Timing.** RustX reads `ScreenshotDelay` in seconds, rounds to milliseconds and caps the delay at 60 seconds. A value of `0.75` adds 750 ms to a screenshot. Recordings use a separate countdown.

## Photo editor

The ShareX `OpenInPhotoEditor` action sends the captured pixels directly to the RustX photo editor. It accepts up to 16 megapixels. If `AnnotateImage` is also selected, finish the region edit first. RustX asks before replacing an edited document. This path does not upload the capture automatically.

`PhotoEditor` opens a separate window. Press Ctrl + O for an image or [ShareX .sxpe project](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.PhotoEditor/Core/ProjectSerializer.cs). Press Ctrl + S to write a new layered project. Reusing an existing file name fails without changing the file. Nothing uploads automatically.

| Keys | Action |
| --- | --- |
| V, arrows, Shift + arrows | Move an image or group by dragging, one pixel or ten pixels |
| H, middle button, wheel, 0 | Pan, zoom at the pointer or fit the image |
| M, Enter, Esc | Select a rectangle, crop to it or clear the selection |
| B, E, I, Alt + click | Brush, eraser or color sampler |
| D, R | Paint a mask to hide or reveal pixels |
| Ctrl + C, Ctrl + V | Copy the visible composite or insert a clipboard image as a layer |
| Ctrl + J, Ctrl + G, Ctrl + E | Duplicate, group with the layer below or merge visible content into a new layer |
| Ctrl + Z, Ctrl + Y | Undo or redo |

**Adjustments.** Select an area before adding an adjustment to mask it to that rectangle. Click a value between the minus and plus buttons to reset it. Brightness and contrast, exposure, vibrance, hue and saturation, black and white, grayscale, inversion, posterization and threshold are editable layers. Filters, including [supported .sxie presets](#image-effects), change the active pixel layer. Duplicate it first to keep the original.

**Layer size.** In Filters, **Fit layer** centers the selected image on the canvas. The minus and plus buttons scale it around its center. The image becomes a smart object and retains its source pixels. **Rasterize** makes the visible part editable at canvas resolution. Save as a project before rasterizing if you need to keep the source pixels.

**Sharing.** The project can contain hidden layers, original smart object sources and pixels beyond the cropped canvas. Share a flattened PNG or WebP to include only the visible result. JPEG requires an opaque background. Solo affects the preview only.

**Project compatibility.** RustX reads and writes version 1 with raster layers, solid fills, the adjustments above, groups, layer masks, clipping and affine smart objects without active smart filters. Select a group to move it as a unit. Ctrl + G ungroups a visible, unlocked Pass Through group at full opacity without a mask or clipping. RustX selects the enclosing top-level group for a nested active layer. Saved selections and channels, guides, notes, counts, samplers, slices and paths pass through. Remove these in ShareX before cropping. Rendering can differ at edges and in color blend modes. Unsupported layer types, artboards, active layer styles, filters and blend modes stop import. Rasterize unsupported layers in a copy in ShareX first.

**Limits.** Images up to 16 megapixels and 16,384 pixels per side. Projects up to 128 MiB with 64 layers, eight levels of nesting and 96 MiB of decoded layer and mask data. The editor renders the visible region at up to 1.5 megapixels for preview and the full canvas for export. History shares unchanged pixel buffers and keeps up to 48 edits.

## Pixel editor

`PixelEditor` opens a separate window. A second press brings the same document forward. For a new sprite enter a size such as `48x32` and click **+**. Use **Ctrl + O** to open an image, GIF or [ShareX .sxpixel project](https://github.com/ShareX/ShareX/blob/master/ShareX.PixelEditor/Core/SpriteFile.cs). Save to a new name. RustX never uploads the document.

| Keys | Action |
| --- | --- |
| B, E, G, I | Pencil, eraser, contiguous fill, eyedropper |
| L, R, O | Line, rectangle, ellipse. **Filled** applies to rectangles and ellipses |
| M, V, H | Select, move selected pixels, pan |
| Ctrl + A, Esc | Select all, clear selection |
| Ctrl + X, C or V | Cut, copy or paste using the pixel editor’s own clipboard |
| Ctrl + Z or Y | Undo or redo a stroke, layer or frame change |
| ←, →, Ctrl + D, Space | Previous frame, next frame, duplicate, play or pause |

**Project compatibility.** RustX reads and writes version 1 with ungrouped pixel layers and Normal blending. It reads cropped cels at their original offsets and retains layer visibility, locking, reference flags, layer and cel opacity, the palette, active layer, current frame and frame times. Reference layers are visible while editing and excluded from image exports. Tags and slices pass through unchanged. Tags prevent frame insertion and deletion. Slices prevent cropping. RustX rejects linked cels, groups, other blend modes and tilemaps. GIF exports round delays to 10 ms and use binary transparency.

**Limits.** Up to 1024 × 1024 pixels, 64 layers, 512 frames and 8,388,608 pixels across all layers and frames. Input files are limited to 64 MiB. The undo history holds at most 100 edits with a 32 MiB budget for pixel data. Frames share their storage until edited.

## Network monitor

Choose **Tools → Network monitor**. Automatic sends IPv4 ICMP echo requests to Cloudflare (1.1.1.1), Google DNS (8.8.8.8) and Quad9 (9.9.9.9) in parallel. RustX charts the quickest successful reply. Choose a single provider to follow one route. A missing reply can also mean ICMP is blocked or rate-limited.

The timeout is two seconds. If the target stops replying, RustX retries after one second before logging a disconnect. Every failed attempt still counts toward the chart and availability. Availability is the percentage of successful samples. Average and P95 use successful round trips. Jitter is the average absolute difference between consecutive successful measurements. The outage count uses the selected target's disconnects in the event list.

Choose a delay of 1, 2, 5, 10 or 30 seconds between rounds. The chart and CSV cover the last 5 minutes, 15 minutes, hour, 6 hours or the session, up to 24 hours and 86,400 samples. Switching targets resets the chart. Stop pauses sampling. Click the graph to select a sample and use ← or → to step through the measurements. Esc clears the selection or closes the window and ends the session. A pending request can finish within its timeout.

**Traffic only** reads Windows byte counters for active hardware adapters without sending requests. The first reading establishes a baseline. No packet contents, application names or browsing history are collected. **Traffic** on a running ICMP session changes the chart and keeps the selected probes active.

Ctrl + S exports the selected range to a new CSV. Ctrl + C copies the current session's connection events, up to 1,000 entries. The event log under `%LOCALAPPDATA%\RustX\NetworkMonitor.log` records timestamps, target addresses and status changes. It starts over on the next entry after 2 MiB. Stop monitoring before clearing the log.

## Region capture and pins

To expand a one-pixel redaction or transparent cutout, press M, select the mask and drag a corner. Check the covered area before saving. Ctrl + Z restores the previous size.

**Copy and stretch.** Select the frame to keep, press Shift + X and outline a detail. Use X instead to leave a transparent hole when you move it. You can drag the result, stretch it with the side handles or press Ctrl + D to create another layer. Each copy keeps its own position and size. Hold Shift while resizing to keep the aspect ratio. Undo and redo work per edit.

Repeated copies use the same source area. The memory limit for shared source pixels is 48 MiB. If duplicating a selection would exceed the limit, use a smaller source or remove copies you no longer need.

When copies overlap, Alt + click cycles through the layers under the pointer. Arrow keys move the selected layer by one pixel, or ten with Shift. Hold an arrow to keep moving, then press Ctrl + Z once to undo the whole move.

If you crop away the source area, the corresponding pixels also disappear from its copies. Ctrl + Z restores the previous rectangular frame.

The `RectangleTransparent` shortcut starts **Live region**. Drag from any corner to include the outermost row and column. RustX waits for the selection overlay to close and reads only the selected rectangle. A configured screenshot delay starts after selection. Active monitor and crosshair preferences apply here. Use the standard frozen region mode for freehand selections, window detection and pixel inspection.

If you edit a live capture, RustX remembers the area you confirm in the editor. Cancelling leaves the previous selection in place. Repeating an annotated capture opens a fresh preview. Apply redactions again before saving or uploading.

RustX reads `QuickCapture`, `DetectWindows` and `DetectControls` from `CaptureSettings.RegionCaptureOptions`. A shortcut can override these settings. Detection uses the bounds of visible top-level windows and child controls when the screen freezes. It cannot pick individual elements drawn by a browser or a custom renderer. The snapshot is limited to 256 windows and 1,024 child controls. Drag to select any other area.

The same section supplies the following [region capture](https://getsharex.com/docs/region-capture) preferences. Missing values on a shortcut inherit the global settings.

| ShareX fields | RustX behavior |
| --- | --- |
| `ShowMagnifier`, `UseSquareMagnifier`, `MagnifierSize`, `MagnifierPixelCount` | Round or square lens, 50–500 physical pixels across. The grid uses an odd number of samples from 3 to 35 and shrinks to fit small lenses |
| `ShowInfo`, `ShowCenterCrosshair`, `ShowScreenCrosshair` | Coordinates and HEX color, a highlighted center pixel and guides on the current monitor |
| `UseCustomInfoText`, `CustomInfoText` | Pixel information below the lens. Templates accept up to 256 UTF-8 bytes. The preview shows the first six lines and shortens wide lines |
| `DimAllExceptSelection`, `BackgroundDimStrength` | Dim before drawing and adjust shading outside the rectangle from 0 to 100% |
| `ActiveMonitorMode` | Freeze only the display under the pointer when starting an interactive capture. Space is limited to that display. Saved rectangles keep their original coordinates |
| `MultiRegionMode` | Each new region joins the current screenshot. Quick capture waits for Enter. Recording, scrolling and timed captures still require a single rectangle |
| `RegionCaptureActionRightClick`, `RegionCaptureActionMiddleClick`, `RegionCaptureActionX1Click`, `RegionCaptureActionX2Click` | Right, middle, back and forward buttons in frozen region capture. Each button inherits separately. Explicit `None` disables the button |
| `MagnifierScrollAction` | Resize the lens or adjust its zoom. Ctrl switches between the two while the lens is visible. Shift + wheel still resizes pasted pictures |

Use **Settings → Region capture → Options** for defaults. Individual shortcuts can override the magnifier, coordinate readout, crosshair, active monitor and compact toolbar. Region screenshot shortcuts also offer a multi-region override.

**Toolbar.** RustX reads `ToolbarItems`, `CompactToolbar`, `UseCustomToolbarButtonSize` and `ToolbarButtonSize` from the default capture settings and individual shortcuts. A missing list inherits the default. An empty list restores the built-in order for that shortcut. Button size ranges from 16 to 96 physical pixels with a minimum of 16 logical pixels at high DPI. The compact strip shows up to ten tools. Click the ellipsis or press F5 to show all 30.

**Position.** [ShareX region settings](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.ScreenCaptureLib/RegionCaptureOptions.cs) store `ToolbarPosition` as the top center of the toolbar in physical desktop pixels. RustX accepts a pair such as `"-960, 120"` or an object with `X` and `Y`. The toolbar wraps and moves inward near screen edges. An explicit `0, 0`, a disconnected display or a position outside the captured desktop restores the default layout. Turn off **Use ShareX position** globally or for a shortcut to ignore the coordinates. Editing a file always uses the editor layout.

The first 64 entries are considered. RustX keeps the first occurrence of each supported tool, including hidden ones. It reads `Id`, `IsVisible`, `BeginGroup`, `SpacerWidth` (up to 24) and `HideSpacerLine`. Unlisted tools follow in RustX order. `RegionEllipse` and `RegionFreehand` select pixels. `Ellipse` and `Freehand` draw over them.

**Emoji.** The `Emoji` tool opens a local picker after a click or drag. Search by English name or shortcode, or paste a single emoji. Delete clears the search. Windows draws the chosen glyph using Segoe UI Emoji. Support for new characters, flags and combined sequences depends on the system font. A click places a layer up to 72 pixels across. Drawing a frame fits the layer into that area. Emoji layers share the picture budget below.

**Image layers.** The `Image` tool opens a file picker after you click a point or draw a frame. The center must be inside a selected region. Ctrl + O and Ctrl + V use the first region. Ctrl + Shift + O replaces a selected picture. RustX reads camera orientation for file layers and uses the first frame of an animation. Layers, undo history and the internal layer clipboard share a 32 MiB pixel budget. Large pictures are reduced to fit. This budget excludes temporary decoding buffers and the capture itself.

**Tool shortcuts.** Under **Options → Toolbar**, enable **ShareX tool keys** to use explicit `Hotkey` and `SecondaryHotkey` values during frozen region capture. RustX accepts A–Z with optional Shift, Tab and NumPad0–9. The first binding wins. Other keys keep their RustX actions. A hidden tool can still have a key. F6 toggles these bindings for the current capture. Typing labels, dragging, editing an existing file and live region capture keep their own controls.

**ShareX pixel format** uses your imported template or the default three-line layout. Try `$x, $y$n#$HEX $name` in ShareX for coordinates, a line break, the color code and the closest named color. RustX reads RGB channels (`$r`, `$r255`, `$r1{3}`, `$rhex`, `$rHEX` and their green and blue equivalents), `$hex`, `$HEX` and CMYK percentages (`$c100`, `$m100`, `$y100`, `$k100`). Decimal values use a period. While a redaction is rendering, unavailable colors display as a dash.

**Mouse** accepts ShareX action names or ordinals 0–8. Assign a button to cancel, remove the shape under the pointer, remove or cancel, switch between selection and annotation, or capture the full screen, current monitor, last region or current selection. The last region must fit inside the frozen desktop. A previously annotated or shaped region reopens for review so you can restore redactions. Recordings still wait for Enter. Live region, file editing, color picking and measuring keep their own button controls.

**Repeat a selection.** Last region, saved region and individual custom region shortcuts reuse the outlines and spacing of up to 256 shapes with 65,536 points in total. The bounding area can be up to 16,384 pixels per side. Invalid or oversized outlines require a new selection. ShareX rectangles and older RustX settings without outlines still use their original coordinates. For recording, save a plain rectangle.

`PinToScreen` opens a source menu. `PinToScreenFromScreen`, `PinToScreenFromClipboard` and `PinToScreenFromFile` go directly to that source. `PinToScreenCloseAll` closes every pinned image.

Ctrl + S writes a new file from the original pixels and adds it to History. Display zoom, opacity, borders and thumbnail size do not affect the saved file. Press E to edit a copy with automatic uploads disabled. Watch folders still process files saved in a monitored directory.

RustX reads `ToolsSettings.PinToScreenOptions` for the default task and shortcuts with their own tools settings. Supported options include initial scale and opacity, adjustment steps, topmost state, centered zoom, thumbnail size, placement, offset, border width and basic colors. Use opaque RGB triples or `#RRGGBB` for colors. Shadows and ShareX scaling filters are skipped.

Screen selections open at their original coordinates. File and clipboard pins use the preferred position on the current monitor and shrink to fit. Zoom is normally 20–500%. RustX limits the displayed surface to 8,192 pixels per side and about 16 megapixels. Copying a pin uses the original pixels.

## Viewer and metadata

**ImageViewer.** Select up to 1,024 files. Opening a single image also lists nearby images in the same folder, excluding hidden, system, offline and linked entries. Folder discovery checks up to 4,096 entries. Arrow keys wrap through the list. Ctrl + O opens another selection. RustX releases the previous preview on navigation. A pinned copy stays visible independently.

**Metadata.** Open the tag table directly to read headers without keeping a decoded image in memory. Filter by group, name or value. RustX reads file properties, image dimensions, color type, available EXIF fields including GPS, XMP text, common IPTC fields, ICC size and PNG text preceding the image data. Availability depends on the decoder. The table shows up to 512 rows and shortens long values. A missing row does not guarantee that the tag is absent.

**Image copies.** Preview and PNG export support images up to 16 megapixels and 16,384 pixels per side. Input files are limited to 128 MiB. RustX applies supported EXIF orientation, clears the color of fully transparent pixels and writes an 8-bit PNG from the current pixels. Animation and multi-page formats use the first frame or page. For GIF playback, use the play button to open the trimmer.

**Audio and video.** Install `ffprobe` and `ffmpeg` on PATH. The viewer reads container and stream properties and tags. MP4, MOV, M4A, MKV, WebM, MP3, FLAC and WAV support local audio/video stream copies when the container accepts the original codecs. Export drops mapped metadata, chapters, subtitles and attachments. Technical tags can be regenerated by the muxer. Stream copies do not remove information encoded inside frames or audio. The `StripMetadata` shortcut saves a copy directly using the same output types. Originals stay in place.

## Background removal

The `BackgroundRemover` shortcut opens an image in the viewer. The eraser button opens the same controls for the current file. **Color** estimates the background from the corners and removes matching pixels connected to the edges. Use the eyedropper to remove one connected patch instead. Adjust the tolerance for small color variations, then choose **Remove**. Invert keeps the background. Each pass starts from the original frame and preserves existing transparency.

For complex backgrounds, choose **ONNX** and select a trusted local segmentation model up to 512 MiB. RustX reads `SelectedDevice` and displays `SelectedModelFileName` from `ToolsSettings.BackgroundRemoverOptions`. An imported name never opens a file. There is no model download. Auto uses the default Windows ML device. CPU and GPU request a specific device. RustX releases the session after each pass.

The model must accept a single float32 RGB tensor in NCHW or NHWC order with ImageNet normalization. Dynamic spatial axes default to 1024. The first output must be a single float32 mask, with each axis up to 2048 pixels. Windows ML support for operators varies by system. Use Color if your model cannot run.

Choose **Original** to compare, or switch between light and dark backdrops to check the edges. The backdrop stays out of the file. Copy, pin and edit use the displayed version. Press Ctrl + S while viewing the cutout to save a new transparent PNG. Save before navigating away.

## Image analysis

The `AnalyzeImage` shortcut opens a file picker. In the viewer, choose the speech bubble. Enter a model name and a prompt, then choose **Review**. Check the full destination, model name and prompt. Only **Send PNG** starts a request. It sends the entire first frame, even when zoomed in. The PNG has a white background, no source metadata and a maximum side of 1280 pixels. Visible information in the picture remains visible to the provider.

RustX reads the selected provider, model, input text and applicable custom URL, reasoning effort and verbosity from `ToolsSettings.AIOptions`. For both tools, a shortcut can supply its own settings with `UseDefaultToolsSettings` set to false. ShareX API keys, automatic capture, automatic sending and automatic copying are skipped. **Save defaults** stores the form including its key in the Windows DPAPI-protected configuration. Edit the server before entering a key. Changing it clears the key field.

OpenAI uses Responses. OpenAI Legacy uses Chat Completions. Both accept a custom base URL such as `http://127.0.0.1:1234/v1`. Gemini and OpenRouter use fixed endpoints. Remote servers require HTTPS and a key. Local servers on 127.0.0.1 or ::1 can omit the key. Redirects are disabled. The request times out after 75 seconds. RustX displays plain text up to 64 KiB. Choose **Copy reply** to put it on the clipboard.

## Image effects

Enable **Settings → After capture → Preview effects after capture** to review the result before saving, copying or uploading. Use **Import .sxie** there to keep a preset for later captures. Ctrl + O in the effects panel applies a preset to just the current image. Disabled steps are skipped. An unsupported active effect or invalid size rejects the entire addition and leaves the current edits in place.

The [ShareX preset](https://getsharex.com/docs/image-effects) reader accepts a root `Config.json` inside an `.sxie` ZIP or the JSON itself. It reads up to 2 MiB of JSON, without extracting assets. Archive limits are 64 MiB and 256 entries. Effects are applied in order after the crop, masks and annotations. Undo history holds up to 32 operations. Each intermediate image is limited to 40 megapixels and 16,384 pixels per side.

| Effect | Supported settings |
| --- | --- |
| Canvas, RoundedCorners | Nonnegative absolute margins, basic colors, corner radius |
| Resize, Scale | ResizeAll, fixed or percentage dimensions. Zero on one axis preserves aspect ratio |
| Rotate, Flip | Quarter turns with Upsize, horizontal and vertical flips |
| Brightness, Contrast, Grayscale, Sepia, Inverse, Alpha | Value, alpha addition and inversion. Fully transparent pixels stay clear |
| Pixelate | Block sizes 2–256 without a border |
| DrawBackground | Basic solid colors or horizontal and vertical gradients with up to 16 stops |
| DrawText | Static labels, alignment, offsets, padding, shadow, rounded border, solid or gradient background |

RustX uses the point size with Arial or Segoe UI on Windows. Font styles, rendering and interpolation can differ from ShareX. Dynamic text macros, external image assets and custom scripts are unsupported.

`ImageEffects` and `ImageBeautifier` shortcuts open a file picker. The latter starts with a RustX frame. For `AddImageEffects`, RustX reads the selected preset from the applicable image settings. `BeautifyImage` uses the built-in frame. A shortcut can override the preview setting. RustX always shows the effects before export. It does not randomize presets. Choose **Save and upload** explicitly to send the result.

## Batch images

The following ShareX shortcuts open a file picker followed by a preview. Each shortcut works without an uploader account. RustX reads the shortcut's output folder and JPEG quality when present. Tool options apply to the current batch.

| Shortcut | Output |
| --- | --- |
| `ImageResizer` | Fit, Fill, Stretch or Inside. Width and height from 1 to 16,384 px, up to 16 megapixels |
| `ImageSplitter` | 1–32 columns and rows, up to 256 files per batch. Tile names end in row and column numbers such as `_r01_c02` |
| `ImageWatermark` | Text up to 96 characters or a logo up to 100% of the image width. RustX fits the rotated mark within the margins |
| `IconConverter` | One ICO per image with any combination of 16, 32, 48, 64, 128 and 256 px PNG entries |
| `ImageConverter` | PNG, JPEG, lossless WebP or BMP. The initial format follows the capture settings |

Choose up to 32 still images of 16 megapixels each. Animated files yield a still frame. The preview uses a reduced copy up to 760 × 540 and shows the layout before compression. Export reads the original files one at a time. JPEG and BMP use a white background. Existing files are preserved. A name collision adds a unique suffix.

A single output goes into History. For multiple outputs RustX reveals the first file in Explorer. These commands do not call the uploader. A separately enabled watch rule can still process new files in its folder.

## Capture history

On **Capture**, click the download icon beside **History** and choose ShareX's `History.json` separately. RustX streams the record list and fills free slots with the most recent local images, GIFs and MP4s. The limit is 100 entries including existing RustX captures. Paths, timestamps and web links are retained. The importer skips network shares and ignores deletion links. It does not open, move or upload media. Files must still exist at their original paths to be edited.

## Actions

The default task can copy an image, file path, folder path, OCR text or QR contents, pin the image, reveal the file and save a thumbnail. The clipboard holds one result at a time. After upload, RustX can copy the link and display a QR code. Automatic uploads always require a separate opt-in. Audio input is selected locally and is never enabled by an import.

**Per-shortcut overrides.** RustX reads the task description, local folder override, image and capture settings, after-capture and after-upload actions and destination overrides. A section marked as using defaults follows the current settings. Import all three files together so the saved uploader indices refer to the right accounts. Network paths, relative folders and path templates are skipped for local capture folders.

A shortcut can save, copy, pin, read text or scan a QR code. Copy, pin, OCR and QR results alone do not write a screenshot. A task requesting a file, upload, thumbnail or reveal uses Save. In the editor, Ctrl + S explicitly saves a file. Settings apply to the next capture. Changing the selected server's profile during capture prevents sending that capture to the changed account.

**Action menus.** `ShowQuickTaskMenu`, `ShowAfterCaptureWindow` and an upload with `ShowBeforeUploadWindow` map to **Ask each time** for screenshots. RustX waits for your choice before sending a screenshot. `SaveImageToFileWithDialog` maps to **Save as…**. Use a new name and choose PNG or WebP for transparency. `CopyFileToClipboard` places the saved file on the Windows clipboard, while `CopyFilePathToClipboard` copies the path as text. `DoOCR` uses installed Windows OCR languages.

**Shortcut names.** RustX recognizes ShareX names such as `ActiveMonitor`, `ScreenColorPicker`, `QRCodeScanRegion` and `PinToScreenFromScreen`. Shortcuts can pin a local file or a clipboard image, close all pins, compare or join images, strip metadata, compute SHA-256, convert media or open the capture history. The combiner stacks images vertically.

**Video and GIF editing.** `VideoTrimmer` and `AnimatedGifTrimmer` open the timeline with MP4 or GIF selected. GIF stepping uses individual frame delays. Video stepping uses the average frame rate and can be approximate with variable-rate footage. The silent preview is limited to 720 × 406 at 12 FPS. Cropping uses the source dimensions. Lossless GIF export copies compressed frames when the selection starts at the beginning or on an independent opaque frame. MP4 stream copy can include content before the selected start. Use the default precise export to avoid it.

`VideoThumbnailer` opens a contact sheet. RustX reads `ToolsSettings.VideoThumbnailOptions` from the default task and individual shortcuts. Supported settings are `ThumbnailCount` (1–36), `ColumnCount` (1–9), `MaxThumbnailWidth` (up to 1024 px), `Padding` and `Spacing` (0–64 px). Frames fit within 1024 × 768 and the sheet is limited to 16 megapixels. RustX saves a single PNG locally. Random sampling, captions, automatic uploads, separate frames and thumbnail-specific output paths are skipped.

**Pointer and clicks.** RustX imports `CaptureSettings.ScreenRecordShowCursor` and `ScreenRecordMouseHighlighter` for recordings. When the recording cursor preference is missing, it inherits `ShowCursor`. The `MouseHighlighter` shortcut toggles highlights independently. A manual highlight session survives recording pauses.

The importer reads `ToolsSettings.MouseHighlighterOptions` for default and per-shortcut settings. It accepts Circle and Ripple, button switches, release crosshairs, colors, radius, fade delay and duration, ripple size, intensity and duration, and cursor following. Use RGB or ARGB comma-separated values, `#RRGGBB` or `#AARRGGBB`. Import never activates the overlay. While enabled, RustX samples button state every 14 ms and keeps one mark per button near the latest press. Very short taps can be missed and distant marks can be clipped.

**Recording shortcuts.** `ScreenRecorderActiveWindow`, `ScreenRecorderGIFActiveWindow` and their `CustomRegion` counterparts show the proposed recording area for review. Press Enter to record the fixed screen rectangle. `StartScreenRecorder` and `StartScreenRecorderGIF` leave an ongoing recording running. `StopScreenRecording` only stops an active recording.

`PauseScreenRecording` toggles pause and resume. `AbortScreenRecording` pauses and opens a confirmation in RustX. Only **Delete** discards the recording. While paused you can save the completed parts. RustX joins MP4 parts without re-encoding and processes GIF frames in sequence. If joining fails, look for a `RustX-parts-` folder in the capture directory. Only a successfully saved recording can trigger an automatic upload.

**Change recording area** is a RustX shortcut. Assign it under **Settings → Shortcuts → Record**. It pauses an active take and opens a live outline. If the previous selection no longer fits the available screen, draw a new one. Enter resumes with that area and keeps the remaining time, audio input and destination. Esc leaves the previous area unchanged. The initial selection sets the output canvas. GIF width defaults to 960 pixels. Choose 640, 1280 or **Original** in Settings or for an individual shortcut. All four modes limit a frame to 2,073,600 pixels and 4,096 pixels per side. MP4 dimensions are padded to even numbers.

**Timed screenshots.** `AutoCapture` toggles a series. `StartAutoCapture` starts one and `StopAutoCapture` ends it early. RustX reads `AutoCaptureRepeatTime` (1 second to 24 hours) and `AutoCaptureRegion` from ApplicationConfig.json. Review the proposed area before starting. Clear it under **Settings → Timed capture area** if your display layout changes. The series uses the RustX frame count and saves locally.

**Clipboard shortcuts.** `ClipboardUpload` and `ClipboardUploadWithContentViewer` both open a review screen. Text and images use the clipboard contents at the time the shortcut was pressed. An image is sent as a PNG. Files and folders copied in Explorer open in the queue unless the [folder index option](#folder-index) applies. A clipboard task can have different destinations for images, files and text. The server button cycles through available profiles for the current upload. `ShortenURL` reviews a single HTTP or HTTPS URL.

**File shortcuts.** `FileUpload` opens a multi-file picker, `FolderUpload` includes subfolders and `DragDropUpload` opens the drop area. A single image dropped outside the queue still opens in the editor. `StopUploads` stops the queue after the current request. It cannot revoke a file already sent. Use **Settings → Add shortcut → App** to bind these actions.

RustX queues up to 100 files and scans at most 2,048 entries. Choose a smaller folder if either limit is reached. The queue skips network paths, offline files and links through reparse points. When walking a folder it also skips hidden, system and dot-prefixed entries, `UploadersConfig.json`, shortcuts and common key or profile formats. Review the list for other private files. RustX checks file size and timestamps again before sending.

Queue entries use the shortcut's server overrides or the configured destinations. PNG, JPEG, GIF, WebP, BMP, AVIF and TIFF use the image destination when set. TXT, MD, LOG and CSV can go to a separate text destination as UTF-8 text up to 8 MB. These rows show **Text** beside the size. Choose a file server to send original bytes. Other files use the file destination. Use [File rules](#file-rules) to change either list.

Files are sent individually. The queue does not recreate local subfolders on the server. Resolve duplicate filenames on the same profile before sending. Copy links before closing the queue. Existing capture history entries retain their returned links. For custom HTTP profiles, a successful HTTP response without a usable link is excluded from bulk retries to avoid duplicate uploads.

## Folder index

`IndexFolder` opens options for a local folder. **Review list** builds the document in memory and opens a text draft. Only an explicit upload sends the edited list to the chosen text server. Filenames can be sensitive. Check the list before sending. Save locally to keep the selected extension. TXT and HTML support a timestamp, XML can use attributes or elements, and JSON supports named fields or compact nested arrays.

The importer reads `ToolsSettings.IndexerSettings` for the default task and shortcuts with their own tools settings. Supported fields include `Output`, `SkipHiddenFolders`, `SkipHiddenFiles`, `SkipFiles`, `MaxDepthLevel`, `ShowSizeInfo`, `AddFooter`, `IndentationText` (up to 16 characters), `AddEmptyLineAfterFolders`, `DisplayPath`, `UseAttribute` and `CreateParseableJson`. `BinaryUnits` comes from application settings. HTML paths are relative to the selected root. Custom CSS files are ignored.

`UploadSettings.ClipboardUploadAutoIndexFolder` opens the same options for a single folder copied in Explorer when you invoke clipboard upload. Turn this off in Settings or for an individual clipboard shortcut to use the normal file queue.

Depth 1 lists the root's immediate children. Depth 0 follows all levels up to the safety limit of 48. The scan stops at 20,000 visited entries, a 30-second time budget or 2 MiB of output. Narrow the scope and retry if a limit is reached. System files, reparse points, offline entries and unreadable items are skipped. Size totals reflect the files included in the listing.

## File rules

Open **Settings → File rules** for the defaults. A shortcut or watched folder can have its own rules. **Use defaults** removes local overrides when you save. Ctrl + S saves the panel and Esc discards edits. Changing the global rules switches automatic folders back to review. Changing a folder's rules does the same for that folder.

**Destinations.** RustX imports `AdvancedSettings.ImageExtensions` and `TextExtensions`, including empty arrays. A shortcut with `UseDefaultAdvancedSettings` follows the global lists. Use up to 128 extensions per list, separated by spaces or commas. `svg`, `.SVG` and `*.svg` match the same suffix. The image list wins on overlap. Files with other extensions use the file server. The default queue can use the file server when the image or text server is unset. An explicit missing destination in a shortcut, a watch rule with separate routes or an imported default stays unassigned. Check each server in the queue.

An FTP account override applies to FTP destinations. A custom uploader override applies to custom destinations. For example, a single shortcut can send images to a second custom HTTP server, files to a second FTP account and text to Hastebin. Import the application, shortcut and uploader settings together so RustX can resolve each account.

**Names.** RustX reads `NameFormatPattern`, `FileUploadUseNamePattern` and `FileUploadReplaceProblematicCharacters` from `UploadSettings`. Shortcuts can inherit these with `UseDefaultUploadSettings`. The pattern is a filename without a folder or extension. The preview uses a 1920 × 1080 PNG. Screenshots and recordings use their own dimensions. Existing local files keep their names. If a generated capture name already exists, RustX adds a unique suffix.

| Pattern | Expansion |
| --- | --- |
| `%y-%mo-%d_%h-%mi-%s.%ms` | Local date and time with milliseconds. Use `%yy` for a two-digit year and `%pm` for a 12-hour clock |
| `%widthx%height` | Width and height when available. File uploads do not decode images to read dimensions |
| `%ra{10}`, `%rn{4}`, `%rx{8}`, `%rX{8}` | Random letters and digits, digits only, lowercase or uppercase hex. Each token accepts 1–64 characters |
| `%guid`, `%GUID`, `%unix`, `%%` | UUID, uppercase UUID, Unix seconds or a percent sign |

Enable **Rename files on upload** to replace the original filename in the request. The extension stays intact. The queue shows the new name after an arrow and reuses it on retries. The custom uploader's `{filename}` and the result's `$filename` use the new name. Some providers assign their own names or accept only the body. **Replace spaces and URL symbols** substitutes underscores in the outgoing name.

Use **Random names** in the queue to mask all pending names with 16 random characters and the original extension. Click again to restore the previous names. Sent files keep their links. This setting lasts for one batch. It does not remove the contents or metadata of a file.

Use a random component such as `%ra{12}` for repeated uploads. The queue rejects duplicate names on the same server. A later upload or a watched folder can overwrite an existing remote object if the server permits it.

Patterns are limited to 512 bytes and the resulting stem to 160 UTF-16 units. Window-specific patterns, window titles, process names, account information, counters, external files and custom time zones are unsupported. An invalid imported pattern counts as skipped and falls back to a random name. RustX won't insert the original filename to fill a missing token.

## Watch folders

RustX reads `WatchFolderList` from the default task and shortcut tasks, including those without a key assignment. Import the uploader configuration at the same time to resolve task destinations. Rules retain local absolute paths, `Filter` and `IncludeSubdirectories`. Import switches monitoring off, including rules that used `WatchFolderEnabled`. RustX leaves the source in place and skips `MoveFilesToScreenshotsFolder`. Use **Settings → Watch folders** to review and enable each rule.

* Add up to eight local folders. Overlapping rules cannot run together. A mask can contain `*` and `?`. Separate multiple masks with a semicolon. Names match without regard to case.
* RustX listens for new files and renames while running. There is no startup scan. Overwriting an existing file in place does not add it to the inbox. A nonempty file must be readable without a writer and have a stable size and timestamps for at least 750 ms. The wait ends after 90 seconds.
* Network shares, links, offline files, hidden and system entries, dotfiles, common partial downloads, keys, ShareX profiles and settings are excluded. Temporary names beginning with `RustX-` are also skipped. Use a dedicated folder and narrow masks to avoid sharing unrelated files. Keep watched folders separate from capture folders that already upload automatically.
* **Review** keeps new entries in memory. Moving them to the upload queue lets you check the destination for each file. Closing the queue or dismissing an entry leaves the original file untouched. There are up to 100 inbox entries. Check the source folder if a burst of changes exceeded the limit.
* **Auto-upload** requires a specific server and explicit confirmation. It sends matching new files one at a time. Incompatible files and failures remain in the inbox. Background transfers do not run interactive prompts, copy to the clipboard, open a browser or call a shortener. A successful result has a link button. Check the server before retrying an unconfirmed transfer.
* Editing a rule turns off automatic sending for that rule. Saving or removing a server profile also clears automatic folder uploads. `StopUploads` switches automatic folders to review. A request already sent can finish. Settings are saved across restarts. Inbox entries are session-only.

## Upload from URL

`UploadURL` opens a list of direct links, prefilled when the clipboard contains valid web addresses. Edit the list and click **Download**. RustX downloads files in order, discards duplicate URLs and uses the image, file and text destinations for the current shortcut. A separate **Upload** sends the reviewed files. Esc or `StopUploads` cancels the download. An error discards the entire temporary batch and leaves the list available for correction.

**Upload text.** `UploadText` opens an editable copy of clipboard text. It uses `TextDestination` and the shortcut's `CustomUploaderIndex` or `FTPIndex` override. It never interprets a pasted URL as a request to download or shorten it. You can also edit a text-only clipboard review with the pen button. The 8 MiB limit applies to UTF-8 bytes. A provider may use a lower limit.

An optional remote filename is passed to the uploader. A configured filename mask takes priority. Some paste services ignore filenames. A custom `FileUploader` using multipart or binary upload receives UTF-8 file data. A `TextUploader` uses its text expressions. Local saves follow the capture filename pattern and always use `.txt`.

**Clipboard upload · URLs** controls how clipboard upload handles a link. The default sends it as text after review. A shortcut can follow the global setting or override it. In `UploadSettings`, `ClipboardUploadURLContents` opens the downloader, `ClipboardUploadShortenURL` opens the shortener and `ClipboardUploadShareURL` opens the local link formatter. The first enabled option in this order wins. Importing a shortcut never starts a download.

RustX accepts up to 16 HTTP or HTTPS URLs without embedded credentials. Each transfer has a 120-second limit. Downloads are limited to 128 MiB per file and 256 MiB per batch. Provide a direct URL if the server responds with an HTML page, redirects to another origin or requires a browser login. RustX follows up to five redirects on the same origin. The source receives the request path and query string. The upload queue shows the origin and generates new filenames to keep signed URLs out of filenames. Extensions come from the response type or a supported URL suffix. Unknown formats use `.bin`.

## After upload

Use **Settings → After upload** to choose a default link format. Individual capture and upload shortcuts can override it. The result screen offers a preview and Ctrl + C. Escape returns to the queue or Capture page. The link icon next to **History** reopens the most recent upload in this session. Multi-file uploads keep their queue on screen. Automatic copy uses one formatted result per file once all uploads succeed. **Copy links** always gives plain URLs.

| ShareX setting | RustX behavior |
| --- | --- |
| `CopyURLToClipboard`, `ShowQRCode`, `ShowAfterUploadWindow` | Copy the formatted result, display a QR code or open the result screen for single uploads |
| `OpenURL`, `ShareURL` | Show the result screen. Opening a browser or copying text requires a click unless automatic copying is also enabled |
| `UseURLShortener`, `AutoShortenURLLength` | Shorten every URL or only those longer than a positive threshold. Both require local permission |
| `AutoCloseAfterUploadForm` | Close the result screen after manual copying |
| `ClipboardContentFormat`, `ClipboardContentFormats` | Import the task format and up to 32 named templates from the application settings |

Use `$url` for the original link, `$shorturl` for a shortened link, `$thumbnailurl` for a preview image or `$result` for the short link when available and the original otherwise. For example, `[![]($thumbnailurl)]($url)` links a thumbnail to the original image. The history importer also reads `ShortenedURL` and `ThumbnailURL`.

Templates require a link field and can include `$filename`, `$filenamenoext`, `$uploadtime` in milliseconds and `%y`, `%mo`, `%d`, `%h`, `%m`, `%s`, `%ms`. A template is limited to 2 KiB and its output to 32 KiB. Missing data falls back to a plain link. Private deletion links and local directory names are unavailable to templates. Review imported markup before publishing it.

**Automatic shortening sends complete URLs to a second server**, including any private query parameters. Check the host before enabling it. Importing profiles, editing a server or switching destinations turns the permission off. If the shortener fails, the original link remains available. Use **Send URL to shortener** to retry without resending the file.

## Editing and exporting

Choose **New** or click the pencil to edit JSON. **Export** saves a custom HTTP uploader as `.sxcu` or a storage account as a single-account JSON configuration. Credentials appear in plain text in the editor and in exported files. Choose a new name to avoid overwriting an existing file.

Assign a profile to images, files or text. In Settings, the server button beside a shortcut cycles through individual profiles and the default destination.

The profile size limit is 8 MiB. RustX exports compact JSON when indentation would push the file over this limit.

## Shared folders

RustX reads `LocalhostAccountList` and resolves the ShareX `SharedFolder` destination independently for screenshots, files and text. The indices are `LocalhostSelectedImages`, `LocalhostSelectedFiles` and `LocalhostSelectedText`. An invalid index or account leaves that route unassigned. Import the uploader file together with the application and hotkey settings to keep shortcut routes.

Open the profile in **Servers**, review both preview lines and click **Save** before writing. The preview uses a sample filename and makes no connection to the share. Transfers use the current Windows session. RustX omits account passwords, usernames and local write approval from exported folder profiles.

| Field | Behavior |
| --- | --- |
| `LocalhostRoot` | Existing absolute Windows folder, mapped drive or UNC share. Also accepts the prefixes `%USERPROFILE%`, `%Desktop%`, `%MyDocuments%` and `%MyPictures%` |
| `SubFolderPath` | Relative path created on transfer. Use `%y`, `%mo`, `%d`, `%h`, `%mi` and `%s` for local time |
| `HttpHomePath`, `RemoteProtocol`, `Port` | A file path or a host and path for HTTP or HTTPS. Port 80 uses the protocol default. An empty home path returns a file URL |
| `HttpHomePathAutoAddSubFolderPath`, `HttpHomePathNoExtension` | Include the subfolder or hide the extension in the link. A leading `@` on the home path disables subfolder inclusion. Neither option changes where the file is written |

RustX streams to a temporary file in the destination directory and keeps existing files on a name collision. Directory links, junctions, offline folders, device paths and `%host` in templates are unsupported. For watched folders, shared destinations always require review to avoid copy loops. File URLs are excluded from URL shortening. A public URL needs a web server configured separately.

## Storage accounts

Import the settings folder or backup to preserve destination types and FTP or custom uploader overrides on shortcuts. Secrets marked `$DPAPIEncrypted$` in FTP and S3 accounts are cleared. Enter the password or secret key in the editor. RustX protects its own saved configuration with Windows DPAPI.

Open **Servers → New** and choose SFTP, FTPS, FTP or Amazon S3. Changing the endpoint clears stored access credentials for the new destination. Template export omits credentials, SSH fingerprints, link parameters and the permissions for plain FTP and public S3 access. A full export can include plaintext secrets.

**FTP and FTPS** use Windows curl. Both explicit and implicit TLS are supported. Plain FTP exposes passwords and requires explicit approval after import. A ShareX FTPS account looks like this.

```json
{
  "Name": "Screenshots",
  "Protocol": "FTPS",
  "FTPSEncryption": "Explicit",
  "Host": "ftp.example.org",
  "Port": 21,
  "Username": "screens",
  "Password": "",
  "SubFolderPath": "images/%y/%mo",
  "BrowserProtocol": "https",
  "HttpHomePath": "cdn.example.org",
  "HttpHomePathAutoAddSubFolderPath": true
}
```

**SFTP** requires the SFTP-capable curl bundled with Git for Windows in its default Program Files directory. Set `Protocol` to `SFTP`, enter the SSH port and set `HostKeySHA256` to the verified SHA-256 fingerprint supplied by the server administrator. The fingerprint must be re-entered after import. Only password authentication is configured. RustX ignores paths to private keys and client certificates in imported accounts.

**S3** uses a single HTTPS PUT with [curl's AWS Signature Version 4 support](https://curl.se/docs/manpage.html#--aws-sigv4). The endpoint, bucket, region, object prefix, path style, storage class, custom domain and extension preferences come from `AmazonS3Settings`. Explicit `SetPublicACL: true` requests public read access. Check this flag before uploading. A private object's link still requires access to the bucket.

Folder and object prefixes accept `%y`, `%mo`, `%d`, `%h`, `%mi` and `%s`. Uploading a file to S3 can replace an existing object with the same name. Clipboard text gets a unique filename.

**Backblaze B2** reads `B2ApplicationKeyId`, `B2ApplicationKey`, `B2BucketName`, `B2UploadPath`, `B2UseCustomUrl` and `B2CustomUrl`. Use a key with permission to write to the selected bucket and prefix. RustX streams each file in one [Native API upload](https://www.backblaze.com/docs/cloud-storage-upload-files-with-the-native-api) with a trailing checksum. The limit is 5 GB. Reusing an object name creates a new version.

**Azure Blob Storage** reads the account name, access key, container, environment, custom domain, upload path and cache policy from the `AzureStorage` fields. Choose the public, US Government or China environment. The account must allow [Shared Key authorization](https://learn.microsoft.com/en-us/rest/api/storageservices/authorize-with-shared-key). RustX uses one [Put Blob](https://learn.microsoft.com/en-us/rest/api/storageservices/put-blob) request up to 5,000 MiB. An existing blob with the same name blocks the upload.

For both services, re-enter protected keys. A custom domain changes the returned link. Uploads still use the provider's API. Check access from the recipient's account before sharing a private object. Template export omits the keys. Full exports can include them in plain text.

## Text services

Select **Text** on a profile to make it the default for **Upload text**. These services receive the draft as text. Use template export to omit the keys and paste title.

* **[Paste2](https://paste2.org/)** publishes text through the public form. RustX starts with plain text and an empty title. You can set a syntax and a title per profile. Anyone may read the paste.
* **[uPaste](https://upaste.me/faq/api)** reads `UpasteUserKey` and `UpasteIsPublic`. Enter your own API key. Choose **Unlisted** for link access or **Private** for your account only. The v2 API applies account limits and a delay between submissions.
* **[Onetime Secret](https://docs.onetimesecret.com/en/api/)** reads `OneTimeSecretAPIUsername` and `OneTimeSecretAPIKey`. Enter both again if protected. A new profile can send anonymously. Choose automatic routing or Canada, Europe, New Zealand, the UK or the US. RustX accepts up to 10,000 characters and requests an expiry of 10 minutes, one hour or one day. Service limits may be lower.

RustX keeps the recipient link out of History, bulk copies, automatic QR display, downloads, sharing services and shorteners. Use the individual **Copy** or **QR** action. The link can remain available in the active session, including **Last upload**. Clipboard history, sync and chat previews can expose a copied link.

**[PrivateBin](https://github.com/PrivateBin/PrivateBin/wiki/Encryption-format)** uses the same link handling. RustX reads `PrivateBinSettings` from ShareX, including the HTTPS server, basic authentication, paste password, format, expiry and burn-after-reading option. Re-enter protected passwords. The server login authenticates the request. The paste password is used locally for encryption. Share the password separately.

RustX sends up to 1 MiB of UTF-8 text using the v2 format with AES-256-GCM and no compression. The key is in the URL fragment. The server receives ciphertext and metadata, including the format and requested expiry. Individual servers can set lower limits or disable options. Use a server you trust to serve the reader application. RustX does not open the link to check it, since that could consume a paste.

For **Burn after reading**, RustX uses [PrivateBin's confirmation prefix](https://github.com/PrivateBin/PrivateBin/blob/master/js/privatebin.js) `#-`. A compatible reader asks before loading the paste. When you change the server or account, enter the server password again.

* **[Pastebin](https://pastebin.com/doc_api)** reads `PastebinSettings` fields for exposure, title, user key, raw links, syntax and expiration. Supply your own developer key. Private pastes require a user key. RustX skips the account name and password. Replace protected keys before sending.
* **[Paste.ee](https://pastee.github.io/docs/)** reads `Paste_eeUserKey` and `Paste_eeEncryptPaste`. Encryption is performed by the service, which receives the original text. RustX sends the ShareX expiration field, but the public API reference does not guarantee deletion at that time.

Paste.ee links with a key after `#` on paste.ee or pastee.dev receive the same protections as PrivateBin links. Importing ShareX History keeps the local file reference and skips these sensitive links and their aliases. Check earlier clipboard and history entries separately.

## Public links

Choose **Servers → New → Public links**. A public link can give anyone who receives it access to the uploaded content. Review the endpoint, especially before enabling automatic uploads. RustX streams files from disk and sends clipboard text as a UTF-8 file. It does not test a service during import.

| ShareX destination | RustX behavior |
| --- | --- |
| [Sul](https://s-ul.eu/) | Reads `SulAPIKey`. Returns HTTPS links on s-ul.eu and its account subdomains. |
| [puush](https://puush.me/) | Reads `PuushAPIKey` for existing users. Uploads files up to 250 MiB via HTTPS. Account limits can be lower. |
| [ImageShack](https://imageshack.com/contact/api) | Reads `ImageShackSettings.Auth_token` and thumbnail dimensions. Enter your own developer key. A direct image link can be viewed by anyone who receives it even when the image is hidden from the public feed. |
| [Flickr](https://www.flickr.com/services/api/upload.api.html) | Reads `FlickrOAuthInfo` user token and secret, plus title, description, tags, safety level and content type. Supply matching app credentials. Access starts private on import. Direct image links require public visibility. |
| [Lithiio](https://lobfile.com/api-docs) | Listed as **LobFile**. Reads `LithiioSettings.UserAPIKey`. Choose a nonempty file with a valid extension up to 32 characters long. |
| [ImgFish](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/FileUploaders/ImgFish.cs) | Reads `ImgFishSettings.APIKey` and `FileIDLength` (8–32). Sends a multipart file to `https://img.fish/up`. An invalid length leaves the destination unassigned. |
| [Vgyme](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/ImageUploaders/VgymeUploader.cs) | Reads `VgymeUserKey`. Uploads images to `https://vgy.me/upload` and returns the direct image URL. |
| [Uguu](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/FileUploaders/Uguu.cs) | Defaults to `https://uguu.se/upload.php?output=text`. Accepts a plain URL or a successful JSON response with `files[0].url`. |
| [Transfersh](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/FileUploaders/Transfersh.cs) | Defaults to the ShareX endpoint `https://transfer.sh/`. A [compatible server](https://github.com/dutchcoders/transfer.sh) can enforce the optional `Max-Days` and `Max-Downloads` headers. These requests do not guarantee deletion. |

RustX restores active default and shortcut destinations. Unused factory settings do not create profiles. For ImgFish and vgy.me, an explicitly empty key selects **Anonymous**. A missing or protected key requires a new key or a manual switch to **Anonymous**. The download icon offers a template **Without key** and a **Full profile** with the key in plain text. Saving an anonymous profile removes its saved key.

Uguu and transfer.sh accept a custom HTTPS endpoint. HTTP is limited to loopback for local testing. The defaults reproduce the ShareX requests. Availability, file types, size limits and retention depend on the chosen service. RustX keeps a returned deletion URL separate from the public link.

## Self-hosted services

Import `UploadersConfig.json` with `ApplicationConfig.json` to restore the default routes. Include `HotkeysConfig.json` to keep shortcut overrides. RustX imports the factory Hastebin domain when a shortcut explicitly selects it, even with another default text destination.

Open the pencil beside a server to review its settings, or choose **Servers → New** to start with a template. Enter an HTTPS address under **Server URL**. HTTP is available on the loopback addresses 127.0.0.1 and ::1. The host and access summary below the form update locally. Press Ctrl + S to save. Review the destination before turning automatic uploads back on.

| Template | Settings and behavior |
| --- | --- |
| Nextcloud, ownCloud | Enter the installation URL, username, app password and existing folder. Nextcloud uses `remote.php/dav/files`. ShareX's `OwnCloudHost` uses `remote.php/webdav` for compatibility. RustX asks the server to reject an overwrite. |
| Seafile | Enter the site root or API URL ending in `/api2`, library ID, access token and folder. Only unencrypted libraries with a same-origin upload endpoint are supported. The server may rename a duplicate. |
| Immich | Enter the site root, `/api` or `/api/assets` URL and an API key. Upload PNG, JPEG, GIF, BMP, WebP, MP4 or WebM. The default link opens the asset in your library. Enable `Share` to create a public link. `ShowMetadata` and `AllowDownload` control that link. |
| Plik | Enter the site root and API key. Set `OneShot` for one download or `Removable` to let recipients delete the file. Set `IsSecured` and supply `Login` and `Password` for password protection. An optional `Comment` accompanies the file. |
| Chevereto | Use the upload endpoint and API key. Choose the direct image URL or viewer page with `Direct`. A thumbnail link appears in History when available. |
| Pomf | Supply the upload endpoint. Set `ResultURL` to the public base URL for servers returning relative links. |
| Hastebin | Enter the base URL without `/documents`. Set `Syntax` for clipboard text. An optional `Token` is sent as a bearer token. |

For ownCloud, Nextcloud and Seafile, **Public link** requests a shared URL. With sharing off the returned URL requires account access. New templates start with sharing off. Imported accounts keep their explicit sharing settings. `ExpireDays` sets the lifetime for new links. Zero means no requested expiration. Use **Direct link** to request a download or raw link. If sharing fails after upload, check the remote folder before retrying.

For Pomf and Chevereto, put the part before `?` in **Server URL**. Enable **Use URL parameters** and enter the rest in **Upload parameters**. Imported addresses are split for editing and joined on save. The form masks these values on screen. Parameters sent in a URL can still appear in server logs.

Pomf has separate **Result parameters** for public links. Turn on **Publish result parameters** to attach them to relative links under the result URL. Absolute links and links with their own queries keep the server's values. Anyone with the resulting link can read the attached parameters. Leave this option off for private values.

RustX reads `ImmichURL`, `ImmichAPIKey`, `ImmichAutoCreateShareableLink` and `ImmichShowMetadata`. If creating the link fails, check your Immich library before uploading again.

For `PlikSettings`, RustX reads `TTL` in days (`TTLUnit` 0), hours (1) or minutes (2). The default is 30 minutes. Unit 3 requests no expiration. Server limits still apply. RustX sends the filename, size and options first. If the server does not confirm a requested password or one-time download, RustX stops before sending the file contents.

Re-enter credentials that ShareX protected with DPAPI. A protected Seafile or Plik share password must be replaced before sharing. The Seafile library password is never imported.

**Exports.** The download icon offers two RustX JSON files. **Without credentials** omits usernames, passwords, API keys, tokens, URL queries, Plik comments and unknown fields. It keeps the profile name, server and folder paths, Seafile library ID and supported link options. Check those values for private information before sharing. A template that requires a password, token or upload query keeps that requirement. Fill in the missing fields before uploading. **Full profile** includes the credentials in plain text. Esc closes the export options without discarding the draft.

![Immich export choices](readme/host-export.png)

## Cloud accounts

RustX reads the current access token from the ShareX account. It omits refresh tokens and app secrets. If the token is marked `$DPAPIEncrypted$` or expires, open the profile in **Servers** and enter a new **Access token**. RustX has no interactive sign-in or token renewal.

The download icon offers two RustX JSON exports. **Without token** keeps the profile name, destinations and sharing options. It omits the access token, Imgur client ID and unknown fields. **Full profile** includes the access token in plain text. Neither option changes the saved profile.

![Dropbox profile with both export options](readme/cloud-export.png)

| Service | Account options | Upload limits in RustX |
| --- | --- | --- |
| Dropbox | `Folder`, `Share`, `Direct` | Single request up to 150 MB |
| Google Drive | `FolderID`, `Share`, `Direct` | Single request up to 5 MB. Larger files use a [resumable upload](https://developers.google.com/workspace/drive/api/guides/manage-uploads) in 1 MiB chunks. RustX can resume a dropped connection during the same transfer for up to 30 minutes. Closing the app ends the session |
| OneDrive | `FolderID`, `Share` | Single request up to 250 MB, view links only |
| Box | `FolderID`, `Share`, `Access` | Single request up to 50 MB. Folder 0 is the root |
| Google Cloud Storage | `Bucket`, `Domain`, `ObjectPrefix`, `Share`, extension rules | Single request, no overwrite or resume |
| Imgur | `Album`, `Direct` | Images and videos. Anonymous ShareX profiles are skipped |
| GitHub Gist | `Share`, `Direct` | UTF-8 text up to 1 MiB, github.com only |
| [YouTube](https://developers.google.com/youtube/v3/docs/videos/insert) | `Title`, `Description`, `Tags`, `CategoryID`, `Privacy`, `Short` | Video files only. One streamed request, 30-minute timeout, no resume |

YouTube imports `YouTubeOAuth2Info.Token.access_token` and `YouTubeUseShortenedLink`. Imported profiles and replacement tokens start private. Confirm **Unlisted** or **Public** in the local profile to change visibility. The upload requests no subscriber notifications. A youtu.be URL does not change who can watch.

Review `Share` before uploading. When enabled, RustX requests a shared Dropbox link, grants anyone with the link read access in Google Drive or requests an anonymous OneDrive view link. Leaving it off keeps the account's existing permissions. A sharing request can fail after the file is already uploaded. Check the folder before retrying.

Imgur links and unlisted Gists are accessible to anyone who knows the URL. For Gist, `Share: true` makes the Gist public.

**Box.** RustX reads `BoxSelectedFolder.id`, `BoxShare` and `BoxShareAccessLevel`. Sharing supports Open (0), Company (1) and Collaborators (2). When sharing is enabled, RustX requires a recognized access level. It [uploads the file](https://developer.box.com/reference/post-files-content) first, then [creates the shared link](https://developer.box.com/reference/put-files-id--add-shared-link). With sharing off, the link opens the file in Box.

**Google Cloud Storage.** RustX reads `GoogleCloudStorageBucket`, `GoogleCloudStorageDomain`, `GoogleCloudStorageObjectPrefix` and the separate image, video and text extension flags. A custom HTTPS root affects the result link only. The file and access token always go to Google. The sample link shows where `sample.png` would go, without contacting the server.

The [upload request](https://docs.cloud.google.com/storage/docs/json_api/v1/objects/insert) uses `ifGenerationMatch=0` to avoid overwriting a live object. **Public read** imports `GoogleCloudStorageSetPublicACL` and requests `publicRead`. A bucket with uniform access can reject that setting. Leaving it off preserves the bucket's access policy. Removing an extension can produce a name collision.

## Requests and responses

RustX supports HTTP GET, POST, PUT and PATCH. Files use multipart or binary bodies. Text supports multipart, URL-encoded forms, JSON, XML and query parameters. Input substitutions include `{filename}`, `{input}` and `{base64:{input}}`.

RustX evaluates expressions in the profile once. A filename, clipboard value or server response containing braces is treated as data. Put a text expression inside quotes in a JSON string. XML and JSON escaping applies to the substituted value after nested operations such as Base64.

| Expression | Result |
| --- | --- |
| `{json:$.files[0]['public.url']}` | Reads a key containing a dot |
| `{json:files[?(@.type=='full')].url}` | Reads the URL of the only file with type full |
| `{json:$..publicUrl}` | Finds a unique publicUrl at any depth within the search limits |
| `{outputbox:Receipt\|{json:message}}{json:url}` | Shows a message and then uses the returned URL |
| `{json:{json:result}\|url}` | Decodes a JSON string inside the response and returns its URL |
| `{xml:{json:xml}\|/file/@url}` | Extracts an attribute from an embedded XML document |
| `{random:a\|b}` | Picks one value |
| `{select:a\|b}` | Asks you to choose a value |
| `{inputbox:Folder\|images}` | Asks for a folder, with images as the initial value |
| `%y/%mo/%d/%h%mi%s-%ms` | Expands the local upload time to a date and time with milliseconds |

Use a backslash to escape a literal brace, pipe, dollar sign or backslash. RustX also accepts older forms such as `$prompt:title|default$`, `$select:a|b$`, `$base64:user:password$` and `$regex:1|1$`. Each expression can nest up to eight levels. An individual template allows 64 calls. The request origin is fixed. Expressions can change the path or query and the domain of a returned link.

Check the host before answering a prompt. An answer provided before upload is sent to that host. Press Esc to cancel. A prompt after the response changes how RustX formats a link. Cancelling at that point leaves the upload on the server. Each prompt times out after five minutes. RustX does not save answers as profile defaults.

For an API returning `{"files":[{"id":123}]}`, set the URL template to `https://example.org/i/{json:files[0].id}`. RustX also accepts `$json:data.url$`, the whole response, `{header:location}` and `{responseurl}`. Regex templates can use a numbered or named group, for example `{regex:src=(\S+)|1}`. Older RegexList references such as `$1,1$` are supported. Rust regex syntax excludes lookaround and backreferences.

For XML, use `{xml:/files/file[1]/url}` or `$xml:/files/file/@url$`. Paths support child elements, a leading `//`, one-based positions, attributes and a final `text()`. DTDs and general XPath expressions are unsupported.

Set `ThumbnailURL` and `DeletionURL` to separate link templates. After a new file upload, the image and key icons in History copy those links. RustX never follows deletion links.

Use the play icon in the profile editor to try response templates locally. Paste a response body up to 1 MiB, or include an HTTP status line and headers. The tester uses `sample.png`, the text `sample` and the server origin for `{responseurl}`. It tests the response only and cannot answer interactive prompts. For HTTP failures or a missing main URL, RustX tries `ErrorMessage`, for example `{json:error.message}`. Keep private fields out of that template.

**URL substitutions.** In `RequestURL` and returned link templates, RustX percent-encodes the UTF-8 bytes of `{input}` and `{filename}` except letters A–Z, a–z, digits and `-._~`. For example, an ampersand in a filename becomes `%26`. Separate query parameters and form fields use their own encoding once.

**JSON paths.** The tester and uploader accept keys, array indices, wildcards, recursive key lookup and a single filter condition. Test for a field with `[?(@.url)]`, compare a scalar with `==` or `!=`, or compare numbers with `<`, `<=`, `>` or `>=`. The path must yield exactly one string, number or boolean. Search limits are 64 steps, 4,096 intermediate results per step and 100,000 visits per path. Slices, compound predicates, regular expressions in filters and HTTP DELETE are unsupported.

**Output dialogs.** Use `{outputbox:text}` or `{outputbox:title|text}` in an interactive profile. The message is plain text. Continue inserts an empty string, so include a separate link expression when formatting a URL. Each argument can contain up to 64 KiB. No response text is executed. The offline tester and unattended jobs cannot answer dialogs.

## URL sharing

RustX reads the default and per-shortcut [ShareX sharing service](https://github.com/ShareX/ShareX/tree/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/SharingServices). Choose **Share URL** on the result screen to change the destination for one link. This also works for an existing URL via **Tools → Format clipboard URL**. Choose **None** to clear the preset or **Default** on a shortcut to follow the global setting.

Facebook, Reddit, Pinterest, Tumblr, LinkedIn and VK open a browser page. Google Lens and Bing Visual Search expect a publicly reachable image URL. Email opens an unaddressed draft in the default mail app. RustX does not import SMTP settings or send mail. Check the displayed destination before opening it. The entire URL, including query parameters and fragments, goes to the selected app or site.

**[Pushbullet](https://docs.pushbullet.com/)** reads `PushbulletSettings.UserAPIKey` and the selected device key from `DeviceList`. A missing or invalid device ID requires manual entry. RustX targets one device and supports links, notes up to 32 KiB and files. A successful push returns a link to the push history. Template export omits the token and device ID. Protected tokens require re-entry.

In **Servers → New → Share URL**, replace the endpoint with your webhook. The default JSON body is `{"url":"{input}"}`. Choose **Share URL** on the saved profile and enable **Show upload result**. Select the original, thumbnail or shortened link, check the displayed server and click **Send URL**. The server receives the entire URL. A successful response may be empty.

RustX reads [custom sharing services](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/SharingServices/CustomURLSharingService.cs) with `DestinationType` flag `URLSharingService` (16). It resolves `URLSharingServiceDestination`, `CustomURLSharingServiceSelected` and shortcut overrides separately from URL shortening. An imported `ShareURL` action opens the result for review. It never submits the link automatically.

Custom HTTP profiles also accept [numeric method and body values](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.UploadersLib/Enums.cs). Methods 0–3 select GET, POST, PUT or PATCH. Body values 0–5 select no body, multipart, form URL encoding, JSON, XML or binary. Export preserves the original values.

## URL shortener profiles

The importer reads `URLShortenerDestination` from default and per-shortcut settings. For `CustomURLShortener` it resolves `CustomURLShortenerSelected` or a shortcut's custom uploader override. A missing explicit destination cannot silently send links to the default service. Auto-shortening only runs when the shortcut uses the same profile that you approved in Settings.

| ShareX destination | Imported settings |
| --- | --- |
| `YOURLS` | Full API URL and signature or username and password |
| `Kutt` | Server base URL, API key, domain, reuse flag and optional link password |
| `Polr` | API endpoint, key, v1 switch and secret link flag for v2 |
| `BITLY` | Access token and domain. Refresh tokens and app secrets are omitted |
| `ISGD`, `VGD`, `TINYURL` | HTTPS service endpoints, no account required |
| [Zero Width Shortener](https://zws.im/api-docs) | `ZeroWidthShortenerURL` and optional `ZeroWidthShortenerToken`. Up to 500 characters. Some apps strip invisible characters, so test the copied link before using it. |

Use HTTPS for hosted shorteners. HTTP is accepted for local loopback testing. Re-enter protected credentials in the profile editor. An imported Kutt password marked as protected blocks requests until replaced. Polr sends its API key and long URL in the query string, which may appear in server logs. Built-in shortener profiles export as RustX JSON.

For a custom shortener, set `DestinationType` to `URLShortener`. Place `{input}` in a parameter or body field. In **Servers**, select **Links** and click **Shorten clipboard URL**. Check the URL and confirm with **Shorten**. See [After upload](#after-upload) for automatic shortening.

Import profiles from trusted sources only. Check the server address and prefer HTTPS. RustX does not follow upload redirects. Import and validation do not send a request.

## After-capture and after-upload flags

RustX reads action names and numeric flags in `AfterCaptureJob` and `AfterUploadJob`. For integer values and decimal strings it uses the source file's `ApplicationVersion` or `Version` from 14.0 through 22.5. For example, the clipboard bit moved between [22.1](https://github.com/ShareX/ShareX/blob/v22.1.0/ShareX/Enums.cs) and [22.2](https://github.com/ShareX/ShareX/blob/v22.2.0/ShareX/Enums.cs). If the version or bits are unknown, RustX asks what to do with the capture or skips the affected after-upload actions.

Combining `PinToScreen` with `CopyImageToClipboard` without a file action selects **Pin and copy**. Both outputs use the same rendered pixels, including transparent edges.

Combining `ShowBeforeUploadWindow` with `UploadImageToHost` selects **Ask each time**. When automatic upload is enabled, RustX opens the queue for review before sending a finished GIF or MP4. Both formats use the file destination. If the queue is busy, the new recording stays local.

## Limits

Other built-in providers, arbitrary ShareX functions and external programs are not imported. Imported settings never execute commands. The skipped count refers to individual entries, not every unsupported JSON property.

MP4 capture supports 1–60 FPS and GIF supports 1–30 FPS. Imported fixed recording times are limited to 1–3600 seconds.

### Window recording

The two RustX **follow window** shortcuts use the foreground window's client area through [gdigrab with an HWND input](https://ffmpeg.org/doxygen/7.0/gdigrab_8c_source.html). Use FFmpeg 7.0 or later. These shortcuts have no desktop fallback. Existing ShareX active-window shortcuts keep their fixed recording rectangle.

Moving the window keeps the recording going. Hiding, minimizing, resizing or closing it stops an active take. Resuming checks the original window and size again. You can still save completed parts. Area changes and click highlights are unavailable in this mode. Check a short sample first. GPU-rendered content can be blank and [layered overlays](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-bitblt) may appear in the video.

If RustX loses the selected window, it saves any usable frames locally in a `RustX-partial-` file. Automatic uploads and folder rules skip the partial recording. Check it in History before choosing to send it.

**Recording delay.** RustX reads `ScreenRecordStartDelayEnabled` and `ScreenRecordStartDelay` in [ShareX capture settings](https://github.com/ShareX/ShareX/blob/master/ShareX/TaskSettings.cs). An enabled delay defaults to 3 seconds when the duration is missing. RustX keeps fractional seconds to the nearest millisecond and limits the delay to 60 seconds. A recording shortcut skips `ScreenshotDelay`. Only the initial start has a countdown. Esc, the recording toggle, Stop or Abort cancels it before FFmpeg opens an input.

## GIF palettes

Open **Settings → Recording** or edit a GIF shortcut under **Settings → Shortcuts**. **Default** follows the current global value for that field. RustX imports [ShareX FFmpeg options](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.ScreenCaptureLib/ScreenRecording/FFmpegOptions.cs) even when the selected video codec is unavailable. Profiles with `UseCustomCommands` enabled skip these settings.

| RustX | `GIFStatsMode` | Color selection |
| --- | --- | --- |
| Fast | RustX default | Fixed palette during recording. Dithering controls are hidden. |
| Full | `full` or 0 | One palette from all frames, including resumed takes |
| Changes | `diff` or 1 | Prioritize changing pixels and include the final scene, even after a cut |
| Per frame | `single` or 2 | A fresh palette for every frame. Colors may flicker. |

`GIFDither` accepts [names or indices](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.ScreenCaptureLib/Enums.cs) from 0 to 8 in this order — `none`, `bayer`, `heckbert`, `floyd_steinberg`, `sierra2`, `sierra2_4a` (Sierra Lite, the default), `sierra3`, `burkes`, `atkinson`. Bayer uses `GIFBayerScale` from 0 to 5, default 2. Higher values make the pattern less visible and can make banding more visible. See [FFmpeg paletteuse](https://ffmpeg.org/ffmpeg-filters.html#paletteuse).

**Temporary files.** Full, Changes and Per frame record lossless FFV1 segments inside a `RustX-parts-*` subfolder of your capture folder. Allow space for both the segments and the final GIF. RustX excludes the subfolder from its watched uploads. A separate sync client may still copy it. Saving or discarding removes the segments. After a failure, check the reported folder for recoverable MKV files.

**Memory and quality.** RustX groups similar colors into 64 levels per channel when building the histogram, then applies the palette to the original frames. Full and Changes read the segments twice to avoid queuing the whole video in RAM. Per frame processes one frame and its palette together. Colors can differ slightly from ShareX. These settings apply to screen recording. The pixel editor and clip converter use their own GIF encoders.

## MP4 encoders

Open **Settings → Recording** for defaults or **Settings → Shortcuts → Record** for one shortcut. RustX reads [FFmpegOptions](https://github.com/ShareX/ShareX/blob/706503d26ebbbfc9d3b5a1130693c9c2733eaad5/ShareX.ScreenCaptureLib/ScreenRecording/FFmpegOptions.cs) from the applicable capture settings. Missing fields inherit the global value. An explicit `VideoCodec` selects both the video format and the encoder. Switching encoders preserves the other engines' settings.

| Encoder | H.264 / H.265 names and numeric values | Imported options |
| --- | --- | --- |
| CPU | `libx264` (0), `libx265` (1) | `x264_Preset` by name or index 0–9, `x264_CRF` (0–51), `x264_Use_Bitrate`, `x264_Bitrate` |
| NVIDIA | `h264_nvenc` (5), `hevc_nvenc` (6) | `NVENC_Preset` (P1–P7), `NVENC_Tune` (HQ, LL, ULL or lossless), `NVENC_Bitrate` |
| AMD | `h264_amf` (7), `hevc_amf` (8) | `AMF_Usage`, `AMF_Quality`, `AMF_Bitrate` |
| Intel | `h264_qsv` (9), `hevc_qsv` (10) | `QSV_Preset` (veryfast through veryslow), `QSV_Bitrate` |

Presets accept names and zero-based indices. [ShareX 14–15](https://github.com/ShareX/ShareX/blob/v15.0.0/ShareX.ScreenCaptureLib/Enums.cs) used older NVENC presets. RustX approximates those names with current speed and tuning options. For example, `llhp` becomes P2 with low latency. Numeric NVENC presets use the [ShareX 16+ order](https://github.com/ShareX/ShareX/blob/v16.0.0/ShareX.ScreenCaptureLib/Enums.cs) unless the document declares version 14 or 15.

Video targets are limited to 100–100,000 kbps. `AAC_Bitrate` accepts 32–320 kbps. Choose an audio input locally to record sound. Other video codecs and custom-command profiles skip these overrides. RustX ignores imported FFmpeg paths, commands and audio device names. GIF capture uses its own settings.

An explicit `FFmpegOptions.AudioSource` imports as **Off**. A named input counts as skipped. Re-select the local DirectShow device in the MP4 shortcut settings or choose **Default** to use the global audio input.

**Test encoder** sends four 320 × 240 test frames to [FFmpeg](https://ffmpeg.org/ffmpeg-codecs.html) and discards the output. It does not open capture devices, save a video or test real-time performance at your chosen resolution. Hardware encoding requires compatible hardware, a driver and an FFmpeg build with the encoder enabled. A failed test leaves your settings unchanged.
