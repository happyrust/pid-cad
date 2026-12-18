//! Publish one drawing at a time. All generation and verification happen in a
//! private directory on the destination volume before any final name is used.

use super::export::{verify_published_xml_pair, ConvertOptions};
use crate::io::pid_publish::ExportBundle;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn check_stem(stem: &str) -> Result<(), String> {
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

fn ensure_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("无法创建输出目录 {}：{e}", path.display()))
}

struct Stage(PathBuf);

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
        for (i, target) in targets.iter().enumerate() {
            let name = target.file_name().expect("validated output name");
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
