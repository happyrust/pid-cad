//! Independent desktop profiles. Opening a profile is read-only; the bytes observed at
//! startup are also the precondition for replacing it (including the first, missing file).
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::PidShell;

pub(super) trait Profile: Serialize + DeserializeOwned {
    const FILENAME: &'static str;
    fn validate(&self) -> Result<(), String>;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<T> {
    version: u32,
    settings: T,
}

#[derive(Debug, Default)]
pub(super) struct LocalFile {
    path: Option<PathBuf>,
    previous: Option<Vec<u8>>,
    blocked: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
fn current(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::symlink_metadata(path) {
        Ok(info) if info.file_type().is_file() => {
            std::fs::read(path).map(Some).map_err(|e| e.to_string())
        }
        Ok(_) => Err("目标不是普通配置文件".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

impl LocalFile {
    pub(super) fn open<T: Profile>(dir: Option<&Path>) -> (Self, Result<Option<T>, String>) {
        let path = dir.map(|d| d.join(T::FILENAME));
        let mut file = Self {
            path,
            ..Default::default()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let result = if let Some(path) = file.path.as_deref() {
            (|| {
                let Some(bytes) = current(path)? else { return Ok(None) };
                let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                if raw.get("version").and_then(|n| n.as_u64()) != Some(1) {
                    return Err("缺少版本号或配置版本不受支持".into());
                }
                let doc: Document<T> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                doc.settings.validate()?;
                file.previous = Some(bytes);
                Ok(Some(doc.settings))
            })().map_err(|e: String| format!("无法读取 {}：{e}。已使用内置默认值，原文件不会被覆盖；请备份并修正或移走该文件后重启。", path.display()))
        } else {
            Err(
                "未找到可用的本地配置目录；当前使用内置默认值。请在桌面版检查用户配置目录后重启。"
                    .into(),
            )
        };
        #[cfg(target_arch = "wasm32")]
        let result: Result<Option<T>, String> =
            Err("网页版不写入本地配置，当前使用内置默认值；请在桌面版保存。".into());
        file.blocked = result.as_ref().err().cloned();
        (file, result)
    }

    pub(super) fn save<T: Profile>(&mut self, settings: &T) -> Result<(), String> {
        if let Some(reason) = &self.blocked {
            return Err(reason.clone());
        }
        settings.validate()?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::{fs, io::Write};
            let path = self
                .path
                .as_deref()
                .ok_or("未找到本地配置目录；请在桌面版重试。")?;
            let mut bytes = serde_json::to_vec_pretty(&Document {
                version: 1,
                settings,
            })
            .map_err(|e| e.to_string())?;
            bytes.push(b'\n');
            // create_new serializes AutoPID writers. Never truncate somebody else's pending save.
            let temp = path.with_extension("json.pending");
            let save = || -> Result<(), String> {
                fs::create_dir_all(path.parent().expect("profile has a parent"))
                    .map_err(|e| e.to_string())?;
                let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&temp)
                    .map_err(|e| format!("{e}；若有其他窗口正在保存请稍后重试。若已关闭全部窗口，检查并备份遗留的 {}", temp.display()))?;
                let mut moved = false;
                let result = (|| {
                    out.write_all(&bytes)
                        .and_then(|()| out.sync_all())
                        .map_err(|e| e.to_string())?;
                    drop(out);
                    if current(path)? != self.previous {
                        return Err("文件已被其他窗口或编辑器更改；请重启以读取新内容".into());
                    }
                    if self.previous.is_some() {
                        if fs::metadata(path)
                            .map_err(|e| e.to_string())?
                            .permissions()
                            .readonly()
                        {
                            return Err("配置文件只读；请检查写入权限".into());
                        }
                        fs::rename(&temp, path).map_err(|e| e.to_string())?;
                        moved = true;
                    } else {
                        // First install must not overwrite a file created since the last check.
                        match fs::hard_link(&temp, path) {
                            Ok(()) => {}
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::PermissionDenied
                                        | std::io::ErrorKind::Unsupported
                                ) =>
                            {
                                let mut dst = fs::OpenOptions::new()
                                    .write(true)
                                    .create_new(true)
                                    .open(path)
                                    .map_err(|err| err.to_string())?;
                                if let Err(err) = dst.write_all(&bytes).and_then(|()| dst.sync_all()) {
                                    drop(dst);
                                    let _ = fs::remove_file(path);
                                    return Err(err.to_string());
                                }
                            }
                            Err(e) => return Err(e.to_string()),
                        }
                    }
                    Ok(())
                })();
                if !moved {
                    let _ = fs::remove_file(&temp);
                }
                result
            };
            save().map_err(|e| {
                format!("未保存 {}：{e}。已有配置未被本次操作覆盖。", path.display())
            })?;
            self.previous = Some(bytes);
            Ok(())
        }
        #[cfg(target_arch = "wasm32")]
        Err("网页版不写入本地配置；请在桌面版保存。".into())
    }
}

impl PidShell {
    pub(in crate::app) fn with_local_settings() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let dir = crate::config::config_dir().map(|d| d.join("AutoPID"));
        // Each independently constructed test app starts clean, even inside the process-wide
        // scratch config. Restart tests explicitly inject the same directory into both launches.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let dir = dir.map(|d| {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            d.join(format!("app-{}", NEXT.fetch_add(1, Ordering::Relaxed)))
        });
        #[cfg(target_arch = "wasm32")]
        let dir: Option<PathBuf> = None;
        Self::with_local_settings_at(dir.as_deref())
    }

    fn with_local_settings_at(dir: Option<&Path>) -> Self {
        let mut shell = Self::default();
        #[cfg(not(target_arch = "wasm32"))]
        shell.batch_convert.restore_history(dir);
        shell.assets_studio.restore_custom(dir);
        shell.asset_frames.restore(dir, &mut shell.editor);
        shell.tag_rules.restore(dir, &mut shell.properties);
        #[cfg(not(target_arch = "wasm32"))]
        {
            shell.appearance = super::appearance::Appearance::open(dir);
        }
        shell
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "local_settings_tests.rs"]
mod tests;
