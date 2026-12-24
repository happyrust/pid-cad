//! Offline project evidence for the reviewed valve references. The catalogue
//! identity, native class and publication variant are independent selectors.
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Deserialize)]
pub struct Profile {
    pub standard: String,
    pub schema: String,
    pub map_software: String,
    pub tool_schema: String,
    pub valves: Vec<ValveType>,
    pub required: Vec<String>,
    pub optional: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct ValveType {
    pub family: String,
    pub kind: String,
    pub component_type: u32,
    pub description: String,
    pub leaf: String,
    pub ports: usize,
    pub default_variant: String,
    pub views: Vec<View>,
}

#[derive(Debug, Deserialize)]
pub struct View {
    pub path: String,
    pub connection_type: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NativeValve {
    pub component_class: u32,
    pub component_subclass: u32,
    pub component_type: u32,
    pub connection_type: u32,
}

pub fn profile() -> &'static Profile {
    static RULES: OnceLock<Profile> = OnceLock::new();
    RULES.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/pid-valve-types.json"))
            .expect("valid offline valve profile")
    })
}

pub fn by_path(path: &str) -> Option<(&'static ValveType, &'static View)> {
    let path = path.replace('\\', "/");
    profile().valves.iter().find_map(|family| {
        family
            .views
            .iter()
            .find(|view| view.path == path)
            .map(|view| (family, view))
    })
}

pub fn by_kind(kind: &str) -> Option<&'static ValveType> {
    profile().valves.iter().find(|v| v.kind == kind)
}

impl NativeValve {
    pub fn validate(&self, path: &str, kind: &str, points: Option<usize>) -> bool {
        by_path(path).is_some_and(|(family, view)| {
            self.component_class == 6
                && self.component_subclass == 1
                && self.component_type == family.component_type
                && kind == family.kind
                && self.connection_type == view.connection_type
                && points == Some(family.ports)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn valve_profile_is_scoped_to_six_distinct_references() {
        let p = profile();
        assert_eq!(p.standard, "default_ansi_si");
        assert_eq!((p.required.len(), p.optional.len()), (15, 5));
        assert_eq!(
            p.required
                .iter()
                .chain(&p.optional)
                .collect::<BTreeSet<_>>()
                .len(),
            20
        );
        assert!(p.optional.iter().any(|f| f == "ModelCode"));
        assert!(p.required.iter().any(|f| f == "NominalDiameter"));
        let mut paths = BTreeSet::new();
        let mut total = 0;
        for family in &p.valves {
            assert_eq!(family.views.len(), 2);
            for view in &family.views {
                assert!(paths.insert(&view.path));
                let mut v = NativeValve {
                    component_class: 6,
                    component_subclass: 1,
                    component_type: family.component_type,
                    connection_type: view.connection_type,
                };
                total += family.ports;
                assert!(v.validate(&view.path, &family.kind, Some(family.ports)));
                assert!(!v.validate(&view.path, "FITTING", Some(family.ports)));
                assert!(!v.validate(&view.path, &family.kind, None));
                assert!(!v.validate(
                    &format!("other/{}", view.path),
                    &family.kind,
                    Some(family.ports)
                ));
                v.connection_type = 10002;
                assert!(!v.validate(&view.path, &family.kind, Some(family.ports)));
            }
        }
        assert_eq!((paths.len(), total), (6, 20));
    }
}
