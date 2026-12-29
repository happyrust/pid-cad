//! Publish one drawing at a time. All generation and verification happen in a
//! private directory on the destination volume before any final name is used.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use document::Document;
use sha2::{Digest, Sha256};

use super::export::{
    collect_input_drawings, convert_document_to_dual, verify_dual_bundle,
    verify_published_xml_pair, CheckOutcome, ConvertOptions, ConvertSheetReport, DualConvertBundle,
    SheetChecks,
};
use super::promote::save_author_document_to_dual;
use crate::io::pid_publish::ExportBundle;

#[derive(Debug)]
pub struct SheetReceipt {
    pub report: ConvertSheetReport,
    pub files: Vec<PathBuf>,
    /// Same order as `files`.
    pub sha256: Vec<String>,
    pub pid_written: bool,
    pub pdf_written: bool,
    pub strict_checked: bool,
    pub plot_checked: bool,
}

pub(super) fn check_stem(stem: &str) -> Result<(), String> {
    let base = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (matches!(base.get(..3), Some("COM" | "LPT"))
            && matches!(
                base.get(3..),
                Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            ))
        || stem.trim().is_empty()
        || stem.ends_with(['.', ' '])
        || stem.contains(['<', '>', '"', '|', '*', '?'])
        || stem.chars().any(char::is_control)
        || stem.contains(['/', '\\', ':', '\0'])
        || Path::new(stem).file_name().is_none()
    {
        return Err(format!("无效的输出文件主名：{stem:?}"));
    }
    Ok(())
}

pub(super) fn sheet_stem(path: &Path) -> Result<&str, String> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    check_stem(stem)?;
    Ok(stem)
}

/// All sheets in the batch share a flat, Windows-compatible output namespace.
pub fn check_sheet_names(files: &[PathBuf]) -> Result<(), String> {
    let mut seen = BTreeMap::new();
    for file in files {
        let stem = sheet_stem(file)?;
        if let Some(first) = seen.insert(stem.to_lowercase(), file) {
            return Err(format!(
                "输出文件同名冲突：{} 与 {}，请修改图纸文件名后重试。",
                first.display(),
                file.display()
            ));
        }
    }
    Ok(())
}

pub(super) fn require_unused(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("无法检查输出路径 {}：{err}", path.display())),
        Ok(_) => Err(format!("输出目标已存在，拒绝覆盖：{}", path.display())),
    }
}

pub(super) fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("无法创建输出目录 {}：{e}", path.display()))
}

fn destination_key(path: &Path) -> Result<PathBuf, String> {
    require_unused(path)?;
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    let mut parent = absolute.as_path();
    let mut suffix = Vec::new();
    while !parent.try_exists().map_err(|e| e.to_string())? {
        let name = parent
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("无效路径：{}", path.display()))?;
        check_stem(name)?;
        suffix.push(name);
        parent = parent.parent().ok_or("缺少输出目录")?;
    }
    if !parent.is_dir() {
        return Err(format!("输出目录被文件占用：{}", parent.display()));
    }
    let mut full = parent.canonicalize().map_err(|e| e.to_string())?;
    full.extend(suffix.into_iter().rev());
    Ok(PathBuf::from(full.to_string_lossy().to_lowercase()))
}

/// Reject aliases between auxiliary CLI files (e.g. summary/index) and the
/// drawing set before any action such as --save-dwg is performed.
pub fn preflight_conversion_files(
    input: &Path,
    save_dwg: Option<&Path>,
    out_dir: Option<&Path>,
    opts: &ConvertOptions,
    auxiliary: &[&Path],
    package: Option<&Path>,
) -> Result<(), String> {
    if opts.verify_plot_pdf && !opts.wants_dual_pid() {
        return Err("出图校验需要指定 .pid 种子模板。".to_string());
    }
    let mut paths = BTreeSet::new();
    // Track parent directories as well as leaf names, including not-yet-created ones.
    let mut parents = BTreeSet::new();
    let mut register = |path: &Path| -> Result<(), String> {
        let key = destination_key(path)?;
        if parents.contains(&key) || !paths.insert(key.clone()) {
            return Err(format!("多个输出指向同一文件或目录：{}", path.display()));
        }
        for ancestor in key.ancestors().skip(1) {
            if paths.contains(ancestor) {
                return Err(format!("文件与目录相互冲突：{}", path.display()));
            }
            parents.insert(ancestor.to_owned());
        }
        Ok(())
    };
    if let Some(pkg) = package {
        register(pkg)?;
    }
    if let Some(dir) = out_dir {
        let mut files = Vec::new();
        if let Some(dwg) = save_dwg {
            files.push(dwg.to_path_buf());
        } else {
            collect_input_drawings(input, &mut files)?;
        }
        check_sheet_names(&files)?;
        for file in files {
            for name in output_names(
                sheet_stem(&file)?,
                true,
                opts.wants_dual_pid(),
                opts.verify_plot_pdf,
            ) {
                register(&dir.join(name))?;
            }
        }
    }
    for path in save_dwg.into_iter().chain(auxiliary.iter().copied()) {
        register(path)?;
    }
    // A combined CLI request must fail before --save-dwg or any auxiliary output.
    if package.is_some() {
        super::package::check_handover_authority(&opts.plant)?;
    }
    Ok(())
}

pub(super) struct Stage(pub(super) PathBuf);

impl Stage {
    pub(super) fn new(dir: &Path) -> Result<Self, String> {
        ensure_directory(dir)?;
        let mut entropy = [0; 16];
        getrandom::fill(&mut entropy).map_err(|e| format!("无法生成暂存目录名：{e}"))?;
        let path = dir.join(format!(".pid-stage-{:032x}", u128::from_le_bytes(entropy)));
        fs::create_dir(&path).map_err(|e| format!("无法创建暂存目录 {}：{e}", path.display()))?;
        Ok(Self(path))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        fs::File::create_new(self.0.join(name))
            .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
            .map_err(|e| format!("写入 {name} 失败：{e}"))
    }

    fn publish(&self, targets: &[PathBuf]) -> Result<(), String> {
        self.publish_relative(targets, None)
    }

    pub(super) fn publish_relative(
        &self,
        targets: &[PathBuf],
        root: Option<&Path>,
    ) -> Result<(), String> {
        for (i, target) in targets.iter().enumerate() {
            let name = match root {
                Some(root) => target.strip_prefix(root).expect("staged package path"),
                None => Path::new(target.file_name().expect("validated output name")),
            };
            let src = self.0.join(name);
            // The same no-clobber primitive as Save As. A destination can
            // appear between the initial check and this operation.
            if let Err(e) = crate::io::replace_save_file(&src, target, true) {
                let mut err = format!("发布 {} 失败：{e}", target.display());
                for published in targets[..i].iter().rev() {
                    if let Err(e) = fs::remove_file(published) {
                        err.push_str(&format!("，回滚 {} 失败：{e}", published.display()));
                    }
                }
                return Err(err);
            }
        }
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// For independent CLI outputs such as a summary or drawing index. Preserve
/// the extension so the format-selecting writer sees its real destination.
pub fn write_new_output(
    path: &Path,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    require_unused(path)?;
    let name = path
        .file_name()
        .ok_or_else(|| format!("无效路径：{}", path.display()))?;
    let stage = Stage::new(parent_dir(path))?;
    write(&stage.0.join(name))?;
    stage.publish(&[path.to_owned()])
}

/// Current-tab saves can replace only the known set. Move originals aside
/// on this volume and restore them on any placement failure. A failed
/// restore must leave the backup available, outside the stage's Drop guard.
fn save_current(stage: &Stage, targets: &[PathBuf]) -> Result<(), String> {
    let mut originals = Vec::new();
    for target in targets {
        match fs::symlink_metadata(target) {
            Ok(meta) if meta.is_file() && !meta.permissions().readonly() => originals.push(target),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(format!("无法安全更新 {}，原文件未修改。", target.display())),
        }
    }
    let backup = Stage::new(parent_dir(&targets[0]))?;
    let mut moved = Vec::new();
    let result = (|| {
        for path in originals {
            let saved = backup.0.join(path.file_name().expect("current file"));
            crate::io::replace_save_file(path, &saved, true)
                .map_err(|e| format!("无法备份 {}：{e}", path.display()))?;
            moved.push((path, saved));
        }
        stage.publish(targets)
    })();
    if let Err(mut err) = result {
        let mut retained = false;
        for (path, saved) in moved.into_iter().rev() {
            if let Err(e) = crate::io::replace_save_file(&saved, path, true) {
                err.push_str(&format!("，恢复失败，备份保留在 {}：{e}", saved.display()));
                retained = true;
            }
        }
        if retained {
            std::mem::forget(backup);
        }
        return Err(err);
    }
    Ok(())
}

/// Stage the selected PID plus all three companion files as one unit.
// A previous report cannot certify bytes changed after conversion.
fn verify_current_pid(dual: &DualConvertBundle, pid: &[u8], stem: &str) -> Result<(), String> {
    let actual = verify_dual_bundle(
        &dual.report.doc_uid,
        &dual.publish.data_xml,
        pid,
        None,
        stem,
    )?;
    if !actual.is_cross_file_and_a_valid() {
        let reason = actual
            .mismatched_links
            .first()
            .map(String::as_str)
            .unwrap_or("图纸身份或索引不符");
        return Err(format!("{stem} 智能图纸重读校验失败：{reason}"));
    }
    Ok(())
}

/// Only a save to the current tab's own PID may update an existing set.
pub fn save_authored_files(
    dual: &DualConvertBundle,
    target: &Path,
    current: Option<&Path>,
) -> Result<(), String> {
    let stem = sheet_stem(target)?;
    if !target
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("pid"))
    {
        return Err("目标文件的扩展名须为 .pid。".to_owned());
    }
    let pid = dual.pid_bytes.as_ref().ok_or("缺少智能图纸或种子模板。")?;
    let dir = parent_dir(target);
    let targets = [
        target.to_path_buf(),
        dir.join(format!("{stem}_Data.xml")),
        dir.join(format!("{stem}_Meta.xml")),
        dir.join(format!("{stem}_Coverage.json")),
    ];
    let updating = current == Some(target);
    if !updating {
        for path in &targets {
            require_unused(path)?;
        }
    }
    super::export::receipt::check_pair(
        stem,
        &dual.report.plant,
        &dual.publish.data_xml,
        &dual.publish.meta_xml,
        Some(&dual.report),
    )?;
    verify_current_pid(dual, pid, stem)?;
    if !dual
        .report
        .pid_verification
        .as_ref()
        .is_some_and(|v| v.is_cross_file_and_a_valid())
    {
        return Err("智能图纸重读校验失败。".to_owned());
    }
    let stage = Stage::new(dir)?;
    stage.write(
        target
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("文件名无效")?,
        pid,
    )?;
    write_xml_pair(&stage, stem, &dual.publish)?;
    stage.write(
        &format!("{stem}_Coverage.json"),
        dual.publish.coverage_json.as_bytes(),
    )?;
    if updating {
        save_current(&stage, &targets)
    } else {
        stage.publish(&targets)
    }
}

fn output_names(stem: &str, xml: bool, pid: bool, pdf: bool) -> Vec<String> {
    let mut names = Vec::with_capacity(5);
    if xml {
        names.extend([format!("{stem}_Data.xml"), format!("{stem}_Meta.xml")]);
    }
    if pid {
        names.push(format!("{stem}.pid"));
    }
    if pdf {
        names.push(format!("{stem}.pidplot.pdf"));
    }
    names.push(format!("{stem}_Coverage.json"));
    names
}

pub fn check_targets(
    files: &[PathBuf],
    out_dir: &Path,
    xml: bool,
    opts: &ConvertOptions,
) -> Result<(), String> {
    check_sheet_names(files)?;
    for file in files {
        let stem = sheet_stem(file)?;
        checked_targets(
            out_dir,
            &output_names(stem, xml, opts.wants_dual_pid(), opts.verify_plot_pdf),
        )?;
    }
    Ok(())
}

fn checked_targets(out_dir: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    names
        .iter()
        .map(|name| {
            let path = out_dir.join(name);
            require_unused(&path)?;
            Ok(path)
        })
        .collect()
}

fn write_xml_pair(stage: &Stage, stem: &str, bundle: &ExportBundle) -> Result<(), String> {
    stage.write(&format!("{stem}_Data.xml"), &bundle.data_xml)?;
    stage.write(&format!("{stem}_Meta.xml"), &bundle.meta_xml)
}

/// A private, verified bundle. Dropping this value never touches final paths.
pub(crate) struct PreparedPreview {
    stage: Stage,
    targets: Vec<PathBuf>,
    hashes: Vec<String>,
}

impl PreparedPreview {
    pub(crate) fn publish(self) -> Result<Vec<(PathBuf, String)>, String> {
        self.stage.publish(&self.targets)?;
        Ok(self.targets.into_iter().zip(self.hashes).collect())
    }
}

pub(crate) fn prepare_preview_bundle(
    bundle: &ExportBundle,
    stem: &str,
    out_dir: &Path,
    plant: &str,
    checkpoint: impl Fn() -> Result<(), String>,
) -> Result<PreparedPreview, String> {
    check_stem(stem)?;
    let targets = checked_targets(out_dir, &output_names(stem, true, false, false))?;
    verify_published_xml_pair(stem, plant, &bundle.data_xml, &bundle.meta_xml)?;
    let stage = Stage::new(out_dir)?;
    stage.write(&format!("{stem}_Data.xml"), &bundle.data_xml)?;
    checkpoint()?;
    stage.write(&format!("{stem}_Meta.xml"), &bundle.meta_xml)?;
    checkpoint()?;
    let coverage = format!("{}\n", bundle.coverage_json);
    stage.write(&format!("{stem}_Coverage.json"), coverage.as_bytes())?;
    let hashes = [
        &bundle.data_xml[..],
        &bundle.meta_xml[..],
        coverage.as_bytes(),
    ]
    .into_iter()
    .map(|data| format!("{:x}", Sha256::digest(data)))
    .collect();
    Ok(PreparedPreview {
        stage,
        targets,
        hashes,
    })
}

pub fn export_preview_bundle(
    bundle: &ExportBundle,
    stem: &str,
    out_dir: &Path,
    plant: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let check = || {
        if cancel.load(Ordering::Acquire) {
            Err("已取消批量转换".to_owned())
        } else {
            Ok(())
        }
    };
    let prepared = prepare_preview_bundle(bundle, stem, out_dir, plant, check)?;
    check()?;
    prepared.publish().map(|_| ())
}

/// Pin the file before loading, detect changes during the read, and pass
/// the same version to the final publication guard in both file entry points.
pub(crate) fn load_version_checked(
    path: &Path,
    expected: Option<&str>,
    checkpoint: impl Fn() -> Result<(), String>,
) -> Result<(document::Document, String), String> {
    use crate::io::recovery::sha256_file;
    use std::io::Read;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Keep the pathname stable across the parser's own file opens.
        options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    let mut input = options.open(path).map_err(|err| err.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = input.read(&mut buffer).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        checkpoint()?;
    }
    let hash = format!("{:x}", hasher.finalize());
    if expected.is_some_and(|expected| expected != hash) {
        return Err("源图纸已换版，请保存并重新识别、预检。".to_owned());
    }
    let doc = crate::io::load_file(path).map_err(|e| format!("load failed: {e}"))?;
    if sha256_file(path)? != hash {
        return Err("读取时源图纸已变更，请重新识别、预检。".to_owned());
    }
    Ok((doc, hash))
}

/// Check the actual source once more after conversion and verification.
/// This guard also covers a reviewed in-memory copy of a disk drawing.
pub(crate) struct SourceGuard<'a> {
    pub path: &'a Path,
    pub sha256: &'a str,
}

impl SourceGuard<'_> {
    pub(super) fn check(&self) -> Result<(), String> {
        if crate::io::recovery::sha256_file(self.path)? != self.sha256 {
            return Err("发布前源图纸已换版，请重新识别、预检。".into());
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn export_selected_document(
    doc: &Document,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    authored: bool,
    write_xml: bool,
    verify_ab: bool,
    checks: &mut SheetChecks,
) -> Result<SheetReceipt, String> {
    export_checked_document(
        doc, stem, out_dir, opts, authored, write_xml, verify_ab, checks, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn export_checked_document(
    doc: &Document,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    authored: bool,
    write_xml: bool,
    verify_ab: bool,
    checks: &mut SheetChecks,
    source: Option<SourceGuard<'_>>,
) -> Result<SheetReceipt, String> {
    export_scoped_document(
        doc,
        stem,
        out_dir,
        opts,
        authored,
        write_xml,
        verify_ab,
        checks,
        source,
        Publication::Technical,
    )
}

/// A technical export can never grant a handover. The package builder owns
/// the only constructor of the per-sheet identity gate.
#[derive(Clone, Copy)]
pub(super) enum Publication<'a> {
    Technical,
    Handover(&'a super::package::Admission<'a>),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn export_scoped_document(
    doc: &Document,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    authored: bool,
    write_xml: bool,
    verify_ab: bool,
    checks: &mut SheetChecks,
    source: Option<SourceGuard<'_>>,
    purpose: Publication<'_>,
) -> Result<SheetReceipt, String> {
    *checks = SheetChecks::default();
    check_stem(stem)?;
    if !opts.wants_dual_pid() && (opts.verify_plot_pdf || !write_xml) {
        return Err("请勾选 XML 或选择种子模板导出 .pid，出图需要 .pid。".to_string());
    }
    if let Publication::Handover(identity) = purpose {
        identity.preflight(doc, &opts.plant)?;
    }
    let dual = if authored {
        save_author_document_to_dual(doc, stem, opts)?
    } else {
        convert_document_to_dual(doc, stem, opts)?
    };
    publish_checked(
        dual, stem, out_dir, opts, write_xml, verify_ab, checks, source, purpose,
    )
}

/// Direct bundles are technical artifacts. Only the document-bound route can issue a package.
pub(super) fn publish_sheet(
    dual: DualConvertBundle,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    write_xml: bool,
    verify_ab: bool,
    checks: &mut SheetChecks,
) -> Result<SheetReceipt, String> {
    publish_checked(
        dual,
        stem,
        out_dir,
        opts,
        write_xml,
        verify_ab,
        checks,
        None,
        Publication::Technical,
    )
}

#[allow(clippy::too_many_arguments)]
fn publish_checked(
    mut dual: DualConvertBundle,
    stem: &str,
    out_dir: &Path,
    opts: &ConvertOptions,
    write_xml: bool,
    verify_ab: bool,
    checks: &mut SheetChecks,
    source: Option<SourceGuard<'_>>,
    purpose: Publication<'_>,
) -> Result<SheetReceipt, String> {
    *checks = SheetChecks::default();
    check_stem(stem)?;
    let pid_written = dual.pid_bytes.is_some();
    let pdf_written = opts.verify_plot_pdf;
    if !pid_written && (opts.wants_dual_pid() || pdf_written || !write_xml) {
        return Err("未生成所需的 .pid，无法完成本次导出。".to_owned());
    }
    let names = output_names(stem, write_xml, pid_written, pdf_written);
    let files = checked_targets(out_dir, &names)?;
    let bundle = &dual.publish;
    checks.strict_vendor = CheckOutcome::Failed;
    super::export::receipt::check_pair(
        stem,
        &opts.plant,
        &bundle.data_xml,
        &bundle.meta_xml,
        Some(&dual.report),
    )?;
    checks.strict_vendor = CheckOutcome::Passed;
    let stage = Stage::new(out_dir)?;
    if write_xml {
        write_xml_pair(&stage, stem, bundle)?;
    }
    let plot_checked = pid_written && (pdf_written || verify_ab);
    if let Some(raw) = &dual.pid_bytes {
        stage.write(&format!("{stem}.pid"), raw)?;
        if plot_checked {
            checks.plot = CheckOutcome::Failed;
            let result = verify_dual_bundle(
                &dual.report.doc_uid,
                &bundle.data_xml,
                raw,
                Some(&stage.0),
                stem,
            )
            .map_err(|e| format!("出图校验失败：{e}"))?;
            if !result.is_cross_file_and_a_valid() || !result.is_b_plot_valid() {
                return Err(format!("{stem} 出图校验失败：{result:?}"));
            }
            checks.plot = CheckOutcome::Passed;
            dual.report.pid_verification = Some(result);
        } else {
            verify_current_pid(&dual, raw, stem)?;
            if !dual
                .report
                .pid_verification
                .as_ref()
                .is_some_and(|r| r.is_cross_file_and_a_valid())
            {
                return Err(format!("{stem} 的 .pid 重读校验失败。"));
            }
        }
    }
    let mut coverage = serde_json::to_vec_pretty(&dual.report).map_err(|e| e.to_string())?;
    coverage.push(b'\n');
    stage.write(&format!("{stem}_Coverage.json"), &coverage)?;
    let mut sha256 = Vec::with_capacity(names.len());
    for name in &names {
        let bytes =
            fs::read(stage.0.join(name)).map_err(|e| format!("读取暂存文件 {name} 失败：{e}"))?;
        // Derive the receipt only from the exact bytes that passed verification.
        let expected = if name.ends_with("_Data.xml") {
            Some(bundle.data_xml.as_slice())
        } else if name.ends_with("_Meta.xml") {
            Some(bundle.meta_xml.as_slice())
        } else if name.ends_with("_Coverage.json") {
            Some(coverage.as_slice())
        } else if name.ends_with(".pid") {
            Some(dual.pid_bytes.as_deref().ok_or("缺少智能图纸")?)
        } else if name.ends_with(".pidplot.pdf") {
            let len = dual
                .report
                .pid_verification
                .as_ref()
                .and_then(|v| v.b_level_pdf_bytes);
            super::export::receipt::verify_pdf(stem, &bytes, len)?;
            None
        } else {
            return Err(format!("未知导出文件：{name}"));
        };
        if expected.is_some_and(|original| bytes != original) {
            return Err(format!("暂存文件与已校验内容不符：{name}"));
        }
        sha256.push(format!("{:x}", Sha256::digest(&bytes)));
    }
    if let Some(source) = source {
        source.check()?;
    }
    if let Publication::Handover(identity) = purpose {
        // check_pair and the byte comparisons above bind this UID to the staged files.
        identity.before_publish(&dual.report.doc_uid)?;
    }
    stage.publish(&files)?;
    Ok(SheetReceipt {
        report: dual.report,
        files,
        sha256,
        pid_written,
        pdf_written,
        strict_checked: true,
        plot_checked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_guard_rejects_a_replaced_drawing_before_publication() {
        let path = std::env::temp_dir().join(format!("source-guard-{}.dwg", std::process::id()));
        let file = std::fs::File::create_new(&path).unwrap();
        drop(file);
        std::fs::write(&path, b"old").unwrap();
        let hash = crate::io::recovery::sha256_file(&path).unwrap();
        let guard = super::SourceGuard {
            path: &path,
            sha256: &hash,
        };
        assert!(guard.check().is_ok());
        std::fs::write(&path, b"new").unwrap();
        assert!(guard.check().is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(guard.check().is_err());
    }

    #[test]
    fn reject_cross_directory_duplicate_case_and_format_before_writing() {
        for second in ["other/SHEET.dxf", "in/SHEET.dwg", "in/sheet.dxf"] {
            let files = [PathBuf::from("in/SHEET.dxf"), PathBuf::from(second)];
            assert!(check_sheet_names(&files).unwrap_err().contains("同名冲突"));
        }
        assert!(check_sheet_names(&["in/A.dwg".into(), "in/B.dxf".into()]).is_ok());
        for stem in [
            ".",
            "..",
            r"..\escape",
            "/absolute/name",
            "C:drive",
            "dir.",
            "name ",
            "CON",
            "lpt2.csv",
            "a?b",
        ] {
            assert!(check_stem(stem).is_err());
        }
    }
    #[test]
    fn conflicting_auxiliary_files_and_occupied_targets_are_rejected() {
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let dir = &root.0;
        let source = dir.join("SHEET.dxf");
        fs::write(&source, b"input").unwrap();
        let opts = ConvertOptions::default();
        let check = |files: &[&Path]| {
            preflight_conversion_files(&source, None, Some(dir), &opts, files, None)
        };
        let summary = dir.join("summary.json");
        assert!(check(&[&summary, &dir.join("./SUMMARY.json")]).is_err());
        assert!(check(&[&dir.join("SHEET_Data.xml")]).is_err());
        assert!(check(&[&source]).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"input");
        assert!(check(&[&summary]).is_ok());
        assert!(check(&[&summary, &summary.join("nested")]).is_err());
        assert!(!summary.exists());
        assert!(preflight_conversion_files(
            &source,
            None,
            Some(dir),
            &opts,
            &[&summary.join("data.json")],
            Some(&summary),
        )
        .is_err());
        fs::create_dir(&summary).unwrap();
        assert!(check(&[&summary]).is_err());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    }

    #[test]
    fn issue221_rollback_restores_replaced_files_after_late_error() {
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let files = [root.0.join("a.pid"), root.0.join("a_Meta.xml")];
        for path in &files {
            fs::write(path, b"old").unwrap();
        }
        {
            let partial = Stage::new(&root.0).unwrap();
            partial.write("a.pid", b"new").unwrap();
            // No staged Meta. Its placement fails after the PID has moved.
            assert!(save_current(&partial, &files).is_err());
        }
        for path in &files {
            assert_eq!(fs::read(path).unwrap(), b"old");
        }
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    }

    #[test]
    fn late_conflict_rolls_back_only_new_files_and_owns_no_old_files() {
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let dir = &root.0;
        let targets = checked_targets(dir, &output_names("A", true, false, false)).unwrap();
        {
            let stage = Stage::new(dir).unwrap();
            for path in &targets {
                fs::write(stage.0.join(path.file_name().unwrap()), b"new").unwrap();
            }
            fs::write(&targets[1], b"other writer").unwrap();
            assert!(stage.publish(&targets).is_err());
        }
        assert!(!targets[0].exists());
        assert!(!targets[2].exists());
        assert_eq!(fs::read(&targets[1]).unwrap(), b"other writer");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[test]
    fn failed_auxiliary_writer_leaves_no_file_and_cannot_replace_an_existing_one() {
        let root = Stage::new(&std::env::temp_dir()).unwrap();
        let output = root.0.join("summary.json");
        assert!(write_new_output(&output, |tmp| {
            fs::write(tmp, b"partial").unwrap();
            Err("injected error".to_string())
        })
        .is_err());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
        fs::write(&output, b"old").unwrap();
        assert!(write_new_output(&output, |_| panic!("occupied output")).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"old");
    }
}
