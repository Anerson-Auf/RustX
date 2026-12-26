# ShareX compatibility

Choose **Servers → From ShareX** to read the ShareX folder in Windows Documents. Choose **Import file** for a single profile, settings file or backup. RustX leaves the original files unchanged.

| Input | Imported data |
| --- | --- |
| `.sxcu` | [Custom uploader](https://getsharex.com/docs/custom-uploader), including endpoint, headers, arguments and response template |
| `UploadersConfig.json` | Custom uploader list and separate destination indices for images, files and text |
| `ApplicationConfig.json` | PNG, JPEG, BMP or WebP format, JPEG quality, cursor, capture delay, local output folder, supported after-capture and clipboard actions |
| `HotkeysConfig.json` | Supported capture, region, display, window and recording shortcuts. Import uploader settings in the same batch to preserve overrides |
| `.sxb`, `.zip` | The three JSON files above, read directly from the archive |

Identical profiles are merged. Empty endpoints are skipped without shifting later destination indices. An unnamed profile displays the server origin without its path or query. Automatic uploads turn off after importing, editing or switching destinations. Review each destination before turning them on again.

A single `.sxcu` must contain a valid uploader. RustX preserves extra fields such as `Hotkeys` inside the profile without applying them to the app. In a backup, an invalid destination index leaves that destination unassigned. Shortcuts pointing to a skipped uploader are skipped too.

## Actions

The default task can copy an image, file path, folder path, OCR text or QR contents, pin the image, reveal the file and save a thumbnail. The clipboard holds one result at a time. After upload, RustX can copy the link and display a QR code. Automatic uploads always require a separate opt-in. Audio input is selected locally and is never enabled by an import.

## Editing and exporting

Choose **New** or click the pencil to edit JSON. **Export .sxcu** saves the current profile, including unknown fields, to a new file. Credentials appear in plain text in both the editor and exported files. Choose a new name to avoid overwriting an existing file.

Assign a profile to images, files or text. In Settings, the server button beside a shortcut cycles through individual profiles and the default destination.

The profile size limit is 8 MiB. RustX exports compact JSON when indentation would push the file over this limit.

## Requests and responses

RustX supports HTTP GET, POST, PUT and PATCH. Files use multipart or binary bodies. Text supports multipart, URL-encoded forms, JSON and query parameters. Input substitutions include `{filename}` and `{input}`.

For an API returning `{"files":[{"id":123}]}`, set the URL template to `https://example.org/i/{json:files[0].id}`. RustX also accepts `$json:data.url$`, the whole response, `{header:location}` and `{responseurl}`. Regex templates can use a numbered or named group, for example `{regex:src=(\S+)|1}`. Older RegexList references such as `$1,1$` are supported. Rust regex syntax excludes lookaround and backreferences.

Import profiles from trusted sources only. Check the server address and prefer HTTPS. RustX does not follow upload redirects. Import and validation do not send a request.

## Limits

Built-in ShareX providers, FTP/SFTP, S3, OAuth, XML, arbitrary ShareX functions, external programs and ShareX history are not imported. Imported settings never execute commands. The skipped count refers to individual entries, not every unsupported JSON property.
