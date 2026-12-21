//! One-tap crash-report export: zips the diagnostics and crash evidence the
//! engine already records (`performance/last-rust-panic.txt`,
//! `android-exits.json`, the diagnostic sessions, native exit traces) into
//! `Android/data/<pkg>/files/crash-reports/`, where any file manager can
//! reach it. Runs automatically at launcher start when a crash marker is
//! newer than the last export, so the Infinix-class failures can simply be
//! handed over after relaunching the app once.

use crate::platform::with_context;
use std::io::Write;
use std::path::{Path, PathBuf};

const CANDIDATES: &[&str] = &[
    "performance/last-rust-panic.txt",
    "performance/android-exits.json",
    "performance/previous-session.json",
    "performance/current-session.json",
    "android-error.txt",
];

/// Is there crash evidence newer than the newest exported bundle?
pub fn pending(home: &Path) -> bool {
    let performance = home.join("performance");
    let newest_marker = ["last-rust-panic.txt", "android-exits.json"]
        .iter()
        .filter_map(|name| fs_stamp(&performance.join(name)))
        .max();
    let Some(newest) = newest_marker else {
        return false; // nothing to export
    };
    let exports = home
        .join("crash-reports")
        .read_dir()
        .map(|entries| entries.flatten().filter_map(|e| fs_stamp(&e.path())).max())
        .unwrap_or(None);
    match exports {
        Some(last) => newest > last,
        None => true,
    }
}

fn fs_stamp(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Collects, zips and exports the crash evidence. Returns the exported zip's
/// path for the status line. Silent no-op when there is nothing new.
pub fn export(home: &Path) -> Option<String> {
    if !pending(home) {
        return None;
    }
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut push = |relative: &str, path: &Path| {
        if let Ok(bytes) = std::fs::read(path)
            && !bytes.is_empty()
        {
            entries.push((relative.to_string(), bytes));
        }
    };
    for name in CANDIDATES {
        push(name, &home.join(name));
    }
    if let Ok(traces) = std::fs::read_dir(home.join("performance")) {
        for entry in traces.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("exit-") && name.ends_with(".trace")
                && let Ok(bytes) = std::fs::read(entry.path())
                && !bytes.is_empty()
            {
                entries.push((format!("performance/{name}"), bytes));
            }
        }
    }
    if entries.is_empty() {
        return None;
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let stamp = timestamp_file_name();
    let bundle_name = format!("crash-{stamp}.zip");
    let mut zip_bytes = Vec::new();
    {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in &entries {
            archive
                .start_file(name.as_str(), options)
                .and_then(|_| archive.write_all(bytes))
                .ok()?;
        }
        archive.finish().ok()?;
    }

    // Destination: the app's external files dir (file-manager visible on
    // this Android version), plus a copy of the same bytes.
    let mut destination = None;
    with_context(|env, activity| {
        let dir = env
            .call_method(
                activity,
                "getExternalFilesDir",
                "(Ljava/lang/String;)Ljava/io/File;",
                &[jni::objects::JValue::Object(&jni::objects::JObject::null())],
            )?
            .l()?;
        if dir.is_null() {
            return Err(jni::errors::Error::NullDeref);
        }
        let path = env
            .call_method(&dir, "getAbsolutePath", "()Ljava/lang/String;", &[])?
            .l()?;
        let text = env
            .get_string(&jni::objects::JString::from(path))?
            .to_string_lossy()
            .into_owned();
        destination = Some(text);
        Ok(())
    })?;
    let destination = destination?;

    let reports_dir = Path::new(&destination).join("crash-reports");
    std::fs::create_dir_all(&reports_dir).ok()?;
    let bundle = reports_dir.join(&bundle_name);
    std::fs::write(&bundle, &zip_bytes).ok()?;
    // Mirror into the app's private dir too, so the file survives external
    // storage cleanup and is trivially reachable from the next session.
    let mirror = home.join("crash-reports").join(&bundle_name);
    let _ = std::fs::create_dir_all(mirror.parent()?);
    std::fs::write(&mirror, &zip_bytes).ok()?;
    Some(bundle.display().to_string())
}

fn timestamp_file_name() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}", now.as_secs())
}

/// Exports once at launcher start (auto, silent) and returns the status line.
pub fn auto_export(home: &Path) -> Option<String> {
    export(home)
}
