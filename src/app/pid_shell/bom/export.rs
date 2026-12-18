//! Write a new package under a chosen parent. The published tree is never
//! incrementally populated; all bytes go to an exclusive staging directory.
use super::catalog::Registers;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Selection {
    All,
    One(&'static str),
}

pub(super) struct Receipt {
    pub dir: PathBuf,
    pub files: usize,
    pub data_rows: usize,
    pub bytes: usize,
}

pub(super) fn write(
    registers: &Registers,
    root: &Path,
    default_root: bool,
    pick: Selection,
) -> Result<Receipt, String> {
    write_with(registers, root, default_root, pick, |_, file, bytes| {
        file.write_all(bytes)?;
        file.sync_all()
    })
}

pub(super) fn write_with(
    registers: &Registers,
    root: &Path,
    default_root: bool,
    pick: Selection,
    mut write_file: impl FnMut(&Path, &mut File, &[u8]) -> io::Result<()>,
) -> Result<Receipt, String> {
    if let Some(reason) = &registers.gate {
        return Err(reason.clone());
    }
    let selected = registers
        .books
        .iter()
        .filter(|b| match pick {
            Selection::All => true,
            Selection::One(code) => b.item.code == code,
        })
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err("找不到要导出的分册，请重新选择分册。".into());
    }
    if default_root {
        fs::create_dir_all(root).map_err(|e| {
            format!(
                "无法创建默认交付目录「{}」：{e}。可另选目录。",
                root.display()
            )
        })?;
    }
    let meta = fs::metadata(root).map_err(|e| {
        format!(
            "无法访问交付目录「{}」：{e}。请重新选择可写目录。",
            root.display()
        )
    })?;
    if !meta.is_dir() {
        return Err(format!(
            "「{}」不是目录，请重新选择交付目录。",
            root.display()
        ));
    }

    let prefix = match pick {
        Selection::All => "清册移交".into(),
        Selection::One(code) => format!("分册-{code}"),
    };
    let (stage, final_dir) = reserve(root, &prefix)?;
    let mut owned = Vec::with_capacity(selected.len());
    let result = (|| {
        let mut bytes = 0;
        let mut data_rows = 0;
        let mut stage_file = |name: &str, data: &[u8]| -> Result<(), String> {
            let path = stage.join(name);
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| format!("无法在「{}」创建「{name}」：{e}", root.display()))?;
            owned.push(path.clone());
            write_file(&path, &mut file, data).map_err(|e| format!("写出「{name}」失败：{e}"))?;
            if file
                .metadata()
                .map_err(|e| format!("无法核对「{name}」：{e}"))?
                .len()
                != data.len() as u64
            {
                return Err(format!("「{name}」写入不完整"));
            }
            bytes += data.len();
            Ok(())
        };
        for book in &selected {
            stage_file(&book.filename(), &book.bytes())?;
            data_rows += book.rows.len();
        }
        if matches!(pick, Selection::One(code) if code != "00") && !registers.measurement.is_empty()
        {
            let notes = format!(
                "{} · {} · 计量说明\r\n{}\r\n",
                selected[0].item.title,
                registers.scope,
                registers.measurement.join("\r\n")
            );
            stage_file("计量说明.txt", notes.as_bytes())?;
        }
        // The sibling staging reservation excludes another cooperating writer.
        // No existing output (even an empty directory or symlink) is reused.
        match fs::symlink_metadata(&final_dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Ok(_) => {
                return Err(format!(
                    "目标「{}」已经存在；未覆盖，请重试。",
                    final_dir.display()
                ))
            }
            Err(e) => return Err(format!("无法核对目标目录「{}」：{e}", final_dir.display())),
        }
        fs::rename(&stage, &final_dir)
            .map_err(|e| format!("无法完成交付目录「{}」：{e}", final_dir.display()))?;
        Ok(Receipt {
            dir: final_dir,
            files: owned.len(),
            data_rows,
            bytes,
        })
    })();
    result.map_err(|e| {
        // Only unlink files created by this transaction. Never recursively
        // remove a directory that could contain a user's unrelated files.
        for path in owned.iter().rev() {
            let _ = fs::remove_file(path);
        }
        match fs::remove_dir(&stage) {
            Ok(()) => format!("{e}。未发布任何分册；请确认目录权限与磁盘空间后重试。"),
            Err(err) => format!(
                "{e}。未发布交付包；临时目录「{}」未清空（{err}）。",
                stage.display()
            ),
        }
    })
}

fn reserve(root: &Path, prefix: &str) -> Result<(PathBuf, PathBuf), String> {
    for _ in 0..16 {
        let mut entropy = [0_u8; 8];
        getrandom::fill(&mut entropy).map_err(|e| format!("无法生成唯一交付目录：{e}"))?;
        let stem = format!(
            "{prefix}-{}-{:016x}",
            super::unix_seconds_now(),
            u64::from_le_bytes(entropy)
        );
        let final_dir = root.join(&stem);
        let stage = root.join(format!(".{stem}.partial"));
        match fs::symlink_metadata(&final_dir) {
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(format!("无法核对交付目录「{}」：{e}", root.display())),
        }
        match fs::create_dir(&stage) {
            Ok(()) => return Ok((stage, final_dir)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "无法在「{}」暂存交付包：{e}。请另选可写目录。",
                    root.display()
                ))
            }
        }
    }
    Err("无法分配独立的交付目录；未覆盖已有文件，请重试。".into())
}
