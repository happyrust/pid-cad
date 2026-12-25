//! A small, isolated native library for tests that exercise placement and layout.
use super::records::encode_igline2d_record;
use pid_parse::{PidDocument, PidPackage, PidWriter, WritePlan};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

thread_local! {
    static ACTIVE: std::cell::RefCell<Option<(PathBuf, String)>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn selected() -> Option<(PathBuf, String)> {
    ACTIVE.with_borrow(Clone::clone)
}

pub(crate) struct SymbolFixtures(pub PathBuf);

impl SymbolFixtures {
    pub(crate) fn new(paths: &[&str]) -> Self {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!("pid-symbols-{:x}", u64::from_le_bytes(nonce)));
        std::fs::create_dir(&dir).unwrap();
        let mut package = PidPackage::new(None, BTreeMap::new(), PidDocument::default());
        let mut root = 0x6c90_f544u32.to_le_bytes().to_vec();
        root.extend_from_slice(&0u32.to_le_bytes());
        package.replace_stream("/PSMcluster0", root.clone());
        root[4..8].copy_from_slice(&2u32.to_le_bytes());
        for (oid, a, b) in [
            (20, (-0.002, -0.002), (0.002, 0.0)),
            (21, (0.002, 0.0), (-0.002, 0.002)),
        ] {
            let mut line = encode_igline2d_record(oid, 8, 1, a, b).unwrap();
            line[10..14].copy_from_slice(&6u32.to_le_bytes());
            root.extend(line);
        }
        package.replace_stream("/Sheet6", root);
        let bytes = PidWriter::write_to_bytes(&package, &WritePlan::default()).unwrap();
        let mut entries = BTreeMap::new();
        for name in paths {
            let rel = name.trim_start_matches(['/', '\\']).replace('\\', "/");
            assert!(!rel.contains(':') && !rel.split('/').any(|p| matches!(p, "." | ".." | "")));
            let file = dir.join(&rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, &bytes).unwrap();
            entries.insert(rel, format!("{:x}", Sha256::digest(&bytes)));
        }
        let data = serde_json::to_vec(&serde_json::json!({"paths":entries})).unwrap();
        std::fs::write(dir.join("catalogue.json"), &data).unwrap();
        let digest = format!("{:x}", Sha256::digest(&data));
        assert!(ACTIVE.replace(Some((dir.clone(), digest))).is_none());
        Self(dir)
    }

    pub(crate) fn mapped() -> Self {
        let mut paths: Vec<_> = crate::io::pid_publish::default_class_map()
            .variants
            .iter()
            .flat_map(|v| v.symbol_paths.iter().map(String::as_str))
            .filter(|p| !p.is_empty() && !p.contains("..") && !p.contains(':'))
            .collect();
        paths.sort_unstable();
        paths.dedup();
        paths.extend([
            r"Equipment\Vessels\Vertical Drum.sym",
            r"Piping\Valves\Ball Valve.sym",
        ]);
        Self::new(&paths)
    }
}

impl Drop for SymbolFixtures {
    fn drop(&mut self) {
        ACTIVE.take();
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
