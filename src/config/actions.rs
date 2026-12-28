use serde_json::Value;

type Version = (u8, u8);

// ShareX/Enums.cs inserts flags in the middle of AfterCaptureTasks. Keep the
// introduction version next to each name, including unimplemented actions,
// so a newer bit position never selects an unrelated command in an old file.
const CAPTURE: &[(Version, &str)] = &[
    ((14, 0), "ShowQuickTaskMenu"),
    ((14, 0), "ShowAfterCaptureWindow"),
    ((16, 0), "BeautifyImage"),
    ((14, 0), "AddImageEffects"),
    ((14, 0), "AnnotateImage"),
    ((22, 2), "OpenInPhotoEditor"),
    ((14, 0), "CopyImageToClipboard"),
    ((15, 0), "PinToScreen"),
    ((14, 0), "SendImageToPrinter"),
    ((14, 0), "SaveImageToFile"),
    ((14, 0), "SaveImageToFileWithDialog"),
    ((14, 0), "SaveThumbnailImageToFile"),
    ((14, 0), "PerformActions"),
    ((14, 0), "CopyFileToClipboard"),
    ((14, 0), "CopyFilePathToClipboard"),
    ((20, 0), "CopyFolderPathToClipboard"),
    ((14, 0), "ShowInExplorer"),
    ((19, 0), "AnalyzeImage"),
    ((14, 0), "ScanQRCode"),
    ((14, 0), "DoOCR"),
    ((14, 0), "ShowBeforeUploadWindow"),
    ((14, 0), "UploadImageToHost"),
    ((14, 0), "DeleteFile"),
];
const UPLOAD: &[(Version, &str)] = &[
    ((14, 0), "ShowAfterUploadWindow"),
    ((14, 0), "UseURLShortener"),
    ((14, 0), "ShareURL"),
    ((14, 0), "CopyURLToClipboard"),
    ((14, 0), "OpenURL"),
    ((14, 0), "ShowQRCode"),
];

fn version(doc: &Value) -> Option<Version> {
    let source = doc["ApplicationVersion"]
        .as_str()
        .or_else(|| doc["Version"].as_str())?;
    let mut parts = source.trim().trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    ((14, 0)..=(22, 5))
        .contains(&(major, minor))
        .then_some((major, minor))
}

fn decode(mut mask: u64, version: Version, flags: &[(Version, &str)]) -> Option<String> {
    let mut names = Vec::new();
    for &(introduced, name) in flags {
        if introduced <= version {
            if mask & 1 != 0 {
                names.push(name);
            }
            mask >>= 1;
        }
    }
    (mask == 0).then(|| names.join(", "))
}

fn normalize_task(task: &mut Value, global: bool, version: Option<Version>, skipped: &mut usize) {
    for (field, inherit, flags, fallback) in [
        (
            "AfterCaptureJob",
            "UseDefaultAfterCaptureJob",
            CAPTURE,
            "ShowAfterCaptureWindow",
        ),
        ("AfterUploadJob", "UseDefaultAfterUploadJob", UPLOAD, "None"),
    ] {
        if !global && task[inherit] != false {
            continue;
        }
        let Some(value) = task.get_mut(field) else {
            continue;
        };
        let number = match value {
            Value::Number(n) => n.as_u64(),
            Value::String(s)
                if !s.trim().is_empty() && s.trim().bytes().all(|n| n.is_ascii_digit()) =>
            {
                s.trim().parse().ok()
            }
            _ => continue,
        };
        // Do not guess the meaning of an unknown mask or inherit automatic
        // actions from the default task when an override cannot be decoded.
        let names = version
            .and_then(|v| decode(number?, v, flags))
            .unwrap_or_else(|| {
                *skipped += 1;
                fallback.into()
            });
        *value = Value::String(names);
    }
}

pub(super) fn normalize(doc: &mut Value, skipped: &mut usize) {
    if doc.get("RequestURL").is_some() || doc.get("RustXService").is_some() {
        return;
    }
    let version = version(doc);
    if let Some(task) = doc.get_mut("DefaultTaskSettings") {
        normalize_task(task, true, version, skipped);
    }
    if let Some(keys) = doc.get_mut("Hotkeys").and_then(Value::as_array_mut) {
        for item in keys {
            if let Some(task) = item.get_mut("TaskSettings") {
                normalize_task(task, false, version, skipped);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, workflow::Output};
    use serde_json::json;

    #[test]
    fn versioned_positions_keep_clipboard_and_upload_flags_separate() {
        for (ver, copy, upload) in [
            ((14, 1), 4, 16),
            ((15, 0), 4, 17),
            ((16, 1), 5, 18),
            ((18, 0), 5, 18),
            ((19, 0), 5, 19),
            ((20, 2), 5, 20),
            ((22, 1), 5, 20),
            ((22, 2), 6, 21),
            ((22, 5), 6, 21),
        ] {
            assert_eq!(
                decode(1 << copy, ver, CAPTURE).as_deref(),
                Some("CopyImageToClipboard")
            );
            assert_eq!(
                decode(1 << upload, ver, CAPTURE).as_deref(),
                Some("UploadImageToHost")
            );
            assert_eq!(
                decode(1 << (upload - 2), ver, CAPTURE).as_deref(),
                Some("DoOCR")
            );
        }
    }

    #[test]
    fn task_flags_follow_each_files_version_and_inheritance() {
        let defaults = json!({"Version":"v22.1.0", "DefaultTaskSettings":{
            "AfterCaptureJob":32, "AfterUploadJob":40
        }});
        let keys = json!({"ApplicationVersion":"22.5.0","Hotkeys":[
            {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{
                "Job":"RectangleRegion","UseDefaultAfterCaptureJob":false, "AfterCaptureJob":"192",
                "UseDefaultAfterUploadJob":false, "AfterUploadJob":2
            }},
            {"HotkeyInfo":{"Hotkey":"F7"},"TaskSettings":{
                "Job":"ActiveMonitor","AfterCaptureJob":128, "AfterUploadJob":0
            }}
        ]});
        let (cfg, _) = Config::default().merge(vec![keys, defaults]).unwrap();
        let own = cfg.snapshot(Some(&cfg.keys[0]));
        assert!(own.output == Output::PinAndCopy && !own.auto);
        assert!(own.after.shorten == Some(true) && !own.copy_url && !own.tasks.link_qr);
        let inherited = cfg.snapshot(Some(&cfg.keys[1]));
        assert!(inherited.output == Output::Copy && inherited.copy_url && inherited.tasks.link_qr);
    }

    #[test]
    fn unknown_versions_and_bits_require_review_and_disable_link_actions() {
        for (version, capture, upload) in [
            (Value::Null, 192, 8),
            (json!("23.0.0"), 192, 8),
            (json!("22.5.0"), u32::MAX, 128),
        ] {
            let mut doc = json!({"Version":version,"DefaultTaskSettings":{
                "AfterCaptureJob":capture, "AfterUploadJob":upload
            }});
            let mut skipped = 0;
            normalize(&mut doc, &mut skipped);
            assert_eq!(skipped, 2);
            let task = &doc["DefaultTaskSettings"];
            assert_eq!(task["AfterCaptureJob"], "ShowAfterCaptureWindow");
            assert_eq!(task["AfterUploadJob"], "None");
        }
    }
}
