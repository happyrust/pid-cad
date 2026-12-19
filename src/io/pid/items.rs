// The plant items a drawing states for its own graphics: what each placed symbol stands for, read off the file with nothing published beside it.

use pid_parse::publish::pid_load::{
    load_publish_from_reader, PidLoadError, PidPublishItem, PidPublishRepresentation,
};

use super::*;

/// One plant item as the drawing file states it: what a placed symbol
/// stands for.
///
/// SmartPlant keeps a symbol's type and tag in its database, not on the
/// graphic, and the drawing file carries a copy of the item behind each
/// graphic: one `P&IDAttributes` row an item, and the graphic that draws
/// it. `pid-parse` reads that copy (`load_publish_from_reader`, the reader the
/// backup panel's item tree uses). Measured on the 53 sheets of the plant
/// test data with pid-parse `96ee00c`, it named the same item as the
/// database for every placement the database has one for -- 9,218 of 9,225
/// (plan 2026-11-20-pid-symbol-identity, SPEC section 2.2). The library
/// `Cargo.toml` pins now, `a85fa10`, gives no representation to a symbol
/// that stands for a pipe run -- the gap drawn where two lines cross -- and
/// the three of those in the plant name no item here, which leaves 9,215.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SheetItem {
    /// The item's id (`ModelID`), spelt as the file spells it.
    pub(super) uid: String,
    /// What kind of item SmartPlant holds it as: `PipingComp`, `Instrument`,
    /// `Vessel`, ...
    pub(super) item_type: String,
    /// The class the item is published as -- `PIDPipingComponent`,
    /// `PIDInstrument`, ... -- where the file decides one. An off-page
    /// connector has none.
    pub(super) class: Option<&'static str>,
    /// The name the file gives the item (`IObject.Name`), where it gives
    /// one; never blank. For most items that have one it is the tag; but
    /// the file names fewer items than the plant database tags, and a few
    /// differently (SPEC section 2.2), so a tag taken from here says so
    /// (`tag_source=file`).
    pub(super) name: Option<String>,
}

impl SheetItem {
    /// The item as its row of the file states it. Its name is the
    /// `IObject.Name` attribute less the blanks around it, and a blank name
    /// is no name.
    fn of(item: &PidPublishItem) -> Self {
        let name = item
            .attributes
            .iter()
            .find(|attribute| attribute.interface == "IObject" && attribute.name == "Name")
            .map(|attribute| attribute.value.trim())
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        Self {
            uid: item.uid.clone(),
            item_type: item.model_item_type.clone(),
            class: item.class,
            name,
        }
    }
}

/// The plant items of one sheet, by the graphic that draws each.
#[derive(Debug, Default)]
pub(super) struct SheetItems {
    by_graphic: HashMap<u32, SheetItem>,
    drawing_uid: Option<String>,
    representations: HashMap<u32, Option<String>>,
}

impl SheetItems {
    /// The items the `.pid` at `path` states for its graphics. A file the
    /// reader gives nothing for -- one that states no drawing number, one
    /// that will not open a second time -- is still a drawing: it imports
    /// with no item on any symbol, and the log says why.
    pub(super) fn read(path: &Path) -> Self {
        // Read once so a concurrent replacement cannot join one drawing's
        // representations to the next version's attribute stream.
        let Ok(bytes) = std::fs::read(path) else {
            log::info!("{}: cannot read plant items", path.display());
            return Self::default();
        };
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match load_publish_from_reader(std::io::Cursor::new(&bytes), name) {
            Ok(drawing) => {
                let mut items = Self::of(&drawing.items, &drawing.representations);
                items.drawing_uid =
                    Some(drawing.drawing_uid.clone()).filter(|s| !s.trim().is_empty());
                // The native publish reader builds names from smart labels.
                // A generated drawing can also state ItemTag on its own symbol row.
                if !items.by_graphic.is_empty() {
                    if let Ok(pkg) = pid_parse::PidPackage::from_bytes(&bytes) {
                        if let Some(stream) = pkg.get_stream("/Unclustered Dynamic Attributes") {
                            items.fill_stated_tags(
                                &drawing.drawing_uid,
                                &drawing.representations,
                                &stream.data,
                            );
                        }
                    }
                }
                items
            }
            Err(error) => {
                let why = match &error {
                    PidLoadError::NoDrawing => "it states no drawing number".to_string(),
                    PidLoadError::Io(error) => error.to_string(),
                };
                log::info!(
                    "{}: the drawing's own plant items were not read ({why}); its symbols state no type and no tag",
                    path.display()
                );
                Self::default()
            }
        }
    }

    fn fill_stated_tags(
        &mut self,
        drawing: &str,
        representations: &[PidPublishRepresentation],
        bytes: &[u8],
    ) {
        use pid_parse::parsers::{
            attribute_rows::decode_attribute_row,
            sheet_records::{parse_live_psm_header, SheetChain},
        };
        let mut expected = HashMap::new();
        for r in representations {
            expected
                .entry(r.graphic_oid)
                .and_modify(|uid| *uid = None)
                .or_insert(Some(r.uid.as_str()));
        }
        let mut tags: HashMap<u32, Option<String>> = HashMap::new();
        let chain = SheetChain::walk(bytes);
        if chain.end != chain.len
            || chain.stop.is_some()
            || chain.magic != Some(pid_parse::parsers::sheet_records::SHEET_STREAM_MAGIC)
        {
            return;
        }
        for at in chain.starts {
            let Some(header) = parse_live_psm_header(bytes, at) else {
                continue;
            };
            if header.type_code != 0x89 {
                continue;
            }
            let Some(row) = bytes
                .get(
                    header.body_start
                        ..header
                            .body_start
                            .saturating_add(header.bytes_to_follow as usize),
                )
                .and_then(decode_attribute_row)
            else {
                continue;
            };
            if row.class != "P&IDAttributes" || row.text("DrawingItemType") != Some("Symbol") {
                continue;
            }
            let Some(item) = self.by_graphic.get(&row.described) else {
                continue;
            };
            let trusted = row.text("DrawingNo") == Some(drawing)
                && row.text("ModelID") == Some(item.uid.as_str())
                && expected
                    .get(&row.described)
                    .copied()
                    .flatten()
                    .is_some_and(|uid| !uid.is_empty() && row.text("DrawingID") == Some(uid))
                && row.text("ModelItemType") == Some(item.item_type.as_str());
            let tag = row
                .text("ItemTag")
                .map(str::trim)
                .filter(|v| trusted && !v.is_empty())
                .map(str::to_owned);
            tags.entry(row.described)
                .and_modify(|v| *v = None)
                .or_insert(tag);
        }
        for (oid, tag) in tags {
            if let Some(item) = self.by_graphic.get_mut(&oid) {
                if item.name.is_none() {
                    item.name = tag;
                }
            }
        }
    }

    /// The table of what the file states: each representation's graphic
    /// against the item it draws. A representation that names no item -- a
    /// branch point drawn on a run -- or an item the file has no row for is
    /// left out. The first representation of a graphic stands.
    pub(super) fn of(
        items: &[PidPublishItem],
        representations: &[PidPublishRepresentation],
    ) -> Self {
        let stated: HashMap<&str, &PidPublishItem> =
            items.iter().map(|item| (item.uid.as_str(), item)).collect();
        let mut by_graphic = HashMap::new();
        for representation in representations {
            let Some(item) = representation
                .item_uid
                .as_deref()
                .and_then(|uid| stated.get(uid))
            else {
                continue;
            };
            by_graphic
                .entry(representation.graphic_oid)
                .or_insert_with(|| SheetItem::of(item));
        }
        let mut ids = HashMap::new();
        for rep in representations {
            ids.entry(rep.graphic_oid)
                .and_modify(|id| *id = None)
                .or_insert_with(|| Some(rep.uid.clone()));
        }
        Self {
            by_graphic,
            representations: ids,
            drawing_uid: None,
        }
    }

    /// The item the graphic `graphic_oid` draws, where the file states one.
    /// Graphic numbers are local to one sheet. Do not let an unrelated
    /// companion override native identities merely by reusing those numbers.
    pub(super) fn accepts_companion(&self, index: &PidSemanticIndex) -> bool {
        let Some(uid) = self.drawing_uid.as_deref() else {
            return true;
        };
        let Some(path) = index.source() else {
            return true;
        };
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let Ok(xml) = std::str::from_utf8(&bytes) else {
            return false;
        };
        let Ok(tree) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')) else {
            return false;
        };
        let stated = tree.root_element().attribute("DocUID");
        self.matches_published(uid, stated, index)
    }

    fn matches_published(&self, uid: &str, stated: Option<&str>, index: &PidSemanticIndex) -> bool {
        if stated.is_some_and(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case(uid)) {
            return false;
        }
        let mut matched = false;
        for object in index.objects() {
            let oid = object.record_oid;
            let Some(expected) = self.representations.get(&oid) else {
                continue;
            };
            if !expected.as_deref().is_some_and(|r| {
                !r.is_empty() && r.eq_ignore_ascii_case(&object.representation_uid)
            }) {
                return false;
            }
            if let (Some(item), Some(owner)) =
                (self.by_graphic.get(&oid), object.owner_uid.as_deref())
            {
                if !item.uid.eq_ignore_ascii_case(owner) {
                    return false;
                }
            }
            matched = true;
        }
        matched
            || self.representations.is_empty()
            || stated.is_some_and(|s| s.trim().eq_ignore_ascii_case(uid))
    }

    pub(super) fn item_of(&self, graphic_oid: u32) -> Option<&SheetItem> {
        self.by_graphic.get(&graphic_oid)
    }

    /// How many graphics the table names an item for.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.by_graphic.len()
    }

    /// A table that states each item of `stated` for the graphic beside it:
    /// what the tests of the entity loop hand it for a file's reading.
    #[cfg(test)]
    pub(super) fn stating(stated: impl IntoIterator<Item = (u32, SheetItem)>) -> Self {
        Self {
            by_graphic: stated.into_iter().collect(),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use pid_parse::publish::pid_load::{PidPublishAttribute, PidValueSource};

    use super::*;

    fn attribute(interface: &'static str, name: &'static str, value: &str) -> PidPublishAttribute {
        PidPublishAttribute {
            interface,
            name,
            value: value.to_string(),
            source: PidValueSource::ClassConstant,
        }
    }

    fn item(
        uid: &str,
        item_type: &str,
        class: Option<&'static str>,
        attributes: Vec<PidPublishAttribute>,
    ) -> PidPublishItem {
        PidPublishItem {
            uid: uid.to_string(),
            model_item_type: item_type.to_string(),
            class,
            attributes,
        }
    }

    fn drawn_by(uid: &str, item_uid: Option<&str>, graphic_oid: u32) -> PidPublishRepresentation {
        PidPublishRepresentation {
            uid: uid.to_string(),
            item_uid: item_uid.map(str::to_string),
            graphic_oid,
        }
    }

    #[test]
    fn an_oid_collision_cannot_bind_a_foreign_companion() {
        let items = SheetItems::of(
            &[item("M", "PipingComp", Some("PIDPipingComponent"), vec![])],
            &[drawn_by("R", Some("M"), 25)],
        );
        let read = |drawing: &str, model: &str, rep: &str| {
            let xml = format!(
                r#"<Container DocUID="{drawing}">
                <PIDPipingComponent><IObject UID="{model}" Name="V-1"/></PIDPipingComponent>
                <PIDRepresentation><IObject UID="{rep}"/><IDrawingRepresentation GraphicOID="25"/></PIDRepresentation>
                <Rel><IRel DefUID="DwgRepresentationComposition" UID1="{model}" UID2="{rep}"/></Rel>
                </Container>"#
            );
            let index = PidSemanticIndex::from_xml(&xml, &pid_parse::PidDocument::default());
            assert_eq!(index.len(), 1);
            items.matches_published("D", Some(drawing), &index)
        };
        assert!(read("D", "M", "R"));
        assert!(!read("X", "M", "R"));
        assert!(!read("D", "X", "R"));
        assert!(!read("D", "M", "X"));
    }

    #[test]
    fn fallback_tag_requires_one_complete_matching_identity() {
        use crate::io::pid_write::encode_freeform_attr_row_record;
        let row = |oid, doc: &str, model: &str, rep: &str, kind: &str| {
            encode_freeform_attr_row_record(
                oid,
                25,
                "P&IDAttributes",
                &[
                    ("DrawingNo", doc),
                    ("ModelID", model),
                    ("DrawingID", rep),
                    ("ModelItemType", kind),
                    ("DrawingItemType", "Symbol"),
                    ("ItemTag", "BV-17"),
                ],
            )
            .unwrap()
        };
        let valid = row(91, "D", "M", "R", "PipingComp");
        let reps = [drawn_by("R", Some("M"), 25)];
        let read = |records: &[Vec<u8>], rs: &[PidPublishRepresentation], extra: bool| {
            let mut data = vec![0; 8];
            data[..4].copy_from_slice(
                &pid_parse::parsers::sheet_records::SHEET_STREAM_MAGIC.to_le_bytes(),
            );
            data[4..8].copy_from_slice(&(records.len() as u32).to_le_bytes());
            for record in records {
                data.extend(record)
            }
            if extra {
                data.push(15)
            }
            let mut items = SheetItems::of(
                &[item("M", "PipingComp", Some("PIDPipingComponent"), vec![])],
                rs,
            );
            items.fill_stated_tags("D", rs, &data);
            items.item_of(25).unwrap().name.clone()
        };
        assert_eq!(
            read(std::slice::from_ref(&valid), &reps, false).as_deref(),
            Some("BV-17")
        );
        for incorrect in [
            row(91, "X", "M", "R", "PipingComp"),
            row(91, "D", "X", "R", "PipingComp"),
            row(91, "D", "M", "X", "PipingComp"),
            row(91, "D", "M", "R", "Equipment"),
        ] {
            assert_eq!(read(&[incorrect], &reps, false), None)
        }
        assert_eq!(
            read(
                &[valid.clone(), row(92, "D", "M", "R", "PipingComp")],
                &reps,
                false
            ),
            None
        );
        assert_eq!(read(std::slice::from_ref(&valid), &reps, true), None);
        assert_eq!(
            read(
                &[valid],
                &[drawn_by("R", Some("M"), 25), drawn_by("S", Some("M"), 25)],
                false
            ),
            None
        );
    }

    /// A graphic is joined to the item its representation names: the item's
    /// id and type as the file spells them, its published class where the
    /// file decides one, and its `IObject.Name` -- trimmed, and none where
    /// it is blank or another interface's `Name`. A representation that
    /// names no item, or one the file has no row for, joins nothing; of two
    /// representations of one graphic the first stands.
    #[test]
    fn a_graphic_is_joined_to_the_item_its_representation_names() {
        let items = [
            item(
                "VALVE-1",
                "PipingComp",
                Some("PIDPipingComponent"),
                vec![
                    attribute("IPipingComponent", "Name", "not the item's name"),
                    attribute("IObject", "Description", "a gate valve"),
                    attribute("IObject", "Name", "  GV-101 "),
                ],
            ),
            item(
                "OPC-1",
                "OPC",
                None,
                vec![attribute("IObject", "Name", "   ")],
            ),
            item("GAUGE-1", "Instrument", Some("PIDInstrument"), Vec::new()),
        ];
        let representations = [
            drawn_by("R1", Some("VALVE-1"), 612),
            drawn_by("R2", Some("OPC-1"), 613),
            drawn_by("R3", Some("GAUGE-1"), 614),
            drawn_by("R4", None, 615),
            drawn_by("R5", Some("NO-SUCH-ITEM"), 616),
            drawn_by("R6", Some("GAUGE-1"), 612),
            drawn_by("R7", Some("VALVE-1"), 617),
        ];
        let table = SheetItems::of(&items, &representations);

        assert_eq!(
            table.item_of(612),
            Some(&SheetItem {
                uid: "VALVE-1".to_string(),
                item_type: "PipingComp".to_string(),
                class: Some("PIDPipingComponent"),
                name: Some("GV-101".to_string()),
            }),
            "the first representation of the graphic, its name trimmed"
        );
        assert_eq!(
            table.item_of(613),
            Some(&SheetItem {
                uid: "OPC-1".to_string(),
                item_type: "OPC".to_string(),
                class: None,
                name: None,
            }),
            "no class, and a blank name is no name"
        );
        assert_eq!(
            table
                .item_of(614)
                .map(|item| (item.uid.as_str(), item.name.as_deref())),
            Some(("GAUGE-1", None)),
            "an item without the attribute has no name"
        );
        assert_eq!(table.item_of(615), None, "a representation of no item");
        assert_eq!(table.item_of(616), None, "an item the file has no row for");
        assert_eq!(
            table.item_of(617).map(|item| item.uid.as_str()),
            Some("VALVE-1"),
            "an item drawn by two graphics answers for both"
        );
        assert_eq!(
            table.item_of(999),
            None,
            "a graphic the file says nothing of"
        );
        assert_eq!(table.len(), 4);
    }

    /// A file the item reader gives nothing for yields an empty table, not
    /// a failure: the drawing still imports.
    #[test]
    fn a_file_the_reader_gives_nothing_for_yields_no_items() {
        let nowhere = std::env::temp_dir().join("ocs-no-such-drawing-7f3a91.pid");
        assert!(!nowhere.exists());
        let table = SheetItems::read(&nowhere);
        assert_eq!(table.len(), 0);
        assert_eq!(table.item_of(612), None);
    }
}
