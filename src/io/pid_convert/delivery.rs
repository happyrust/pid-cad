//! Naming and delivery of drawing exports.
use std::collections::BTreeMap;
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
}
