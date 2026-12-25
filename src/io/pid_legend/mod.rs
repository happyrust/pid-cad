//! P&ID legend recognition: which symbols a sheet places, what each one is,
//! which tag belongs to it -- and the coloured rectangles that show the answer
//! in the drawing.
//!
//! The sheets this was written against (CPECC fire-water / foam / drainage
//! P&IDs exported by TWT) encode a symbol as a block named `$<class>$<id>`,
//! so recognition is first a dictionary lookup on the block name, with the
//! layer prefix (`VALVE_`, `EVALVE_`, ...) as the fallback for an id the
//! dictionary has not met. Symbols that are not blocks -- instrument bubbles,
//! tanks, spray points -- are loose circles, told apart by radius and by the
//! lettering inside them. Nothing here is specific to that family beyond
//! the rules file: [`Rules`] is data (`assets/pid-legend.json`), and a new
//! block id is a new line in it, not new code.
//!
//! A sheet opened from a native `.pid` brings its symbols as block references
//! that already say what they are (`role=symbol` in their `PID_SEMANTICS`
//! record). The block pass leaves those out: they are neither recognised nor
//! reported as blocks the rules lack.
//!
//! A second family (the loading-island sheets) has its symbols exploded into
//! loose strokes. Those are recovered as connected components of short
//! geometry, each reduced to a shape id that is the same for every placement
//! of the same symbol at any rotation or mirror. A component is named by the
//! tag lettered beside it (`BV0301A` says ball valve), or by the shape
//! dictionary in the rules, and otherwise boxed in a colour of its own with
//! the id in the report, so a person can name it with one line of JSON.
//!
//! Tags are paired one-to-one: every symbol class names the shape of tag it
//! takes (`BUV-9999` for a butterfly valve, an `XV` bubble for a motorised
//! valve), the candidates within `radius_mm` are gathered across the whole
//! sheet, and of them as many pairs are made as the candidates allow and, of
//! such pairings, the one with the least total distance ([`match_pairs`]).
//! That is what resolves two valves 9 mm apart both having two `BUV-` tags
//! within reach -- each gets the one it is nearer to, a tag is never handed
//! out twice -- and also a column of loading arms whose tags are each
//! lettered under their own arm and so nearer the middle of the next one:
//! nearest-first would shift the whole column by one, leaving the top arm
//! unnamed and the bottom tag an orphan.
//!
//! Lettering shorter than `tag_min_chars` (four characters unless the rules
//! say otherwise) is never a tag, whichever way it would be read: the lone
//! `S` or `K` inside a spray point says what the symbol is, not which one it
//! is, and a symbol lettered so is not one that lost its tag.
//!
//! The result is drawn as real entities -- a closed polyline rectangle and a
//! one-line label per symbol -- on one layer per class, `PID-LEGEND-<CLASS>`,
//! whose colour is the class colour. Layers give on/off and recolouring for
//! free, and the marked-up sheet survives a DXF export. [`clear`] removes
//! them again.
//!
//! Pipe is traced too ([`pid_pipes`]). The block family supplies `PIPE-*`
//! strokes; the exploded family supplies the long axis runs its symbol pass
//! already separated from symbol geometry. Both are joined into runs between
//! the symbols' connection points (the
//! `POINT`s of a valve block, the insertion point of a block without any,
//! a configured stem endpoint or circular block rim, or the rim of an S / K
//! circle), each run carrying the line number lettered
//! along it, so a symbol knows the lines it sits in. The runs are drawn in
//! with the legend: a polyline along each on `PID-PIPE-<line number>`, one
//! layer per line in a colour of its own, the runs on no numbered line in
//! grey on `PID-PIPE-NONE`, and a small ring wherever a run ends in the air.

mod blocks;
mod exploded;
mod export;
mod groups;
mod legend;
mod manual_groups;
mod outlines;
mod overprint;
mod pairing;
mod report;
mod rules;
mod tags;
pub(crate) mod valve_tags;
mod xdata;

pub use blocks::{guess_units_per_mm, symbol_units_per_mm};
pub use exploded::hash_color;
pub(crate) use exploded::valve_faces::{loose_valve_hold, recovered_arms, straight_stroke};
#[cfg(not(target_arch = "wasm32"))]
pub use export::write as write_export;
pub use export::{
    json_documents_pretty, render as render_export, to_csv, to_json, to_json_document,
    to_json_pretty, ExportFormat, ExportReceipt,
};
pub use groups::plot_groups;
pub use legend::{
    apply, clear, is_legend_layer, is_shape_class, layer_for_class, legend_entities,
    legend_handles, legend_layers, pipe_entities, pipe_layer, pipe_layers,
};
pub use manual_groups::{group_details, GroupDetails};
pub use report::report;
pub use rules::{
    shape_matches, ArrowBoxRule, BlockRule, CircleRule, LabelBubbleRule, LayerPrefixRule,
    ManualGroupRule, OrphanRules, PanelBubbleRule, PortRule, Rules, ShapeRules, TagClassRule,
    TagRule, TagWritten, IGNORE_CLASS,
};
pub use tags::{
    class_for_tag, derive_group_tag, derive_handles_tag, tag_from_lettering, GroupTag, TagClass,
    TagHow, TagRead, TagSource, TAG_NAME_KEY, TAG_SOURCE_KEY,
};
pub use xdata::{attach, attached_handles, purge};

use std::collections::{BTreeMap, HashMap, HashSet};

use document::{Document, EntityType, Handle};

use super::pid_pipes::{self, End, Pipes, Port};
use blocks::{compose_tag, lettering_of, placed_block};
use exploded::{exploded_symbols, BubbleTag, ExplodedExclusions};
use manual_groups::recognise_manual_groups;
use pairing::match_pairs;

/// Every legend layer starts with this; the rest is the class in upper case.
pub const LAYER_PREFIX: &str = "PID-LEGEND-";

/// Layer that unnamed exploded shapes go on; each shape keeps its own colour
/// there (there is no class to give a layer to).
pub const SHAPE_LAYER: &str = "PID-LEGEND-SHAPE";

/// Every pipe layer starts with this; the rest is the line number the runs
/// on it carry (`PID-PIPE-100-FW`), or `NONE`.
pub const PIPE_LAYER_PREFIX: &str = "PID-PIPE-";

/// Layer of the runs on no numbered line.
pub const PIPE_NONE_LAYER: &str = "PID-PIPE-NONE";

/// Colour of [`PIPE_NONE_LAYER`]: grey.
pub const PIPE_NONE_COLOR: [u8; 3] = [128, 128, 128];

/// Class prefix of an exploded shape the dictionary does not name.
pub const SHAPE_CLASS_PREFIX: &str = "shape-";

/// Name of the environment variable that points at a rules file overriding
/// the compiled-in `assets/pid-legend.json`.
pub const RULES_ENV: &str = "OCS_PID_LEGEND_RULES";

const DEFAULT_RULES_JSON: &str = include_str!("../../../assets/pid-legend.json");

/// A model-space extent wider than this is a sheet drawn at 1:100 in
/// hundredths of a millimetre; anything narrower is paper millimetres.
const MODEL_SPACE_SHEET_UNITS: f64 = 5000.0;

/// A block reference whose definition draws nothing (or nothing measurable)
/// still gets a box this many millimetres either side of its insertion point.
const EMPTY_BODY_HALF_MM: f64 = 1.0;

/// Lettering counts as "inside" a circle up to this multiple of its radius:
/// a bubble's two lines of text are justified on the centre but the lower
/// one's anchor sits a little outside a tight circle.
const INNER_TEXT_RADIUS: f64 = 1.15;

/// A motorised valve's bubble may sit a little further away than a tag
/// lettered beside a valve body.
const BUBBLE_RADIUS_FACTOR: f64 = 1.5;

/// A stroke that ends this close to a bubble's rim, paper mm, is drawn to
/// the bubble: a leader starts there.
const BUBBLE_TOUCH_MM: f64 = 0.3;

/// The strokes of an outline meet when their ends are this close, paper mm.
const OUTLINE_JOIN_MM: f64 = 0.2;

/// Grid cell, paper mm, for finding touching strokes.
const COMPONENT_CELL_MM: f64 = 5.0;

/// How many unnamed shapes the report lists before saying "and N more".
const REPORTED_SHAPES: usize = 20;

// ── Recognition ──────────────────────────────────────────────────────────

/// The explicit GROUP that supplied a symbol, when a person overrode the
/// automatic passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupOrigin {
    pub name: String,
    pub tag_source: TagSource,
}

/// One recognised symbol.
#[derive(Debug, Clone)]
pub struct Recognized {
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    /// Centre of the symbol's box, drawing units.
    pub at: (f64, f64),
    /// World-space box of what the symbol draws, drawing units.
    pub bbox: (f64, f64, f64, f64),
    /// Block name, `circle r=<mm>` for a loose circle, `shape <id>` for an
    /// exploded symbol, `outline (<n> entities)` for an arrow-ended box, or
    /// `group <name>` for a manual override.
    pub source: String,
    /// The marked DXF GROUP that owns this symbol, if any.
    pub group: Option<GroupOrigin>,
    /// `false` for a block the dictionary does not know (classified by
    /// layer) and for a shape nothing names.
    pub known: bool,
    /// Lettering found inside a circle or an outline, top line first.
    pub inner_text: Vec<String>,
    pub tag: Option<String>,
    /// Distance from the symbol to its tag, paper mm (0 for an inner tag).
    pub tag_distance_mm: Option<f64>,
    /// Whether this class expects a tag at all.
    pub wants_tag: bool,
    /// Whether the report says where this symbol stands when it got no tag
    /// (`TagRule::report_untagged`).
    pub report_untagged: bool,
    /// Line numbers of the pipe runs at the symbol's connection points,
    /// distinct, sorted. Empty when no pipe reaches it or none is numbered.
    pub lines: Vec<String>,
    /// The entities the symbol is drawn with: the block reference; the
    /// circle and the lettering inside it; the strokes of an exploded shape.
    pub handles: Vec<Handle>,
    /// The lettering the tag was read from, when it stands beside the symbol
    /// rather than inside it (an exploded assembly lists every tag it took).
    /// Empty for an inner tag -- its lettering is in `handles` -- and for a
    /// tag taken over from a bubble, which is a symbol of its own.
    pub tag_handles: Vec<Handle>,
}

/// Lettering that names several tags at once -- `XV-0407A～0409A`,
/// `XV-0407D/0407E`, `LA-0308～0313` -- an interlock or equipment table's
/// way of writing a group, not a tag a symbol could carry. Its members are
/// checked against the symbols' tags: an annotation whose members are all on
/// a symbol is a free cross-check of the sheet; a member no symbol carries is
/// reported as an orphan in its own right.
#[derive(Debug, Clone, PartialEq)]
pub struct RangeAnnotation {
    pub value: String,
    /// The tags it names, in order.
    pub members: Vec<String>,
    /// Those of `members` no symbol carries.
    pub missing: Vec<String>,
}

/// An exploded shape the sheet repeats but nothing names: what the report
/// shows so a person can put it in the dictionary.
#[derive(Debug, Clone)]
pub struct UnknownShape {
    pub id: String,
    /// The shape's id with its size taken out: one symbol drawn 2 mm long on
    /// one sheet and 3.5 mm on the next has two ids and one family. The
    /// dictionary takes either as a key.
    pub family: String,
    pub count: usize,
    /// Width and height of one placement, paper mm.
    pub size_mm: (f64, f64),
    /// Strokes in one placement.
    pub strokes: usize,
    /// Where one placement sits, drawing units.
    pub example_at: (f64, f64),
    /// Lettering near the placements, most frequent first.
    pub nearby: Vec<(String, usize)>,
}

/// A source placement an exception row can select and zoom to.
///
/// These locations are deliberately kept beside the existing report fields
/// rather than replacing them, so command-line and JSON report schemas stay
/// byte-for-byte compatible while the editor gains navigation evidence.
#[derive(Debug, Clone, PartialEq)]
pub struct ExceptionLocation {
    pub value: String,
    pub at: (f64, f64),
    pub bbox: (f64, f64, f64, f64),
    pub handles: Vec<Handle>,
}

#[derive(Debug, Clone, Default)]
pub struct ExceptionLocations {
    pub unknown_blocks: BTreeMap<String, Vec<ExceptionLocation>>,
    pub unknown_shapes: BTreeMap<String, Vec<ExceptionLocation>>,
    pub orphan_tags: BTreeMap<String, Vec<ExceptionLocation>>,
    pub range_annotations: BTreeMap<String, Vec<ExceptionLocation>>,
    pub duplicate_tags: BTreeMap<String, Vec<ExceptionLocation>>,
}

/// What [`recognise`] found on a sheet.
#[derive(Debug, Clone, Default)]
pub struct Recognition {
    pub units_per_mm: f64,
    pub symbols: Vec<Recognized>,
    /// Symbol index -> bubble indices actually selected by the tag matcher.
    /// These are references, not ownership of another symbol's geometry.
    pub tag_bubbles: BTreeMap<usize, Vec<usize>>,
    /// `<block name> on <layer>` -> placements, for ids the rules lack.
    pub unknown_blocks: BTreeMap<String, usize>,
    /// Repeated exploded shapes nothing names, most frequent first.
    pub unknown_shapes: Vec<UnknownShape>,
    /// Class label -> lettering that matched the class's tag shape but no
    /// symbol claimed -- and no range annotation or duplicate accounts for.
    /// A range annotation's missing members are listed here too.
    pub orphan_tags: BTreeMap<String, Vec<String>>,
    /// Class label -> unclaimed lettering that names a group of tags, with
    /// the members checked against the symbols.
    pub range_annotations: BTreeMap<String, Vec<RangeAnnotation>>,
    /// Class label -> unclaimed lettering whose value a symbol already
    /// carries as its tag (a table row), distinct. Empty when the rules say
    /// `orphans.claimed_elsewhere`, which keeps them among the orphans.
    pub duplicate_tags: BTreeMap<String, Vec<String>>,
    /// Pieces of model-space lettering considered.
    pub lettering: usize,
    /// Editor-only source locations for the five exception summaries above.
    /// Serializers intentionally continue to emit the established fields.
    pub exceptions: ExceptionLocations,
    /// The pipe, joined into runs between the symbols (block family).
    pub pipes: Pipes,
}

impl Recognition {
    /// Symbols per (class, label), most frequent first.
    pub fn by_class(&self) -> Vec<((String, String), Vec<&Recognized>)> {
        let mut groups: BTreeMap<(String, String), Vec<&Recognized>> = BTreeMap::new();
        for s in &self.symbols {
            groups
                .entry((s.class.clone(), s.label.clone()))
                .or_default()
                .push(s);
        }
        let mut out: Vec<_> = groups.into_iter().collect();
        out.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

struct Lettering {
    handle: Handle,
    /// The anchor the drawing stores: the alignment point, else the
    /// insertion point. Tags are measured from here and not from the middle
    /// of the lettering: the CPECC sheets start a valve's tag beside the
    /// valve and let it run on towards the next one, so the insertion point
    /// is the end that sits by the valve.
    at: (f64, f64),
    /// Roughly the middle of the lettering. What is written inside a circle
    /// is found by it as well as by the anchor: a seven-digit loop number is
    /// wider than its bubble, and when it is lettered from its left end the
    /// anchor lies outside the circle it is plainly written in.
    mid: (f64, f64),
    /// Which way the lettering reads (a unit vector) and how tall it
    /// stands, for a line of text; a paragraph's box is not read. A line
    /// number is lettered along its pipe, and this is how the pipe pass
    /// tells the pipe from one that crosses beside it.
    reads: Option<((f64, f64), f64)>,
    value: String,
}

/// Recognise the symbols on `doc` with `rules`, at the scale the sheet's
/// symbols are drawn to ([`symbol_units_per_mm`]).
pub fn recognise(doc: &Document, rules: &Rules) -> Recognition {
    recognise_with_units(doc, rules, symbol_units_per_mm(doc))
}

/// [`recognise`] with the drawing-units-per-millimetre given.
pub fn recognise_with_units(doc: &Document, rules: &Rules, units_per_mm: f64) -> Recognition {
    let upm = units_per_mm;
    let radius = rules.radius_mm * upm;
    let mut lettering = lettering_of(doc);
    let mut taken_text = vec![false; lettering.len()];
    let manual = recognise_manual_groups(doc, rules, upm, &lettering, &mut taken_text);
    let excluded_handles = manual.excluded_handles;
    let mut used_circles = manual.circle_handles;
    let mut process_circles = HashSet::new();
    let mut symbols = manual.symbols;
    // The tag rule of each symbol, in `symbols` order, for the pairing pass.
    let mut tag_rules = vec![TagRule::default(); symbols.len()];
    let mut unknown_blocks: BTreeMap<String, usize> = BTreeMap::new();
    let mut exceptions = ExceptionLocations::default();
    // Where pipe can meet each symbol, by index into `symbols`.
    let mut ports = manual.ports;

    // ── block symbols
    for entity in doc.model_space_entities() {
        let EntityType::Insert(insert) = entity else {
            continue;
        };
        if excluded_handles.contains(&insert.common.handle) {
            continue;
        }
        // A symbol the `.pid` importer placed says what it is itself.
        if xdata::is_imported_symbol(insert) {
            continue;
        }
        let name = insert.block_name.as_str();
        if rules.ignore_blocks.iter().any(|n| n == name) {
            continue;
        }
        let port_rule = rules.blocks.get(name).and_then(|rule| rule.port);
        let Some(placed) = placed_block(doc, insert, upm, port_rule) else {
            continue;
        };
        for port in placed.ports {
            ports.push((symbols.len(), port));
        }
        // Tags are measured from the body, not the insertion point: a block
        // whose base point is far from what it draws (the title block, the
        // loading arm) is inserted nowhere near its body.
        let at = placed.at;
        let bbox = placed.bbox;
        let (class, label, color, tag, known) = match rules.blocks.get(name) {
            Some(rule) => (
                rule.class.clone(),
                rule.label.clone(),
                rule.color,
                rule.tag.clone(),
                true,
            ),
            None => {
                let layer = insert.common.layer.as_str();
                let what = format!("{name} on {layer}");
                *unknown_blocks.entry(what.clone()).or_default() += 1;
                exceptions
                    .unknown_blocks
                    .entry(what)
                    .or_default()
                    .push(ExceptionLocation {
                        value: name.to_string(),
                        at,
                        bbox,
                        handles: vec![insert.common.handle],
                    });
                let (class, family) = match rules.layer_fallback(layer) {
                    Some(fallback) => (fallback.class.clone(), fallback.label.clone()),
                    None => ("unknown".to_string(), "未知块".to_string()),
                };
                (
                    class,
                    format!("{family} {name}"),
                    [255, 255, 255],
                    TagRule::default(),
                    false,
                )
            }
        };
        symbols.push(Recognized {
            class,
            label,
            color,
            at,
            bbox,
            source: name.to_string(),
            group: None,
            known,
            inner_text: Vec::new(),
            wants_tag: tag.wants_tag(),
            report_untagged: tag.reports_untagged(),
            lines: Vec::new(),
            tag: None,
            tag_distance_mm: None,
            handles: vec![insert.common.handle],
            tag_handles: Vec::new(),
        });
        tag_rules.push(tag);
    }

    // ── loose circles
    // Straight strokes, for the square a panel-mounted bubble sits in: lines,
    // and the sides of polylines (one family draws the square as two of them).
    let mut lines: Vec<(Handle, (f64, f64), (f64, f64))> = Vec::new();
    for entity in doc.model_space_entities() {
        let handle = entity.common().handle;
        if excluded_handles.contains(&handle) {
            continue;
        }
        match entity {
            EntityType::Line(l) => lines.push((handle, (l.start.x, l.start.y), (l.end.x, l.end.y))),
            EntityType::LwPolyline(p) => {
                let pts: Vec<(f64, f64)> = p
                    .vertices
                    .iter()
                    .map(|v| (v.location.x, v.location.y))
                    .collect();
                lines.extend(pts.windows(2).map(|w| (handle, w[0], w[1])));
                if p.is_closed && pts.len() > 2 {
                    lines.push((handle, pts[pts.len() - 1], pts[0]));
                }
            }
            _ => {}
        }
    }
    // How many straight pieces each of those entities has. A polyline is a
    // bubble's frame when every side of it is; one side of the square next
    // door runs along this bubble's frame too, and is not part of it.
    let mut pieces_of: HashMap<Handle, usize> = HashMap::new();
    for (handle, _, _) in &lines {
        *pieces_of.entry(*handle).or_default() += 1;
    }
    // The square may also be a block reference: one whose body is a box the
    // size of the circle's own, whatever the block is called and whether or
    // not the rules count it a symbol.
    let insert_boxes: Vec<(Handle, (f64, f64, f64, f64))> = doc
        .model_space_entities()
        .filter_map(|entity| {
            let EntityType::Insert(insert) = entity else {
                return None;
            };
            if excluded_handles.contains(&insert.common.handle) || xdata::is_imported_symbol(insert)
            {
                return None;
            }
            placed_block(doc, insert, upm, None).map(|placed| (insert.common.handle, placed.bbox))
        })
        .collect();
    // The strokes that frame a panel-mounted bubble belong to its symbol:
    // they are kept out of the exploded pass, and a stroke ending on a frame
    // is an instrument leader as one ending on a bubble's rim is.
    let mut frame_handles: HashSet<Handle> = HashSet::new();
    let mut frames: Vec<(f64, f64, f64, f64)> = Vec::new();

    // ── arrow-ended boxes: sheet connectors
    let mut outline_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    for rule in &rules.arrow_boxes {
        let join = OUTLINE_JOIN_MM * upm;
        let found = outlines::arrow_boxes(
            &lines,
            join,
            (rule.length_mm[0] * upm, rule.length_mm[1] * upm),
            (rule.height_mm[0] * upm, rule.height_mm[1] * upm),
        );
        for outline in found {
            // One box, one symbol, whichever rule met it first. Two boxes
            // may share a stroke -- one drawn against the next -- and are
            // two symbols.
            let bbox = outline.bbox;
            let near = |a: f64, b: f64| (a - b).abs() <= join;
            if outline_boxes.iter().any(|b| {
                near(b.0, bbox.0) && near(b.1, bbox.1) && near(b.2, bbox.2) && near(b.3, bbox.3)
            }) {
                continue;
            }
            outline_boxes.push(bbox);
            frame_handles.extend(outline.handles.iter().copied());
            // What is lettered inside it, top line first, is its tag: the
            // sheet the line goes on to, or what the line carries.
            let within =
                |p: (f64, f64)| p.0 >= bbox.0 && p.0 <= bbox.2 && p.1 >= bbox.1 && p.1 <= bbox.3;
            let mut inside: Vec<usize> = (0..lettering.len())
                .filter(|&k| {
                    !taken_text[k] && (within(lettering[k].mid) || within(lettering[k].at))
                })
                .collect();
            inside.sort_by(|&p, &q| {
                let (p, q) = (lettering[p].mid, lettering[q].mid);
                q.1.total_cmp(&p.1).then(p.0.total_cmp(&q.0))
            });
            let source = format!("outline ({} entities)", outline.handles.len());
            let mut handles = outline.handles;
            let mut inner_text: Vec<String> = Vec::new();
            for k in inside {
                taken_text[k] = true;
                handles.push(lettering[k].handle);
                // Lettered twice over, it says it once.
                if !inner_text.contains(&lettering[k].value) {
                    inner_text.push(lettering[k].value.clone());
                }
            }
            let tag = (!inner_text.is_empty()).then(|| inner_text.join(" "));
            // Pipe meets it at either end: the point, or the middle of the back.
            ports.push((symbols.len(), Port::At(outline.tip)));
            ports.push((symbols.len(), Port::At(outline.back)));
            symbols.push(Recognized {
                class: rule.class.clone(),
                label: rule.label.clone(),
                color: rule.color,
                at: ((bbox.0 + bbox.2) / 2.0, (bbox.1 + bbox.3) / 2.0),
                bbox,
                source,
                group: None,
                known: true,
                inner_text,
                tag_distance_mm: tag.as_ref().map(|_| 0.0),
                tag,
                // An empty box is a connector all the same.
                wants_tag: false,
                report_untagged: false,
                lines: Vec::new(),
                handles,
                tag_handles: Vec::new(),
            });
            tag_rules.push(TagRule::default());
        }
    }
    let overprints = overprint::Overprints::new(doc);
    let mut retained = HashSet::new();
    for entity in doc.model_space_entities() {
        let EntityType::Circle(circle) = entity else {
            continue;
        };
        if excluded_handles.contains(&circle.common.handle) {
            continue;
        }
        let (cx, cy, r) = (circle.center.x, circle.center.y, circle.radius);
        let r_mm = r / upm;
        let mut inner: Vec<&Lettering> = lettering
            .iter()
            .enumerate()
            .filter(|(k, l)| {
                // By its anchor, or by its middle: the anchor of a number
                // wider than the bubble lies outside the circle.
                !taken_text[*k]
                    && ((l.at.0 - cx).hypot(l.at.1 - cy) <= r * INNER_TEXT_RADIUS
                        || (l.mid.0 - cx).hypot(l.mid.1 - cy) <= r)
            })
            .map(|(_, l)| l)
            .collect();
        // Top line first, then left to right.
        inner.sort_by(|a, b| {
            b.at.1
                .total_cmp(&a.at.1)
                .then_with(|| a.at.0.total_cmp(&b.at.0))
        });
        let mut handles = vec![circle.common.handle];
        handles.extend(inner.iter().map(|l| l.handle));
        let inner: Vec<String> = inner.into_iter().map(|l| l.value.clone()).collect();
        let Some(rule) = rules.circle_rule(r_mm, &inner) else {
            continue;
        };
        used_circles.insert(circle.common.handle);
        if retained.contains(&circle.common.handle) {
            continue;
        }

        // The straight strokes about the circle that could frame it: the
        // sides of the square it sits in, the line across its middle.
        let framing: Vec<&(Handle, (f64, f64), (f64, f64))> = match &rules.panel_bubble {
            Some(panel) if panel.from == rule.class => lines
                .iter()
                .filter(|(_, a, b)| {
                    let near = |p: &(f64, f64)| (p.0 - cx).hypot(p.1 - cy) <= 1.6 * r;
                    let len = (a.0 - b.0).hypot(a.1 - b.1);
                    near(a) && near(b) && (len - 2.0 * r).abs() < 0.5 * r
                })
                .collect(),
            _ => Vec::new(),
        };
        let boxed: Option<&(Handle, (f64, f64, f64, f64))> = match &rules.panel_bubble {
            Some(panel) if panel.from == rule.class => insert_boxes.iter().find(|(_, b)| {
                let centre = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
                ((b.2 - b.0) - 2.0 * r).abs() < 0.5 * r
                    && ((b.3 - b.1) - 2.0 * r).abs() < 0.5 * r
                    && (centre.0 - cx).hypot(centre.1 - cy) < 0.5 * r
            }),
            _ => None,
        };
        let (class, label, color) = match &rules.panel_bubble {
            Some(panel)
                if panel.from == rule.class
                    && (framing.len() >= panel.min_lines || boxed.is_some()) =>
            {
                let mut frame = (cx - r, cy - r, cx + r, cy + r);
                if let Some((handle, b)) = boxed {
                    frame = (
                        frame.0.min(b.0),
                        frame.1.min(b.1),
                        frame.2.max(b.2),
                        frame.3.max(b.3),
                    );
                    if frame_handles.insert(*handle) {
                        handles.push(*handle);
                    }
                }
                for (i, (handle, a, b)) in framing.iter().enumerate() {
                    for p in [a, b] {
                        frame = (
                            frame.0.min(p.0),
                            frame.1.min(p.1),
                            frame.2.max(p.0),
                            frame.3.max(p.1),
                        );
                    }
                    if framing[..i].iter().any(|(earlier, _, _)| earlier == handle) {
                        continue;
                    }
                    let framed = framing.iter().filter(|(h, _, _)| h == handle).count();
                    if framed == pieces_of[handle] && frame_handles.insert(*handle) {
                        handles.push(*handle);
                    }
                }
                frames.push(frame);
                (panel.class.clone(), panel.label.clone(), panel.color)
            }
            _ => (rule.class.clone(), rule.label.clone(), rule.color),
        };
        // A field bubble with one physical pair of labels can have its rim
        // traced twice. Panel frames and separate lettering remain independent.
        if class == "bubble" && rule.tag.inner && inner.len() == 2 {
            if let Some(tag) = compose_tag(&inner) {
                if rule.tag.accepts_tag(&tag, rules) {
                    if let Some(other) = overprints.twin(doc, circle, &handles) {
                        if !excluded_handles.contains(&other) && !used_circles.contains(&other) {
                            retained.insert(other);
                            handles.push(other);
                        }
                    }
                }
            }
        }
        if matches!(class.as_str(), "s-point" | "drain-point" | "pump" | "tank") {
            process_circles.insert(circle.common.handle);
        }
        // Pipe meets a circle symbol (an S / K point) on its rim.
        ports.push((
            symbols.len(),
            Port::Rim {
                centre: (cx, cy),
                r,
            },
        ));
        symbols.push(Recognized {
            class,
            label,
            color,
            at: (cx, cy),
            bbox: (cx - r, cy - r, cx + r, cy + r),
            source: format!("circle r={r_mm:.2}mm"),
            group: None,
            known: true,
            inner_text: inner,
            wants_tag: rule.tag.wants_tag(),
            report_untagged: rule.tag.reports_untagged(),
            lines: Vec::new(),
            tag: None,
            tag_distance_mm: None,
            handles,
            tag_handles: Vec::new(),
        });
        tag_rules.push(rule.tag.clone());
    }

    let layer = |i: usize| {
        doc.get_entity(lettering[i].handle)
            .map_or("", |e| e.common().layer.as_str())
    };
    let split = valve_tags::split_rows(
        lettering
            .iter()
            .enumerate()
            .filter(|(i, _)| !taken_text[*i])
            .map(|(i, l)| (i, l.value.as_str(), layer(i), l.at)),
        upm,
    );
    let mut continuation = BTreeMap::new();
    for (top, bottom) in split {
        let suffix = lettering[bottom].value.clone();
        lettering[top].value.push_str(&suffix);
        continuation.insert(lettering[top].handle, lettering[bottom].handle);
        taken_text[bottom] = true;
    }
    for (i, l) in lettering.iter().enumerate() {
        if valve_tags::token(&l.value).is_some()
            && doc
                .get_entity(l.handle)
                .is_some_and(|e| valve_tags::annotation_layer(&e.common().layer))
        {
            taken_text[i] = true;
        }
    }
    // ── exploded symbols: connected components of loose strokes
    let mut unknown_shapes = Vec::new();
    let mut exploded_pipe_strokes = Vec::new();
    let mut exploded_pipe_number_mm = None;
    // The bubbles whose tag a symbol took over, by index into `symbols`.
    let mut tag_given: HashSet<usize> = HashSet::new();
    let mut tag_bubbles: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    if let Some(shape_rules) = &rules.shapes {
        if shape_rules.applies(doc, &rules.layer_prefixes) {
            exploded_pipe_number_mm = shape_rules.pipe_number_mm;
            // What is written in the bubbles: the bubble drawn at a valve's
            // actuator names the valve, so these go in with the lettering.
            let bubble_tags: Vec<BubbleTag> = symbols
                .iter()
                .enumerate()
                .filter(|(_, symbol)| symbol.class.starts_with("bubble"))
                .filter_map(|(index, symbol)| {
                    let value = compose_tag(&symbol.inner_text)?;
                    let (at, r) = (symbol.at, (symbol.bbox.2 - symbol.bbox.0) / 2.0);
                    let on_rim = |p: &(f64, f64)| {
                        ((p.0 - at.0).hypot(p.1 - at.1) - r).abs() <= BUBBLE_TOUCH_MM * upm
                    };
                    // Where the strokes drawn from the rim end: on whatever
                    // layer they are, a leader from a bubble points at what
                    // the bubble names.
                    let leads = lines
                        .iter()
                        .filter_map(|(_, a, b)| match (on_rim(a), on_rim(b)) {
                            (true, false) => Some(*b),
                            (false, true) => Some(*a),
                            _ => None,
                        })
                        .collect();
                    Some(BubbleTag {
                        symbol: index,
                        at,
                        r,
                        leads,
                        value,
                    })
                })
                .collect();
            let mut kept_out = excluded_handles.clone();
            kept_out.extend(frame_handles.iter().copied());
            let found = exploded_symbols(
                doc,
                upm,
                rules,
                shape_rules,
                &ExplodedExclusions {
                    circles: &used_circles,
                    process_circles: &process_circles,
                    handles: &kept_out,
                    frames: &frames,
                },
                &lettering,
                &mut taken_text,
                &bubble_tags,
            );
            tag_given.extend(
                found
                    .named_by_bubble
                    .iter()
                    .map(|&bubble| bubble_tags[bubble].symbol),
            );
            let symbol_offset = symbols.len();
            for (component, bubble) in found.tag_sources {
                tag_bubbles
                    .entry(symbol_offset + component)
                    .or_default()
                    .push(bubble);
            }
            ports.extend(
                found
                    .ports
                    .into_iter()
                    .map(|(symbol, port)| (symbol_offset + symbol, port)),
            );
            exploded_pipe_strokes = found.pipe_strokes;
            for (symbol, tag) in found.symbols {
                symbols.push(symbol);
                tag_rules.push(tag);
            }
            exceptions.unknown_shapes = found.unknown_locations;
            unknown_shapes = found.unknown;
        }
    }

    // ── tags read from inside the symbol
    // The one tag rule (`tags::tag_from_lettering`): a rule with a shape
    // takes the inner line of that shape and nothing else; without one the
    // lines compose as a bubble's, or read as they stand.
    for (symbol, rule) in symbols.iter_mut().zip(&tag_rules) {
        if !rule.inner {
            continue;
        }
        let inner: Vec<&str> = symbol.inner_text.iter().map(String::as_str).collect();
        let shapes: Vec<&str> = rule.shape_patterns().collect();
        let read = if shapes.is_empty() {
            tag_from_lettering(&inner, &[])
        } else {
            tag_from_lettering(&inner, &shapes).filter(|read| read.how == TagHow::Shape)
        };
        match read {
            Some(read) if rule.accepts_tag(&read.value, rules) => {
                symbol.tag = Some(read.value);
                symbol.tag_distance_mm = Some(0.0);
            }
            // Lettered, not tagged: what is inside is too short to be a tag
            // (`S`, `K`), and an inner rule has nowhere else to look, so the
            // symbol is not one that lost its tag.
            Some(_) => {
                symbol.wants_tag = false;
                symbol.report_untagged = false;
            }
            None => {}
        }
    }

    // ── tags paired from outside, one-to-one: as many pairs as the
    // candidates allow and, of those pairings, the shortest (`match_pairs`,
    // as the exploded family). Nearest-first is not enough here either: the
    // loading-island sheets letter a loading arm's tag under its body, and a
    // column of arms 9.5 mm apart has every tag nearer the middle of the arm
    // *below* the one it names -- the whole column shifted by one, the top
    // arm unnamed and the bottom tag an orphan, though pairing them all is
    // possible. What a symbol takes is a piece of lettering or, for a
    // `bubble` rule, a recognised bubble; both are keyed on one index space
    // so that neither is handed out twice.
    let bubble_key = |j: usize| lettering.len() + j;
    let mut candidates: Vec<(f64, usize, usize)> = Vec::new(); // (units, key, symbol)
    for (i, (symbol, rule)) in symbols.iter().zip(&tag_rules).enumerate() {
        if rule.inner || symbol.tag.is_some() {
            continue;
        }
        let reach = rule.radius_mm.map_or(radius, |r| r * upm);
        if let Some(letters) = &rule.bubble {
            let prefix = format!("{letters}-");
            for (j, other) in symbols.iter().enumerate() {
                if other.class.starts_with("bubble")
                    && !tag_given.contains(&j)
                    && other.tag.as_ref().is_some_and(|t| t.starts_with(&prefix))
                {
                    let d = (other.at.0 - symbol.at.0).hypot(other.at.1 - symbol.at.1);
                    if d <= reach * BUBBLE_RADIUS_FACTOR {
                        candidates.push((d, bubble_key(j), i));
                    }
                }
            }
        } else {
            for (k, l) in lettering.iter().enumerate() {
                if !taken_text[k]
                    && rule.accepts_tag(&l.value, rules)
                    && rule.matches_shape(&l.value)
                {
                    let d = (l.at.0 - symbol.at.0).hypot(l.at.1 - symbol.at.1);
                    if d <= reach {
                        candidates.push((d, k, i));
                    }
                }
            }
        }
    }
    for e in match_pairs(&candidates) {
        let (d, key, i) = candidates[e];
        let tag = if key < lettering.len() {
            taken_text[key] = true;
            symbols[i].tag_handles = vec![lettering[key].handle];
            lettering[key].value.clone()
        } else {
            let bubble = key - lettering.len();
            tag_given.insert(bubble);
            tag_bubbles.entry(i).or_default().push(bubble);
            symbols[bubble].tag.clone().unwrap_or_default()
        };
        symbols[i].tag = Some(tag);
        symbols[i].tag_distance_mm = Some(d / upm);
    }

    for s in &mut symbols {
        if s.tag_handles.len() == 1 {
            if let Some(&h) = continuation.get(&s.tag_handles[0]) {
                s.tag_handles.push(h);
            }
        }
    }
    // ── a bubble that names a valve is the valve's label
    // The bubble at an actuator carries the valve's tag and nothing of its
    // own: once a symbol has taken the tag, the bubble is that symbol's
    // lettering, not a second instrument with the same number. A bubble a
    // flow meter shares its tag with is the transmitter it says it is, and
    // stays one -- the rule goes by the function letters.
    if let Some(rule) = &rules.valve_label {
        for &bubble in &tag_given {
            let symbol = &mut symbols[bubble];
            let names_valve = symbol
                .tag
                .as_deref()
                .and_then(|tag| tag.split('-').next())
                .is_some_and(|letters| letters.ends_with(rule.letters_end.as_str()));
            if names_valve {
                symbol.class = rule.class.clone();
                symbol.label = rule.label.clone();
                symbol.color = rule.color;
            }
        }
    }

    // ── lettering that looks like a tag but found no symbol
    // Sorted three ways: a range annotation (`XV-0407A～0409A`) is checked
    // member by member and only a member no symbol carries is an orphan; a
    // value some symbol already carries is a duplicate (a table row), not a
    // symbol that lost its tag; the rest are orphans proper.
    let mut orphan_tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut range_annotations: BTreeMap<String, Vec<RangeAnnotation>> = BTreeMap::new();
    let mut duplicate_tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let orphan_shapes: Vec<(&str, &str)> = rules
        .blocks
        .values()
        .filter(|r| r.tag.report_orphans)
        .flat_map(|r| {
            r.tag
                .shape_patterns()
                .map(move |shape| (shape, r.label.as_str()))
        })
        .chain(
            rules
                .tag_classes
                .iter()
                .filter(|r| r.report_orphans)
                .map(|r| (r.shape.as_str(), r.label.as_str())),
        )
        .collect();
    let carried: HashSet<&str> = symbols.iter().filter_map(|s| s.tag.as_deref()).collect();
    for (k, l) in lettering.iter().enumerate() {
        if taken_text[k] || !rules.accepts_tag(&l.value) {
            continue;
        }
        let expanded = expand_range(&l.value);
        for (shape, label) in &orphan_shapes {
            // A range is of a class when every tag it names has the class's
            // shape -- `BUV-3101/3102` is not itself shaped `BUV-9999`.
            let range = expanded
                .as_ref()
                .filter(|members| members.iter().all(|m| shape_matches(shape, m)));
            if range.is_none() && !shape_matches(shape, &l.value) {
                continue;
            }
            if let Some(members) = range {
                let missing: Vec<String> = members
                    .iter()
                    .filter(|m| !carried.contains(m.as_str()))
                    .cloned()
                    .collect();
                if !missing.is_empty() {
                    orphan_tags
                        .entry(label.to_string())
                        .or_default()
                        .extend(missing.iter().cloned());
                    exceptions
                        .orphan_tags
                        .entry(label.to_string())
                        .or_default()
                        .extend(missing.iter().map(|member| ExceptionLocation {
                            value: member.clone(),
                            at: l.at,
                            bbox: (l.at.0, l.at.1, l.at.0, l.at.1),
                            handles: vec![l.handle],
                        }));
                }
                range_annotations
                    .entry(label.to_string())
                    .or_default()
                    .push(RangeAnnotation {
                        value: l.value.clone(),
                        members: members.clone(),
                        missing,
                    });
                exceptions
                    .range_annotations
                    .entry(label.to_string())
                    .or_default()
                    .push(ExceptionLocation {
                        value: l.value.clone(),
                        at: l.at,
                        bbox: (l.at.0, l.at.1, l.at.0, l.at.1),
                        handles: vec![l.handle],
                    });
            } else if carried.contains(l.value.as_str()) && !rules.orphans.claimed_elsewhere {
                duplicate_tags
                    .entry(label.to_string())
                    .or_default()
                    .push(l.value.clone());
                exceptions
                    .duplicate_tags
                    .entry(label.to_string())
                    .or_default()
                    .push(ExceptionLocation {
                        value: l.value.clone(),
                        at: l.at,
                        bbox: (l.at.0, l.at.1, l.at.0, l.at.1),
                        handles: vec![l.handle],
                    });
            } else {
                orphan_tags
                    .entry(label.to_string())
                    .or_default()
                    .push(l.value.clone());
                exceptions
                    .orphan_tags
                    .entry(label.to_string())
                    .or_default()
                    .push(ExceptionLocation {
                        value: l.value.clone(),
                        at: l.at,
                        bbox: (l.at.0, l.at.1, l.at.0, l.at.1),
                        handles: vec![l.handle],
                    });
            }
        }
    }
    for values in orphan_tags.values_mut().chain(duplicate_tags.values_mut()) {
        values.sort();
        values.dedup();
    }
    for annotations in range_annotations.values_mut() {
        annotations.sort_by(|a, b| a.value.cmp(&b.value));
        annotations.dedup_by(|a, b| a.value == b.value);
    }
    for locations in exceptions
        .orphan_tags
        .values_mut()
        .chain(exceptions.range_annotations.values_mut())
        .chain(exceptions.duplicate_tags.values_mut())
    {
        locations.sort_by(|a, b| a.value.cmp(&b.value));
        locations.dedup_by(|a, b| a.value == b.value);
    }

    // ── the pipe: runs between the symbols' connection points, numbered
    let letter_points: Vec<pid_pipes::Label<'_>> = lettering
        .iter()
        .map(|l| pid_pipes::Label {
            at: l.at,
            reads: l.reads,
            value: l.value.as_str(),
        })
        .collect();
    // On exploded sheets, most recognised circles are instrument bubbles or
    // actuator marks. Their leaders are not process pipe. Block/trimmed-stub
    // ports are `At`; only process endpoint circles keep their rim ports.
    let exploded_ports: Vec<(usize, Port)> = if exploded_pipe_strokes.is_empty() {
        ports.clone()
    } else {
        ports
            .iter()
            .copied()
            .filter(|(symbol, port)| {
                matches!(port, Port::At(_))
                    || matches!(
                        symbols[*symbol].class.as_str(),
                        "s-point" | "drain-point" | "pump" | "tank"
                    )
            })
            .collect()
    };
    let mut pipe_rules = rules.pipes.clone();
    if !exploded_pipe_strokes.is_empty() {
        if let Some(number_mm) = exploded_pipe_number_mm {
            pipe_rules.number_mm = number_mm;
        }
    }
    let pipes = if exploded_pipe_strokes.is_empty() {
        pid_pipes::trace(doc, upm, &pipe_rules, &exploded_ports, &letter_points)
    } else {
        pid_pipes::trace_with_strokes(
            upm,
            &pipe_rules,
            &exploded_ports,
            &letter_points,
            &exploded_pipe_strokes,
        )
    };
    for run in &pipes.runs {
        for end in run.ends {
            if let End::Symbol(i) = end {
                symbols[i].lines.extend(run.lines.iter().cloned());
            }
        }
    }
    for symbol in &mut symbols {
        symbol.lines.sort();
        symbol.lines.dedup();
    }

    Recognition {
        units_per_mm: upm,
        symbols,
        tag_bubbles,
        unknown_blocks,
        unknown_shapes,
        orphan_tags,
        range_annotations,
        duplicate_tags,
        lettering: lettering.len(),
        exceptions,
        pipes,
    }
}

/// A tag split into the part before its number, the number, and what
/// follows it: `XV-0407A` -> `("XV-", "0407", "A")`, `0409A` -> `("", "0409",
/// "A")`, `LA-0303` -> `("LA-", "0303", "")`. `None` when there is no number
/// or more than one capital letter follows it.
fn split_tag(value: &str) -> Option<(&str, &str, &str)> {
    let start = value.find(|c: char| c.is_ascii_digit())?;
    let digits = value[start..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(value.len(), |n| start + n);
    let (prefix, number, suffix) = (&value[..start], &value[start..digits], &value[digits..]);
    let suffix_ok =
        suffix.is_empty() || (suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_uppercase());
    suffix_ok.then_some((prefix, number, suffix))
}

/// The most members a range annotation may name; a wider span is a typo or
/// not a range at all.
const RANGE_MEMBERS_MAX: usize = 50;

/// The tags a range annotation names, or `None` when `value` is not one.
///
/// Two spellings occur on the sheets: an enumeration, `XV-0407D/0407E` --
/// each part after the first inherits the first's prefix -- and a span,
/// `XV-0407A～0409A` (also `~`), which runs over the numbers when the
/// suffixes agree (`0407A`, `0408A`, `0409A`) and over the suffix letters
/// when the numbers agree (`XV-0410A～0410H`). Anything else -- a size like
/// `1/2"`, a span over both number and letter, a part with a different
/// prefix -- is not a range.
pub fn expand_range(value: &str) -> Option<Vec<String>> {
    if value.contains(char::is_whitespace) || value.contains('"') {
        return None;
    }
    let separator = ['～', '~', '/'].into_iter().find(|s| value.contains(*s))?;
    let parts: Vec<&str> = value.split(separator).collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let (prefix, first_number, first_suffix) = split_tag(parts[0])?;
    if prefix.is_empty() {
        return None;
    }
    let mut ends = vec![(first_number, first_suffix)];
    for part in &parts[1..] {
        let (p, number, suffix) = split_tag(part)?;
        if !p.is_empty() && p != prefix {
            return None;
        }
        ends.push((number, suffix));
    }
    if separator == '/' {
        return Some(
            ends.iter()
                .map(|(number, suffix)| format!("{prefix}{number}{suffix}"))
                .collect(),
        );
    }
    if ends.len() != 2 {
        return None;
    }
    let ((n1, s1), (n2, s2)) = (ends[0], ends[1]);
    if n1 != n2 && s1 == s2 {
        let (a, b) = (n1.parse::<usize>().ok()?, n2.parse::<usize>().ok()?);
        if b < a || b - a + 1 > RANGE_MEMBERS_MAX {
            return None;
        }
        let width = n1.len();
        return Some(
            (a..=b)
                .map(|n| format!("{prefix}{n:0width$}{s1}"))
                .collect(),
        );
    }
    if n1 == n2 && s1 != s2 && s1.len() == 1 && s2.len() == 1 {
        let (a, b) = (s1.as_bytes()[0], s2.as_bytes()[0]);
        if b < a {
            return None;
        }
        return Some(
            (a..=b)
                .map(|c| format!("{prefix}{n1}{}", c as char))
                .collect(),
        );
    }
    None
}

#[cfg(test)]
mod overprint_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    /// The two spellings of a group of tags come apart into their members;
    /// what is not a group stays whole.
    #[test]
    fn a_range_annotation_expands_to_the_tags_it_names() {
        assert_eq!(
            expand_range("XV-0407A～0409A"),
            Some(words(&["XV-0407A", "XV-0408A", "XV-0409A"]))
        );
        assert_eq!(
            expand_range("XV-0410A~0410D"),
            Some(words(&["XV-0410A", "XV-0410B", "XV-0410C", "XV-0410D"]))
        );
        assert_eq!(
            expand_range("XV-0407D/0407E"),
            Some(words(&["XV-0407D", "XV-0407E"]))
        );
        assert_eq!(
            expand_range("LA-0303～0307"),
            Some(words(&[
                "LA-0303", "LA-0304", "LA-0305", "LA-0306", "LA-0307"
            ]))
        );
        assert_eq!(
            expand_range("LA-0326～LA-0327"),
            Some(words(&["LA-0326", "LA-0327"])),
            "a repeated prefix is allowed"
        );
        // Not ranges: a plain tag, a size, a span over number and letter at
        // once, a backwards span, a different prefix on the far end.
        assert_eq!(expand_range("XV-0407A"), None);
        assert_eq!(expand_range("PR-0301A 1/2\""), None);
        assert_eq!(expand_range("XV-0407A～0409B"), None);
        assert_eq!(expand_range("LA-0307～0303"), None);
        assert_eq!(expand_range("XV-0407A～HS-0409A"), None);
        assert_eq!(
            expand_range("LA-0001～0999"),
            None,
            "too wide to be a group"
        );
    }
}
