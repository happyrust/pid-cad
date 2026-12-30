//! Extra words for desktop browsing only. The mapping filter keeps the original fields.
use std::sync::OnceLock;

const TERMS: &str = include_str!("../../../scripts/issue194/search_terms.tsv");

#[derive(Debug, Default)]
pub(super) struct DirectoryTerms {
    pub(super) aliases: String,
    extra: String,
}

impl DirectoryTerms {
    pub(super) fn new(path: &str, role: &str) -> Self {
        let category = match path.split('/').next() {
            Some("Piping") => "管道",
            Some("Equipment") => "设备",
            Some("Equipment Components") => "设备部件",
            Some("Instrumentation") => "仪表",
            Some("Design") => "设计",
            _ => "",
        };
        let usage = match role {
            "element" => "元件",
            "annotation" => "注释",
            "connector" => "页间连接符",
            "label_template" => "标签模板",
            "line_style" => "线型",
            "placeholder" => "空占位",
            _ => "",
        };
        // Match catalogue.py on the filename stem. Never trim the actual source path.
        static PHRASES: OnceLock<Vec<(String, &str)>> = OnceLock::new();
        let phrases = PHRASES.get_or_init(|| {
            TERMS
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .map(|(phrase, words)| (phrase.to_lowercase(), words))
                .collect()
        });
        let file = path.rsplit('/').next().unwrap_or_default();
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let name = stem
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let aliases = phrases
            .iter()
            .filter_map(|(phrase, words)| name.contains(phrase).then_some(*words))
            .collect::<Vec<_>>()
            .join(" ");
        let windows = path.replace('/', "\\");
        let extra = format!("{category}\n{usage}\n{windows}\n{aliases}").to_lowercase();
        Self { aliases, extra }
    }

    pub(super) fn matches(&self, original: &str, lower_query: &str) -> bool {
        original.contains(lower_query) || self.extra.contains(lower_query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_key(
        path: &str,
        title: &str,
        code: &str,
        role: &str,
        kind: &str,
    ) -> impl Fn(&str) -> bool {
        let original = format!("{path} {title} {code} {role} {kind}").to_lowercase();
        let terms = DirectoryTerms::new(path, role);
        assert!(terms.aliases.is_empty() || terms.matches("", &terms.aliases.to_lowercase()));
        move |q| terms.matches(&original, q)
    }

    #[test]
    fn desktop_finds_alias_without_renaming_the_entry() {
        let path = "Piping/Valves/ Gate Valve Type 2.sym";
        let title = "原目录名称";
        let key = search_key(path, title, "Ab42", "element", "VALVE_GATE");
        for term in [
            "闸板阀",
            "闸阀",
            "管道",
            "元件",
            "ab42",
            "gate valve",
            "valve_gate",
            "element",
            "原目录名称",
            "piping/valves/ gate",
            r"piping\valves\ gate",
        ] {
            assert!(key(term), "missing {term}");
        }
        for term in [
            "截止阀",
            "逆止阀",
            "piping/valves/gate",
            r"piping\valves\gate",
        ] {
            assert!(!key(term), "unexpected {term}");
        }
    }

    #[test]
    fn categories_and_roles_match_the_offline_catalogue() {
        for (path, role, category, usage) in [
            ("Design/Note.sym", "annotation", "设计", "注释"),
            ("Equipment/Pump.sym", "element", "设备", "元件"),
            (
                "Equipment Components/A.sym",
                "placeholder",
                "设备部件",
                "空占位",
            ),
            ("Piping/Line.sym", "line_style", "管道", "线型"),
            ("Instrumentation/OPC.sym", "connector", "仪表", "页间连接符"),
            ("Piping/Tag.sym", "label_template", "管道", "标签模板"),
        ] {
            let key = search_key(path, "示例", "", role, "");
            assert!(key(category) && key(usage), "{role}");
        }
    }

    #[test]
    fn alias_source_is_the_filename_stem_alone() {
        let key = search_key(
            "Piping/Gate Valve/  cHEck   VALVE.sym",
            "Ball Valve",
            "PT",
            "element",
            "FITTING",
        );
        assert!(key("逆止阀") && key("止回阀"));
        for alias in ["闸板阀", "球阀", "压力变送器"] {
            assert!(!key(alias), "{alias}");
        }
        assert!(key("piping/gate valve/  check   valve.sym"));
    }

    #[test]
    fn all_offline_aliases_are_searchable() {
        let mut seen = std::collections::BTreeSet::new();
        for line in TERMS.lines() {
            let (phrase, aliases) = line.split_once('\t').expect("missing TSV separator");
            assert!(!phrase.is_empty() && !aliases.is_empty() && !aliases.contains('\t'));
            assert!(seen.insert(phrase.to_lowercase()));
            let path = format!("Piping/ {} 1.sym", phrase.to_uppercase());
            let key = search_key(&path, "示例", "", "element", "");
            assert!(key(&aliases.to_lowercase()), "{phrase}");
        }
        assert!(!seen.is_empty());
    }
}
