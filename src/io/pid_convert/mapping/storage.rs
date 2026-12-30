//! The user owns both files. Never silently adopt a different project or schema.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Draft {
    pub choice: Option<Target>,
    pub intent: String,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct File {
    pub version: u32,
    pub book: Book,
    #[serde(default)]
    pub drafts: BTreeMap<String, Draft>,
    #[serde(default)]
    pub rules: BTreeMap<String, Target>,
    #[serde(default)]
    pub history: Vec<Book>,
    #[serde(default, skip_serializing_if = "workshop::Workshop::is_empty")]
    pub workshop: workshop::Workshop,
}
impl Default for File {
    fn default() -> Self {
        Self {
            version: 1,
            book: Book::default(),
            drafts: BTreeMap::new(),
            rules: BTreeMap::new(),
            history: Vec::new(),
            workshop: workshop::Workshop::default(),
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Store {
    pub path: PathBuf,
    pub stamp: Option<String>,
    pub data: File,
}
impl Store {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let mut st = Self {
            path,
            ..Self::default()
        };
        match fs::read(&st.path) {
            Ok(buf) => {
                let data: File = serde_json::from_slice(&buf)
                    .map_err(|_| "映射文件损坏，保留原文件，请选择有效版本")?;
                if data.version != 1 {
                    return Err("映射文件版本不支持，请保留原件".into());
                }
                data.workshop
                    .validate(st.path.parent().ok_or("缺少项目目录")?)?;
                st.stamp = Some(digest(buf));
                st.data = data;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("映射文件无法读取 · {e}")),
        }
        Ok(st)
    }
    pub fn check_version(&self) -> Result<(), String> {
        if self.path.as_os_str().is_empty() {
            return Err("请重新加载映射文件".into());
        }
        let current = match fs::read(&self.path) {
            Ok(bytes) => Some(digest(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("映射文件无法读取 · {e}")),
        };
        if current != self.stamp {
            return Err("映射已由其他窗口修改，请重新加载".into());
        }
        Ok(())
    }
    pub fn save(&mut self, next: File) -> Result<(), String> {
        next.workshop
            .validate(self.path.parent().ok_or("缺少项目目录")?)?;
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        let temp = self.path.with_extension("json.writing");
        let mut output = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
            .map_err(|e| format!("无法创建映射临时文件，请检查目录写权限或并行保存 · {e}"))?;
        let result = (|| {
            output
                .write_all(&bytes)
                .and_then(|_| output.sync_all())
                .map_err(|e| e.to_string())?;
            drop(output);
            self.check_version()?;
            fs::rename(&temp, &self.path).map_err(|e| e.to_string())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            return result;
        }
        self.stamp = Some(digest(bytes));
        self.data = next;
        Ok(())
    }
}
pub fn project_root(rows: &[Source]) -> Option<PathBuf> {
    let dir = rows.first()?.path.parent()?;
    if dir.parent().is_none() || !rows.iter().all(|s| s.path.parent() == Some(dir)) {
        return None;
    }
    let marker = dir.join(crate::pid::master_data::PROJECT_FILE);
    crate::pid::master_data::read_project_file(&marker)
        .ok()
        .flatten()?;
    Some(dir.into())
}
fn field(value: &str) -> String {
    let guard = if value.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", value.replace('"', "\"\""))
}
pub fn missing_csv(rows: &[Source], book: &Book, lib: &SymbolLibrary, ts: &[Target]) -> String {
    let mut csv =
        String::from("\u{feff}图纸,源符号,位号,位置X,位置Y,源编号,意向元件,原因,图纸数,实例数\r\n");
    let mut missing: Vec<_> = rows
        .iter()
        .filter(|s| {
            !s.is_text()
                && s.valve_hold.is_none()
                && book.stale_reason(s).is_none()
                && matches!(status(s, book.get(s), lib, ts), "待补库" | "待复核")
        })
        .collect();
    let mut groups = BTreeMap::<_, (std::collections::BTreeSet<&Path>, usize)>::new();
    // Only count eligible occurrences, including when an unreported peer
    // is the other claimant to a tag or to a text handle.
    let conflicts = workshop::conflicts(rows);
    missing.retain(|s| {
        !s.ignored
            && s.valve_hold.is_none()
            && !s.tag.trim().is_empty()
            && (s.class != "PIDPipingComponent" || !s.labels.is_empty())
            && !conflicts.contains(&s.id())
            && !matches!(book.get(s).map(|d| &d.choice), Some(Choice::ReviewAgain))
    });
    for s in &missing {
        let g = groups.entry(s.group()).or_default();
        g.0.insert(&s.path);
        g.1 += 1;
    }
    for s in missing {
        let (want, reason) = match book.get(s).map(|d| &d.choice) {
            Some(Choice::Missing { intent, reason }) => (intent.as_str(), reason.as_str()),
            _ => (&*s.family, "尚无匹配元件"),
        };
        let g = &groups[&s.group()];
        let filename = s.path.file_name().unwrap_or_default().to_string_lossy();
        csv.push_str(&format!(
            "{},{},{},{:.4},{:.4},{:X},{},{},{},{}\r\n",
            field(&filename),
            field(&s.name),
            field(&s.tag),
            s.at.0,
            s.at.1,
            s.handle,
            field(want),
            field(reason),
            g.0.len(),
            g.1
        ));
    }
    csv
}

// Only explicitly saved project choices can be reused across source revisions.
pub fn reusable_rules(
    rows: &[Source],
    file: &File,
    lib: &SymbolLibrary,
    catalogue: &[Target],
) -> Vec<(String, Target)> {
    let mut hits = BTreeMap::new();
    for source in rows {
        let group = source.group();
        if source.is_text() || source.ignored || source.mirrored || hits.contains_key(&group) {
            continue;
        }
        if let Some(t) = file.rules.get(&group) {
            let d = Decision {
                group: group.clone(),
                choice: Choice::Bound(t.clone()),
                exception: false,
                reason: String::new(),
            };
            if validate(source, &d, lib, catalogue).is_ok() {
                hits.insert(group, t.clone());
            }
        }
    }
    hits.into_iter().collect()
}
