//! Duplicate strokes can describe a single ungrouped process instrument.
//! Keep every handle and require the same two physical text entities.
use super::*;
use document::entities::Circle;
use document::objects::ObjectType;

#[derive(Default)]
pub(super) struct Overprints {
    grouped: HashSet<Handle>,
    circles: HashMap<[u64; 4], Vec<Handle>>,
}

impl Overprints {
    pub(super) fn new(doc: &Document) -> Self {
        let mut result = Self::default();
        for obj in doc.objects.values() {
            if let ObjectType::Group(group) = obj {
                result.grouped.extend(group.entities.iter().copied());
            }
        }
        for entity in doc.model_space_entities() {
            if let EntityType::Circle(c) = entity {
                result
                    .circles
                    .entry(key(c))
                    .or_default()
                    .push(c.common.handle);
            }
        }
        result
    }

    // On a subsequent promotion only the primary circle carries our own
    // author record. It may be ignored solely for an already recorded pair.
    fn remembered_pair(
        doc: &Document,
        owner: Handle,
        other: Handle,
        top: Handle,
        bottom: Handle,
    ) -> bool {
        let Some(auth) = crate::pid::persist::PidAuthor::load(doc, owner) else {
            return false;
        };
        if auth.type_code != "INSTRUMENT" {
            return false;
        }
        let Ok(p) = serde_json::from_str::<serde_json::Value>(&auth.props) else {
            return false;
        };
        let handles = |key: &str| {
            p.get(key)?
                .as_str()?
                .split(',')
                .map(crate::pid::topology::parse_handle)
                .collect::<Option<Vec<_>>>()
        };
        p.get("_source").and_then(|v| v.as_str()) == Some("convert:dxf")
            && handles("_member_handles").is_some_and(|h| {
                h.len() == 4 && [owner, other, top, bottom].iter().all(|v| h.contains(v))
            })
            && handles("_tag_handles").is_some_and(|h| h == [top, bottom])
    }

    fn plain(&self, doc: &Document, h: Handle) -> bool {
        let Some(ent) = doc.get_entity(h) else {
            return false;
        };
        let common = ent.common();
        !self.grouped.contains(&h)
            && !common.invisible
            && common.extended_data.is_empty()
            && common.extended_data.raw_dwg_eed.is_empty()
            && common.reactors.is_empty()
            && common.xdictionary_handle.is_none()
            && !common.has_ds_data
            && common.graphic_data.is_none()
            && common.r12_metadata.is_none()
    }

    pub(super) fn twin(&self, doc: &Document, ring: &Circle, handles: &[Handle]) -> Option<Handle> {
        let &[first, second] = self.circles.get(&key(ring))?.as_slice() else {
            return None;
        };
        let &[owner, top, bottom] = handles else {
            return None;
        };
        if owner != ring.common.handle || top == bottom || first == second {
            return None;
        }
        let other = if first == owner { second } else { first };
        let EntityType::Circle(copy) = doc.get_entity(other)? else {
            return None;
        };
        // Compare the entire logical CAD record, ignoring only the entity ID.
        let mut normalized = copy.clone();
        normalized.common.handle = owner;
        if !self.plain(doc, other) {
            return None;
        }
        if normalized != *ring || !self.plain(doc, owner) {
            if !Self::remembered_pair(doc, owner, other, top, bottom)
                || self.grouped.contains(&owner)
            {
                return None;
            }
            let mut original = ring.clone();
            original
                .common
                .extended_data
                .remove_record(crate::pid::persist::PID_AUTHOR_APP);
            if original != normalized {
                return None;
            }
        }
        for h in [top, bottom] {
            let EntityType::Text(text) = doc.get_entity(h)? else {
                return None;
            };
            if !self.plain(doc, h)
                || text.common.owner_handle != ring.common.owner_handle
                || text.common.layer != ring.common.layer
                || text.insertion_point.z != ring.center.z
            {
                return None;
            }
        }
        Some(other)
    }
}

fn key(ring: &Circle) -> [u64; 4] {
    [
        ring.center.x.to_bits(),
        ring.center.y.to_bits(),
        ring.center.z.to_bits(),
        ring.radius.to_bits(),
    ]
}
