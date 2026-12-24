//! Read the selected project's #273 catalogue, or an independently pinned
//! #183 offline source inventory. Neither mode searches other projects.
use super::index::symbol_key;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Catalogue {
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    sha256: String,
    role: String,
}

#[derive(Deserialize)]
struct Inventory {
    paths: BTreeMap<String, String>,
}

pub(super) struct SymbolLock(BTreeMap<String, String>);

impl SymbolLock {
    fn read(path: &Path, digest: &str) -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(path).map_err(|_| "无法读取项目符号清册。")?;
        if format!("{:x}", Sha256::digest(&bytes)) != digest.to_ascii_lowercase() {
            return Err("项目符号清册版本不符。".into());
        }
        Ok(bytes)
    }

    pub(super) fn selected(_dir: &Path) -> Result<Self, String> {
        #[cfg(test)]
        if let Some((root, digest)) = super::fixtures::selected() {
            if root.canonicalize().as_deref().ok() == Some(_dir) {
                return Self::offline(&root.join("catalogue.json"), &digest);
            }
        }
        let project = std::env::var_os("OCS_PID_SYM_PROJECT");
        let file = std::env::var_os("OCS_PID_SYM_LOCK");
        let revision = std::env::var("OCS_PID_SYM_LOCK_SHA256").ok();
        match (project, file, revision) {
            (Some(dir), None, None) => {
                let dir = PathBuf::from(dir);
                let library = crate::pid::engineering::resolve(&dir)
                    .map_err(|_| "项目符号库锁版校验失败。")?
                    .ok_or("项目尚未锁定符号库。")?;
                let pin = library.catalogue().ok_or("缺少项目符号清册。")?;
                let file = dir
                    .join(".autopid-libraries")
                    .join(format!("{}.json", pin.revision));
                let raw = Self::read(&file, &pin.revision)?;
                let catalog: Catalogue =
                    serde_json::from_slice(&raw).map_err(|_| "项目符号清册格式无效。")?;
                Self::from_entries(
                    catalog
                        .entries
                        .into_iter()
                        .filter(|e| e.role != "placeholder")
                        .map(|e| (e.path, e.sha256)),
                )
            }
            (None, Some(path), Some(digest)) => Self::offline(Path::new(&path), &digest),
            _ => Err("请指定唯一的项目符号库锁版依据，或提供已核实的清单和摘要。".into()),
        }
    }

    fn offline(path: &Path, digest: &str) -> Result<Self, String> {
        let raw = Self::read(path, digest)?;
        let inventory: Inventory =
            serde_json::from_slice(&raw).map_err(|_| "项目符号清单格式无效。")?;
        Self::from_entries(inventory.paths)
    }

    fn from_entries(entries: impl IntoIterator<Item = (String, String)>) -> Result<Self, String> {
        let mut map = BTreeMap::new();
        for (name, digest) in entries {
            if digest.len() != 64
                || !digest.bytes().all(|b| b.is_ascii_hexdigit())
                || map.insert(symbol_key(&name), digest).is_some()
            {
                return Err("符号路径重复或摘要无效。".into());
            }
        }
        Ok(Self(map))
    }

    pub(super) fn verify(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let expected = self.0.get(key).ok_or("项目符号不在锁定清册中。")?;
        if !expected.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes))) {
            return Err("项目符号与锁定版本不同。".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_name_alone_cannot_authorize_a_different_body() {
        let digest = format!("{:x}", Sha256::digest(b"approved"));
        let key = symbol_key("Piping/Valve.sym");
        let lock = SymbolLock::from_entries([("Piping/Valve.sym".into(), digest.clone())]).unwrap();
        assert!(lock.verify(&key, b"approved").is_ok());
        assert!(lock.verify(&key, b"changed").is_err());
        assert!(lock.verify("OTHER.SYM", b"approved").is_err());
        assert!(SymbolLock::from_entries([
            ("Piping/Valve.sym".into(), digest.clone()),
            (r"PIPING\VALVE.SYM".into(), digest),
        ])
        .is_err());
        assert!(SymbolLock::from_entries([("a.sym".into(), "short".into())]).is_err());
    }
}
