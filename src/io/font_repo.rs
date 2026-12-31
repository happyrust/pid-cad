// Local SHX resolution and optional, user-initiated downloads.

use std::path::{Path, PathBuf};

use document::Document;

#[cfg(not(target_arch = "wasm32"))]
const MAX_FONT_BYTES: u64 = 16 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
static FONTS_FOLDER: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// A folder chosen in Options to hold the fonts instead of the default one,
/// such as a share on the office network.
#[cfg(not(target_arch = "wasm32"))]
pub fn fonts_folder() -> Option<PathBuf> {
    FONTS_FOLDER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_fonts_folder(folder: Option<PathBuf>) {
    *FONTS_FOLDER.write().unwrap_or_else(|e| e.into_inner()) = folder;
    forget_font_paths();
}

#[cfg(not(target_arch = "wasm32"))]
static SUPPORT_FOLDER: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// A folder of the user's own support files — hatch patterns, linetypes,
/// fonts and shape files — searched beside the built-in locations, so one
/// folder (on a flash drive, say) carries them from machine to machine.
#[cfg(not(target_arch = "wasm32"))]
pub fn support_folder() -> Option<PathBuf> {
    SUPPORT_FOLDER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[cfg(target_arch = "wasm32")]
pub fn support_folder() -> Option<PathBuf> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_support_folder(folder: Option<PathBuf>) {
    *SUPPORT_FOLDER.write().unwrap_or_else(|e| e.into_inner()) = folder;
    forget_font_paths();
}

/// Local store for fonts downloaded from the community repository. Text
/// resolution searches here after the drawing folder.
#[cfg(not(target_arch = "wasm32"))]
pub fn fonts_dir() -> Option<PathBuf> {
    fonts_folder().or_else(|| crate::config::config_dir().map(|dir| dir.join("fonts")))
}

/// Web builds have no filesystem to cache fonts into.
#[cfg(target_arch = "wasm32")]
pub fn fonts_dir() -> Option<PathBuf> {
    None
}

/// A server explicitly supplied by the user. No implicit public fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontSource(String);

/// Stable key for comparing bare font names without path or case differences.
pub fn font_key(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase()
}

impl FontSource {
    pub fn from_url(url: &str) -> Option<Self> {
        let base = url.trim().trim_end_matches('/');
        let server = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))?;
        let host = server.split('/').next()?;
        if host.is_empty()
            || host.contains('@')
            || base.contains(['?', '#'])
            || base.contains(char::is_whitespace)
        {
            return None;
        }
        Some(Self(base.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Referenced-but-unresolvable `.shx` font files across the document's text
/// styles. Names are deduplicated case-insensitively and reduced to the bare
/// file name (`C:\Fonts\VNArial.shx` → `VNArial.shx`).
pub fn missing_shx_fonts(doc: &Document) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    let base = doc
        .source_path
        .as_deref()
        .map(Path::new)
        .and_then(|p| p.parent());
    for style in doc.text_styles.iter() {
        // The primary font and the big font (Asian double-byte glyphs) are
        // both plain .shx files the style depends on.
        for file in [style.font_file.trim(), style.big_font_file.trim()] {
            if !shx_file_missing(file, base) {
                continue;
            }
            let name = file.rsplit(['/', '\\']).next().unwrap_or(file).to_string();
            if !missing.iter().any(|m| m.eq_ignore_ascii_case(&name)) {
                missing.push(name);
            }
        }
    }
    missing.sort_by_key(|name| name.to_ascii_lowercase());
    missing
}

/// Whether `file` is an `.shx` font that draws with an unrelated stand-in:
/// not bundled, not beside the drawing (`base`), not in the font folders. A
/// font with a built-in stroke equivalent (romans, simplex, txt...) already
/// draws as it should.
pub fn shx_file_missing(file: &str, base: Option<&Path>) -> bool {
    let file = file.trim();
    !(file.is_empty()
        || !file.to_ascii_lowercase().ends_with(".shx")
        || crate::io::linetypes::is_bundled_shape_file(file)
        || crate::scene::text::lff::is_builtin(file)
        || crate::io::linetypes::find_shape_file(file, base).is_some())
}

/// The `.shx` files in the downloaded-fonts folder and the support folder,
/// by file name, sorted and de-duplicated case-insensitively.
pub fn folder_shx_fonts() -> Vec<String> {
    let mut files: Vec<String> = fonts_dir()
        .into_iter()
        .chain(support_folder())
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.to_ascii_lowercase().ends_with(".shx"))
        .collect();
    files.sort_by_key(|name| name.to_ascii_lowercase());
    files.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    files
}

/// A font file previously downloaded into the local fonts directory, matched
/// case-insensitively by file name.
pub fn local_font_file(name: &str) -> Option<PathBuf> {
    #[cfg(test)]
    FOLDER_SEARCHES.with(|count| count.set(count.get() + 1));
    let file = name.rsplit(['/', '\\']).next()?;
    let lower = file.to_ascii_lowercase();
    fonts_dir()
        .into_iter()
        .chain(support_folder())
        .find_map(|dir| {
            let direct = dir.join(file);
            if direct.is_file() {
                return Some(direct);
            }
            std::fs::read_dir(&dir)
                .ok()?
                .filter_map(|entry| entry.ok())
                .find(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase() == lower)
                .map(|entry| entry.path())
        })
}

/// AutoCAD-style transmittal font folders visible to a drawing at `base`.
/// Drawing-local `Fonts/` wins, followed by ancestor `Fonts/` folders up to the
/// package root. This covers flat `xref/` and arbitrary preserved hierarchies;
/// no ancestor's ordinary files are searched, only its `Fonts` directory.
pub(crate) fn packaged_font_dirs(base: Option<&Path>) -> Vec<PathBuf> {
    base.into_iter()
        .flat_map(Path::ancestors)
        .map(|dir| dir.join("Fonts"))
        .collect()
}

/// How long a font file lookup is remembered.
const FONT_PATH_MEMORY: std::time::Duration = std::time::Duration::from_secs(2);

type FontPaths =
    std::collections::HashMap<(String, Option<PathBuf>), (iced::time::Instant, Option<String>)>;

fn font_paths() -> &'static std::sync::RwLock<FontPaths> {
    static PATHS: std::sync::OnceLock<std::sync::RwLock<FontPaths>> = std::sync::OnceLock::new();
    PATHS.get_or_init(Default::default)
}

/// Where the font file `name` is on disk: as stored or next to the drawing
/// (`base` is its folder), then in the fonts and support folders.
///
/// Every text asks this for its style's font, and a file that is not there
/// costs a listing of both folders. The answer is remembered for two seconds,
/// so the texts of a drawing share one search while it opens or is redrawn,
/// and a font copied in by hand is found on the redraw after. It is forgotten
/// at once when the folders change or a font is downloaded.
pub fn font_file_path(name: &str, base: Option<&Path>) -> Option<String> {
    let key = (name.to_string(), base.map(Path::to_path_buf));
    if let Some((found_at, found)) = font_paths()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        if found_at.elapsed() < FONT_PATH_MEMORY {
            return found.clone();
        }
    }
    let found = crate::io::linetypes::find_shape_file(name, base);
    font_paths()
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (iced::time::Instant::now(), found.clone()));
    found
}

/// Inventory and transmission keep real paths. Only text faces need a
/// revision shared by layout, the atlas and PDF export.
pub(crate) fn drawing_shx(name: &str, doc: &Document) -> Option<String> {
    let path = font_file_path(name, super::drawing_dir(doc))?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(source) = doc.source_path.as_deref() {
        use std::collections::HashMap;
        use std::hash::BuildHasher;
        use std::num::NonZeroUsize;
        use std::sync::{Arc, Mutex, OnceLock};

        // Document is an external value type with no reader ID. Its object
        // table has a fresh RandomState on read, copied with snapshots and
        // unaffected by edits to entities. Use it to hash the drawing path
        // for this process only. No handles, addresses or saved data change.
        let reader = doc.objects.hasher().hash_one(source);
        type Faces = HashMap<String, Arc<OnceLock<Option<String>>>>;
        static READERS: OnceLock<Mutex<lru::LruCache<u64, Faces>>> = OnceLock::new();
        let slot = {
            // Bound the per-open lookups during batch jobs. Existing atlas
            // tiles and PDF pages retain their own immutable face names.
            let readers = READERS
                .get_or_init(|| Mutex::new(lru::LruCache::new(NonZeroUsize::new(1024).unwrap())));
            let mut readers = readers.lock().unwrap_or_else(|e| e.into_inner());
            let faces = readers.get_or_insert_mut(reader, Faces::new);
            faces.entry(path.clone()).or_default().clone()
        };
        // Only the first lookup reads the file. Do not hold the shared lock
        // during I/O, hashing or parsing.
        return slot
            .get_or_init(|| crate::scene::text::shx::font_revision(&path))
            .clone();
    }
    Some(path)
}

/// A reopen must see newly supplied SHX files immediately, even when a
/// cached miss or a lower-priority folder hit has time left to live.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn forget_drawing_font_paths(base: Option<&Path>) {
    font_paths()
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, dir), _| dir.as_deref() != base);
}

#[cfg(not(target_arch = "wasm32"))]
fn forget_font_paths() {
    #[cfg(test)]
    let _not_counting = KEEP_FONT_PATHS.read().unwrap_or_else(|e| e.into_inner());
    font_paths()
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// Held by a test while it counts font folder searches. Every test that
/// builds an app applies its settings, which set the font folders and forget
/// the lookups; they wait here so the count sees only the test's own work.
#[cfg(test)]
pub(crate) static KEEP_FONT_PATHS: std::sync::RwLock<()> = std::sync::RwLock::new(());

#[cfg(test)]
thread_local! {
    /// How many times this thread has searched the font folders.
    pub(crate) static FOLDER_SEARCHES: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

#[cfg(not(target_arch = "wasm32"))]
fn valid_shx_name(file: &str) -> bool {
    let Some((stem, ext)) = file.rsplit_once('.') else {
        return false;
    };
    !stem.trim().is_empty()
        && ext.eq_ignore_ascii_case("shx")
        && !file.contains(['/', '\\', ':', '?', '*', '"', '<', '>', '|'])
        && !file.contains(char::is_control)
}

/// Fetch requested names from the configured server only.
#[cfg(not(target_arch = "wasm32"))]
pub fn download_fonts(
    missing: &[String],
    source: &FontSource,
) -> Result<Vec<(String, PathBuf)>, String> {
    if missing.is_empty() {
        return Ok(Vec::new());
    }
    let dir = fonts_dir().ok_or_else(|| "无法确定字体目录。".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建 {}。{e}", dir.display()))?;
    let mut downloaded = Vec::new();
    for want in missing {
        let file = want.rsplit(['/', '\\']).next().unwrap_or(want);
        if !valid_shx_name(file) {
            continue;
        }
        let url = format!("{}/{}", source.as_str(), percent_encode_path(file));
        let agent = crate::network::agent(std::time::Duration::from_secs(30));
        let mut response = agent
            .get(&url)
            .header("User-Agent", concat!("AutoPID/", env!("OCS_APP_VERSION")))
            .call()
            .map_err(|e| format!("无法下载 {file}。{e}"))?;
        if response.status() != 200 {
            continue;
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_FONT_BYTES)
            .read_to_vec()
            .map_err(|e| format!("无法下载 {file}。{e}"))?;
        if bytes.is_empty() {
            continue;
        }
        let dest = dir.join(file);
        use std::io::Write;
        let mut output = match std::fs::File::create_new(&dest) {
            Ok(output) => output,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("无法保存 {}。{e}", dest.display())),
        };
        if let Err(e) = output.write_all(&bytes) {
            drop(output);
            let _ = std::fs::remove_file(&dest);
            return Err(format!("无法保存 {}。{e}", dest.display()));
        }
        forget_font_paths();
        downloaded.push((file.to_string(), dest));
    }
    Ok(downloaded)
}

/// The web build has no network client, and no fonts folder to save into.
#[cfg(target_arch = "wasm32")]
pub fn download_fonts(
    missing: &[String],
    _source: &FontSource,
) -> Result<Vec<(String, PathBuf)>, String> {
    if missing.is_empty() {
        return Ok(Vec::new());
    }
    Err("Downloading fonts is not available in the web app.".to_string())
}

/// Escape path characters that would break a URL (spaces and non-ASCII file
/// names are common in font sets).
#[cfg(not(target_arch = "wasm32"))]
fn percent_encode_path(file: &str) -> String {
    let mut out = String::with_capacity(file.len());
    for byte in file.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fonts_require_an_explicit_server() {
        for empty in [
            "",
            "   ",
            "/",
            "https://",
            "https:///fonts",
            "file:///fonts",
        ] {
            assert!(FontSource::from_url(empty).is_none());
        }
        assert_eq!(
            FontSource::from_url("  https://intra/fonts/  ")
                .unwrap()
                .as_str(),
            "https://intra/fonts"
        );
        assert_eq!(percent_encode_path("vn 30f.shx"), "vn%2030f.shx");
        assert!(valid_shx_name("gbcbig.SHX"));
        assert!(!valid_shx_name("C:other.shx"));
        assert!(!valid_shx_name("not-a-font.exe"));
    }

    #[test]
    fn font_keys_are_bare_trimmed_and_case_insensitive() {
        assert_eq!(font_key(r#" C:\Fonts\ROMANS.SHX "#), "romans.shx");
        assert_eq!(font_key("folder/simplex.shx"), "simplex.shx");
    }

    #[test]
    fn missing_fonts_deduplicate_by_name_case_insensitively() {
        // Two styles referencing the same missing font with different casing
        // and one whose file resolves next to the drawing must yield one hit.
        let dir = std::env::temp_dir().join("ocs_font_repo_tests");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("exists.shx"), b"stub").unwrap();
        let mut doc = Document::new();
        let mk = |name: &str, file: &str| {
            let mut style = document::TextStyle::new(name);
            style.font_file = file.into();
            style
        };
        let _ = doc.text_styles.add(mk("A", "MISSING1.shx"));
        let _ = doc.text_styles.add(mk("B", "missing1.SHX"));
        let _ = doc.text_styles.add(mk("C", "exists.shx"));
        // A differently-cased reference resolves to that same sibling (#2804).
        let _ = doc.text_styles.add(mk("F", "EXISTS.SHX"));
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        // Fonts with a built-in stroke equivalent are not missing (#2156).
        let _ = doc.text_styles.add(mk("D", "romans.shx"));
        let _ = doc.text_styles.add(mk("E", "SIMPLEX.SHX"));
        let missing = missing_shx_fonts(&doc);
        assert_eq!(missing, vec!["MISSING1.shx".to_string()]);
        let _ = std::fs::remove_file(dir.join("exists.shx"));
    }

    #[test]
    fn transmittal_fonts_resolve_from_root_and_xref_drawings() {
        let dir = std::env::temp_dir().join(format!(
            "ocs-transmittal-font-lookup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let fonts = dir.join("Fonts");
        let xrefs = dir.join("xref/discipline");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::create_dir_all(&xrefs).unwrap();
        std::fs::write(fonts.join("Package-Custom.shx"), b"shape").unwrap();

        let resolved = font_file_path("package-custom.SHX", Some(&dir)).unwrap();
        let expected = fonts
            .join("Package-Custom.shx")
            .to_string_lossy()
            .into_owned();
        // Windows resolves the direct path with the query's casing, while the
        // Linux fallback scan returns the directory entry's casing.
        assert!(resolved.eq_ignore_ascii_case(&expected), "{resolved}");
        assert_eq!(
            font_file_path("Package-Custom.shx", Some(&xrefs)),
            Some(
                fonts
                    .join("Package-Custom.shx")
                    .to_string_lossy()
                    .into_owned()
            )
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
