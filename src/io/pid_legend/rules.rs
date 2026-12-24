//! The rules: what a block, a circle, a layer prefix or a piece of lettering
//! means, read from `assets/pid-legend.json` or the file `OCS_PID_LEGEND_RULES`
//! names, and the tag-shape language (`shape_matches`).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use super::blocks::compose_tag;
use super::pid_pipes::PipeRules;
use super::*;

/// How a symbol class finds its tag. Absent = the class carries no tag.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct TagRule {
    /// Tag shape the surrounding lettering must have: `9` digit, `?` capital
    /// letter, `*` anything from here on (a leading `*` = anything before),
    /// other characters literal.
    pub shape: Option<String>,
    /// Additional accepted shapes for one symbol class. This keeps the
    /// original single `shape` field compatible while allowing a sheet
    /// connector to accept both drawing numbers and directional prose.
    pub shapes: Vec<String>,
    /// Read the tag from the lettering inside the symbol (circles): a line of
    /// capitals and a line of digits compose as `XV-3201`.
    pub inner: bool,
    /// Take the tag of a recognised bubble whose function letters are these
    /// (`XV` for a motorised valve), paired one-to-one like lettering.
    pub bubble: Option<String>,
    /// Search radius for this class, paper mm; absent = `Rules::radius_mm`.
    pub radius_mm: Option<f64>,
    /// Minimum characters for this class's tag; absent =
    /// `Rules::tag_min_chars`. Useful for a short but explicit place name.
    pub min_chars: Option<usize>,
    /// List lettering of this shape that no symbol claimed. Off for shapes
    /// that also occur where no symbol is expected (a sheet's own number in
    /// the title block has the shape of a sheet reference).
    pub report_orphans: bool,
    /// List where the symbols of this class that got no tag stand. Absent =
    /// same as `report_orphans`: a class whose tags are not worth chasing
    /// (the flow arrows, which only carry a sheet number at the sheet's edge)
    /// is not worth a line of coordinates either. Set it to keep the
    /// coordinates for a class that turns orphans off for another reason
    /// (the sheet connector, whose orphan would be the sheet's own number).
    pub report_untagged: Option<bool>,
}

impl Default for TagRule {
    fn default() -> Self {
        TagRule {
            shape: None,
            shapes: Vec::new(),
            inner: false,
            bubble: None,
            radius_mm: None,
            min_chars: None,
            report_orphans: true,
            report_untagged: None,
        }
    }
}

impl TagRule {
    pub(super) fn shape_patterns(&self) -> impl Iterator<Item = &str> {
        self.shape
            .iter()
            .map(String::as_str)
            .chain(self.shapes.iter().map(String::as_str))
    }

    pub(super) fn matches_shape(&self, value: &str) -> bool {
        self.shape_patterns()
            .any(|shape| shape_matches(shape, value))
    }

    pub(super) fn accepts_tag(&self, value: &str, rules: &Rules) -> bool {
        value.trim().chars().count() >= self.min_chars.unwrap_or(rules.tag_min_chars)
    }

    pub(super) fn wants_tag(&self) -> bool {
        self.shape_patterns().next().is_some() || self.inner || self.bubble.is_some()
    }

    pub(super) fn reports_untagged(&self) -> bool {
        self.report_untagged.unwrap_or(self.report_orphans)
    }
}

/// How lettering that has the shape of a tag but that no symbol claimed is
/// sorted, `orphans` in the rules JSON.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct OrphanRules {
    /// Report lettering whose value a symbol already carries as its tag as
    /// an orphan too. Off (the default), such lettering -- an equipment
    /// table's row, an interlock table's cell -- is listed as a duplicate
    /// instead: not lost, not mistaken for a symbol that lost its tag.
    pub claimed_elsewhere: bool,
}

/// Where pipe joins a block that carries no connection `POINT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PortRule {
    /// Its insertion point: the sheet connector, the foam interface.
    Insertion,
    /// The rim of each circle in the block, transformed with the insertion.
    /// Drainage nodes are small circular blocks whose pipes stop at the rim.
    Rim,
    /// The far endpoint of the stem line that starts at the block base point.
    /// A funnel's pipe stops at the throat where that line meets its bowl.
    StemLineEnd,
    /// The far end of the block along its stem -- the line drawn out of the
    /// insertion point -- where the block's geometry stops: the vent stub,
    /// whose pipe is drawn over the stem right through to the closed end of
    /// the cup, 13 mm from the insertion point.
    StemEnd,
}

/// What a block name (or a shape id) means.
#[derive(Debug, Clone, Deserialize)]
pub struct BlockRule {
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    #[serde(default)]
    pub tag: TagRule,
    /// A shape several classes are drawn with (the plain valve body that is
    /// a gate valve under a `GV` tag and a globe valve under a `GLV` one): a
    /// tag of any class may claim it, and `class` is what it is when none
    /// does. Without this a named shape takes only tags of its own class.
    #[serde(default)]
    pub any_tag: bool,
    /// Where pipe joins the block when it has no `POINT`; absent = its
    /// insertion point.
    #[serde(default)]
    pub port: Option<PortRule>,
}

/// A fallback for block ids the dictionary has not met: the layer they are
/// placed on says what family they belong to.
#[derive(Debug, Clone, Deserialize)]
pub struct LayerPrefixRule {
    pub prefix: String,
    pub class: String,
    pub label: String,
}

/// A loose circle whose radius (paper mm) falls in `radius_mm`, and whose
/// inner lettering passes `inner` / `inner_is`, is this class. Rules are
/// tried in order; the first that fits wins.
#[derive(Debug, Clone, Deserialize)]
pub struct CircleRule {
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    pub radius_mm: [f64; 2],
    /// What the lettering inside must be: `"tag"` -- a line of capitals and
    /// a number (`HS` / `0320A`); `"empty"` -- none at all. Absent: anything.
    #[serde(default)]
    pub inner: Option<String>,
    /// Or: the lettering inside, joined by spaces, is one of these (`S`, `K`).
    #[serde(default)]
    pub inner_is: Vec<String>,
    #[serde(default)]
    pub tag: TagRule,
}

impl CircleRule {
    fn inner_matches(&self, inner: &[String]) -> bool {
        if !self.inner_is.is_empty() {
            let joined = inner.join(" ");
            return self.inner_is.contains(&joined);
        }
        match self.inner.as_deref() {
            Some("tag") => compose_tag(inner).is_some(),
            Some("empty") => inner.is_empty(),
            _ => true,
        }
    }
}

/// A bubble drawn inside a square of loose lines is panel-mounted rather than
/// field-mounted; this promotes it to its own class.
#[derive(Debug, Clone, Deserialize)]
pub struct PanelBubbleRule {
    /// Circle class this applies to.
    pub from: String,
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    /// Loose lines of length ≈ 2r with both ends within 1.6r of the centre.
    pub min_lines: usize,
}

/// Lettering of this shape names the exploded symbol drawn beside it: the
/// nearest free component within `radius_mm` becomes `class` and takes the
/// lettering as its tag.
#[derive(Debug, Clone, Deserialize)]
pub struct TagClassRule {
    pub shape: String,
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    /// A component must be at least this wide and this tall (mm) to be
    /// claimed; keeps a flange tick from taking the valve's tag.
    #[serde(default = "default_min_side_mm")]
    pub min_side_mm: f64,
    /// Search radius, paper mm; absent = `Rules::radius_mm`. Zero = the
    /// shape is an equipment number this pass cannot pair (a skid's QK
    /// number names an outline too big to be a component): claims nothing.
    /// Lettering is measured from its anchor to the component's centre; a
    /// bubble (`written`) from its rim to the component's box.
    #[serde(default)]
    pub radius_mm: Option<f64>,
    /// List lettering of this shape that no component claimed.
    #[serde(default = "default_true")]
    pub report_orphans: bool,
    /// Where a tag of this shape is written: beside the symbol as lettering
    /// (the default), or inside a recognised bubble drawn at it (`MOV` over
    /// `0201101A` reads `MOV-0201101A`). An actuated valve is tagged by the
    /// bubble at its actuator, not by lettering beside its body.
    #[serde(default)]
    pub written: TagWritten,
}

/// Where the tags of a [`TagClassRule`] are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TagWritten {
    /// As lettering beside the symbol.
    #[default]
    Lettering,
    /// Inside a bubble drawn at the symbol.
    Bubble,
}

/// A bubble whose tag a symbol took over is that symbol's label, and no
/// instrument of its own, when its function letters end in `letters_end`
/// (`V`: the bubble at a valve's actuator says which valve it is). It
/// becomes this class. A bubble whose letters end otherwise -- the `FT` a
/// flow meter shares its number with -- stays the instrument it is.
#[derive(Debug, Clone, Deserialize)]
pub struct LabelBubbleRule {
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    pub letters_end: String,
}

/// A long box whose one end comes to a point -- what a sheet connector is
/// drawn as -- is a symbol of `class` wherever a sheet draws one, tagged
/// with what is lettered inside it: the number of the sheet the line goes on
/// to, or what the line carries, or nothing. The box is looked for on every
/// layer: these are drawn on the annotation layer, which the symbol passes
/// leave alone. A box with square ends is a cell of a table and no symbol.
#[derive(Debug, Clone, Deserialize)]
pub struct ArrowBoxRule {
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
    /// How long the box is from its back to its point, least and most,
    /// paper mm.
    pub length_mm: [f64; 2],
    /// How tall it is, least and most, paper mm.
    pub height_mm: [f64; 2],
}

fn default_min_side_mm() -> f64 {
    0.8
}

fn default_true() -> bool {
    true
}

/// What a group a person made is when nothing else says: no known block or
/// circle among its members and a tag (or none) whose shape no rule names.
/// `manual_group` in the rules JSON; absent = the defaults here.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct ManualGroupRule {
    pub class: String,
    pub label: String,
    pub color: [u8; 3],
}

impl Default for ManualGroupRule {
    fn default() -> Self {
        ManualGroupRule {
            class: "manual".to_string(),
            label: "手动组合".to_string(),
            color: [200, 200, 200],
        }
    }
}

/// Connected-component clustering of loose geometry, for sheets whose
/// symbols are exploded strokes rather than blocks.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ShapeRules {
    /// Optional project rule for an unlisted bow tie with a central bar.
    /// Keep custom dictionaries without this convention opt-in.
    #[serde(default)]
    pub gate_body: Option<BlockRule>,
    /// Cluster only sheets that draw on one of these layers (the exploded
    /// family's layers); empty = every sheet.
    pub layers_any: Vec<String>,
    /// Also cluster a sheet that draws on none of the block family's layers
    /// (`layer_prefixes`): a sheet of loose strokes names its layers any way
    /// it likes, or draws everything on layer 0, so no list of layers finds
    /// it -- what it lacks does.
    pub sheets_without_block_layers: bool,
    /// Additional layers whose long axis-aligned strokes can be process
    /// pipe. The symbol layers in `layers_any` are included automatically.
    pub pipe_layers: Vec<String>,
    /// Line-number reach for exploded-sheet candidate pipe, paper mm.
    /// Absent keeps `pipes.number_mm`.
    pub pipe_number_mm: Option<f64>,
    /// Pipe is drawn broken where another line crosses it without joining
    /// it. Two pieces on one line with a gap of no more than this (paper mm)
    /// between them are one pipe when a stroke at right angles passes
    /// through the gap. 0 leaves the pieces as they are drawn.
    pub pipe_gap_mm: f64,
    /// Layers left out of clustering (frame, title block, dimensions).
    pub skip_layers: Vec<String>,
    /// A stroke with a segment longer than this is pipe, not symbol.
    pub max_stroke_mm: f64,
    /// A straight horizontal or vertical stroke longer than this is a pipe
    /// stub or an instrument leader: left out, so that it does not chain the
    /// symbols on a manifold into one component. 0 turns this off.
    pub pipe_stub_mm: f64,
    /// A loose circle larger than this is equipment, not a symbol part.
    pub max_circle_mm: f64,
    /// Endpoints closer than this touch.
    pub touch_mm: f64,
    /// Components whose longest side is under this are noise ...
    pub min_box_mm: f64,
    /// ... and over this are equipment outlines.
    pub max_box_mm: f64,
    /// An unnamed shape thinner than this in either direction is a tick or a
    /// collinear pair of strokes, not a symbol; it is not boxed.
    pub min_side_mm: f64,
    /// Coordinates are rounded to this before a shape is hashed.
    pub quantum_mm: f64,
    /// A shape the dictionary lacks is boxed only when the sheet repeats it
    /// at least this often.
    pub min_count: usize,
    /// A component at least this long is an assembly that may hold several
    /// symbols: a tag left over after the one-to-one pass may join one that
    /// is already claimed, and the box then lists every tag. 0 turns this off.
    pub assembly_mm: f64,
    /// Take the pipe out of a component: drop the stubs of pipe left touching
    /// a symbol, and cut at a piece of pipe joining two symbols (a valve and
    /// the strainer beside it) when each side has at least this many strokes.
    /// A symbol then has one id whatever pipe was drawn against it. 0 leaves
    /// components as they connect.
    pub split_min_strokes: usize,
    /// Second pass for the tags left over: a symbol drawn in pipe-length
    /// strokes (a flame arrester's frame, a flow indicator's body) falls to
    /// `pipe_stub_mm` whole. The strokes not yet part of any symbol are
    /// clustered again together with the pipe-length axis runs (over
    /// `pipe_stub_mm`, under `max_stroke_mm`) that are held at two or more
    /// points by other such strokes -- a frame's side or a T's bar is, a pipe
    /// leading off is held at one end only -- and a component of that pass
    /// holding at least this many of those runs may be claimed by a tag no
    /// component of the first pass took. 0 turns the second pass off.
    pub recover_min_runs: usize,
    /// Shape id, or family id (`~` and eight digits: the shape whatever its
    /// size) -> what it is. Both come from the report (`UNKNOWN SHAPE`); a
    /// shape is looked up by its id first, then by its family.
    /// Class [`IGNORE_CLASS`] drops the shape: neither boxed nor reported
    /// (the square a panel bubble sits in is not a symbol of its own).
    pub dictionary: BTreeMap<String, BlockRule>,
}

/// Dictionary class that means "not a symbol, leave it alone".
pub const IGNORE_CLASS: &str = "ignore";

impl Default for ShapeRules {
    fn default() -> Self {
        ShapeRules {
            layers_any: Vec::new(),
            sheets_without_block_layers: false,
            pipe_layers: Vec::new(),
            pipe_number_mm: None,
            pipe_gap_mm: 0.0,
            skip_layers: Vec::new(),
            max_stroke_mm: 14.0,
            pipe_stub_mm: 0.0,
            max_circle_mm: 8.0,
            touch_mm: 0.05,
            min_box_mm: 0.6,
            max_box_mm: 30.0,
            min_side_mm: 0.3,
            quantum_mm: 0.1,
            min_count: 2,
            assembly_mm: 0.0,
            split_min_strokes: 0,
            recover_min_runs: 0,
            gate_body: None,
            dictionary: BTreeMap::new(),
        }
    }
}

impl ShapeRules {
    /// Whether this sheet is one to cluster. `block_layers` are the rules'
    /// `layer_prefixes`, the layers the block family places its symbols on.
    pub(super) fn applies(&self, doc: &Document, block_layers: &[LayerPrefixRule]) -> bool {
        if self.layers_any.is_empty() {
            return true;
        }
        let mut on_block_layer = false;
        for entity in doc.model_space_entities() {
            let layer = &entity.common().layer;
            if self.layers_any.iter().any(|l| l == layer) {
                return true;
            }
            on_block_layer = on_block_layer
                || block_layers
                    .iter()
                    .any(|rule| layer.starts_with(&rule.prefix));
        }
        self.sheets_without_block_layers && !on_block_layer
    }

    pub(super) fn is_pipe_source_layer(&self, layer: &str) -> bool {
        self.layers_any
            .iter()
            .chain(&self.pipe_layers)
            .any(|candidate| candidate == layer)
    }
}

/// The whole rule set. Distances are paper millimetres.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Lettering within this distance of a symbol is a tag candidate.
    pub radius_mm: f64,
    /// Lettering shorter than this many characters is never a tag, whatever
    /// shape or inner rule would let it through: the lone `S` or `K` inside
    /// a spray point says what the symbol is, not which one it is.
    pub tag_min_chars: usize,
    /// Height of the label written above each rectangle.
    pub label_mm: f64,
    /// Margin between a symbol's box and its rectangle.
    pub pad_mm: f64,
    /// Blocks that are not symbols (title block, logo, ...).
    pub ignore_blocks: Vec<String>,
    pub blocks: BTreeMap<String, BlockRule>,
    pub layer_prefixes: Vec<LayerPrefixRule>,
    pub circles: Vec<CircleRule>,
    pub panel_bubble: Option<PanelBubbleRule>,
    /// What a bubble becomes once a valve has taken its tag; absent = it
    /// stays a bubble.
    pub valve_label: Option<LabelBubbleRule>,
    /// Symbols drawn as an arrow-ended box, whatever is lettered inside.
    pub arrow_boxes: Vec<ArrowBoxRule>,
    /// Lettering shapes that name the exploded symbol beside them.
    pub tag_classes: Vec<TagClassRule>,
    pub shapes: Option<ShapeRules>,
    /// The pipe pass; no layer prefixes = off.
    pub pipes: PipeRules,
    /// How unclaimed tag-shaped lettering is sorted.
    pub orphans: OrphanRules,
    /// What a hand-made group is when no other rule names it.
    pub manual_group: ManualGroupRule,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            radius_mm: 15.0,
            tag_min_chars: 4,
            label_mm: 1.3,
            pad_mm: 0.5,
            ignore_blocks: Vec::new(),
            blocks: BTreeMap::new(),
            layer_prefixes: Vec::new(),
            circles: Vec::new(),
            panel_bubble: None,
            valve_label: None,
            arrow_boxes: Vec::new(),
            tag_classes: Vec::new(),
            shapes: None,
            pipes: PipeRules::default(),
            orphans: OrphanRules::default(),
            manual_group: ManualGroupRule::default(),
        }
    }
}

impl Rules {
    /// The rules compiled in from `assets/pid-legend.json`.
    pub fn builtin() -> Rules {
        let rules: Rules = serde_json::from_str(DEFAULT_RULES_JSON)
            .expect("assets/pid-legend.json is checked in and must parse");
        rules
            .pipes
            .validate()
            .expect("assets/pid-legend.json is checked in and its pipe patterns must hold");
        rules
    }

    /// Rules read from a JSON file. A pipe number pattern that does not
    /// compile, or a family template naming a group no pattern captures, is
    /// an error here rather than a warning sheet by sheet later.
    pub fn from_path(path: &Path) -> Result<Rules, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let rules: Rules =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        rules
            .pipes
            .validate()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(rules)
    }

    /// The rules to use: the file named by [`RULES_ENV`] when it is set,
    /// parses and validates, else the compiled-in default. A broken override
    /// is reported and ignored rather than silently replaced, so the sheet
    /// still gets marked up.
    pub fn load() -> Rules {
        match std::env::var_os(RULES_ENV) {
            Some(path) => match Rules::from_path(Path::new(&path)) {
                Ok(rules) => rules,
                Err(error) => {
                    log::warn!("{RULES_ENV}: {error}; using the built-in rules");
                    Rules::builtin()
                }
            },
            None => Rules::builtin(),
        }
    }

    /// The first circle rule that fits a circle of `radius_mm` with `inner`
    /// lettered inside it.
    pub fn circle_rule(&self, radius_mm: f64, inner: &[String]) -> Option<&CircleRule> {
        self.circles.iter().find(|c| {
            c.radius_mm[0] <= radius_mm && radius_mm <= c.radius_mm[1] && c.inner_matches(inner)
        })
    }

    pub(super) fn layer_fallback(&self, layer: &str) -> Option<&LayerPrefixRule> {
        self.layer_prefixes
            .iter()
            .find(|r| layer.starts_with(&r.prefix))
    }

    /// Whether `value` is long enough to be a tag at all: `tag_min_chars`
    /// characters, surrounding whitespace not counted.
    pub fn accepts_tag(&self, value: &str) -> bool {
        value.trim().chars().count() >= self.tag_min_chars
    }

    /// Every tag shape the rules know, each once: the `tag_classes`, then
    /// the block rules', the shape dictionary's and the circle rules' tag
    /// shapes -- what lettering has to look like to be a tag under some
    /// rule (`tags::derive_group_tag` reads a group's lettering against
    /// all of them).
    pub fn tag_shapes(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        let from_classes = self.tag_classes.iter().map(|rule| rule.shape.as_str());
        let from_blocks = self
            .blocks
            .values()
            .chain(self.shapes.iter().flat_map(|s| s.dictionary.values()))
            .filter(|rule| rule.class != IGNORE_CLASS)
            .flat_map(|rule| rule.tag.shape_patterns());
        let from_circles = self
            .circles
            .iter()
            .flat_map(|rule| rule.tag.shape_patterns());
        for shape in from_classes.chain(from_blocks).chain(from_circles) {
            if !out.contains(&shape) {
                out.push(shape);
            }
        }
        out
    }
}

/// Whether `value` has the shape `shape` describes (see [`TagRule::shape`]).
pub fn shape_matches(shape: &str, value: &str) -> bool {
    if let Some(rest) = shape.strip_prefix('*') {
        if rest.is_empty() {
            return true;
        }
        return value
            .char_indices()
            .any(|(i, _)| shape_matches(rest, &value[i..]));
    }
    let mut chars = value.chars();
    for p in shape.chars() {
        match p {
            '*' => return true,
            '9' => {
                if !chars.next().is_some_and(|c| c.is_ascii_digit()) {
                    return false;
                }
            }
            '?' => {
                if !chars.next().is_some_and(|c| c.is_ascii_uppercase()) {
                    return false;
                }
            }
            literal => {
                if chars.next() != Some(literal) {
                    return false;
                }
            }
        }
    }
    chars.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn builtin_rules_parse_and_name_the_twt_family() {
        let rules = Rules::builtin();
        assert!(rules.blocks.contains_key("$VALVE$00000316"));
        assert_eq!(rules.blocks["$VALVE$00000316"].class, "butterfly");
        assert_eq!(
            rules.blocks["$VALVE$00000316"].tag.shape.as_deref(),
            Some("BUV-9999")
        );
        assert_eq!(
            rules.blocks["$EVALVE$00000018"].tag.bubble.as_deref(),
            Some("XV")
        );
        let bubble = words(&["XV", "3201"]);
        assert!(rules
            .circle_rule(3.85, &bubble)
            .is_some_and(|c| c.class == "bubble"));
        assert!(rules
            .circle_rule(13.4, &words(&["TD-0201", "5000m"]))
            .is_some_and(|c| c.class == "tank"));
        assert!(rules
            .circle_rule(2.1, &words(&["S"]))
            .is_some_and(|c| c.class == "s-point"));
        assert!(rules.circle_rule(1.12, &[]).is_none());
        assert!(rules.shapes.is_some(), "exploded family is configured");
        assert!(!rules.tag_classes.is_empty());
        // The loading arm both ways the sheets draw it: the `11111` block with
        // its tag up to 25 mm from the body, and SP02-10's loose strokes,
        // whose bracket has one pipe-length stroke the second pass brings
        // back -- so one framed run is enough for a second-pass candidate.
        assert_eq!(rules.blocks["11111"].tag.shape.as_deref(), Some("LA-9999*"));
        assert_eq!(rules.blocks["11111"].tag.radius_mm, Some(25.0));
        let shapes = rules.shapes.as_ref().unwrap();
        // The oil depot's pipe layers, then the layers the gas storage
        // sheets draw numbered lines on: whichever was current beside the
        // pump, the equipment, the fitting or the valve being drawn.
        assert_eq!(
            shapes.pipe_layers,
            [
                "0",
                "-0",
                "工艺外线",
                "T-PIPE_DIESEL O",
                "BC",
                "SBC",
                "GJC",
                "FMC",
                "1",
                "2",
                "Default"
            ]
        );
        assert_eq!(shapes.pipe_number_mm, Some(10.0));
        assert_eq!(shapes.pipe_gap_mm, 4.0);
        for layer in ["DEVICE", "0", "-0", "工艺外线", "T-PIPE_DIESEL O", "BC", "Default"] {
            assert!(shapes.is_pipe_source_layer(layer), "{layer}");
        }
        // The frame and the annotation layer stay out: a line under a
        // number on `BZC` is the shelf of its leader, not the pipe.
        assert!(!shapes.is_pipe_source_layer("A"));
        assert!(!shapes.is_pipe_source_layer("BZC"));
        assert_eq!(shapes.recover_min_runs, 1);
        let arm = &shapes.dictionary["b6f54271"];
        assert_eq!(arm.class, "loading-arm");
        assert_eq!(arm.tag.shape.as_deref(), Some("LA-9999*"));
        assert_eq!(
            rules.blocks["$Standard$00000144"].port,
            Some(PortRule::StemEnd),
            "the vent stub joins pipe at the far end of its stem"
        );
        assert_eq!(
            rules.blocks["$Standard$00000080"].port,
            Some(PortRule::StemLineEnd),
            "the funnel joins pipe at its throat"
        );
        assert_eq!(
            rules.blocks["$TwtSys$00000147"].port,
            Some(PortRule::Rim),
            "the drainage node joins every pipe endpoint on its circular rim"
        );
        assert_eq!(rules.blocks["$TwtSys$00000132"].port, None);
        // The sheet connector turns orphans off (the sheet's own number has
        // the shape) but keeps the coordinates of the connectors without one.
        let connector = &rules.blocks["$TwtSys$00000132"].tag;
        assert!(!connector.report_orphans && connector.reports_untagged());
        for value in [
            "接 DWG-0100FF02-04",
            "去往雨水监控池",
            "铁路区域来含油污水",
            "化粪池",
            "生活污水处理装置",
        ] {
            assert!(connector.matches_shape(value), "{value}");
            assert!(connector.accepts_tag(value, &rules), "{value}");
        }
        for name in ["$VALVE$00000315", "$TwtSys$00000147", "RC"] {
            assert!(
                rules.blocks[name].label.contains("待图例"),
                "{name}: an unconfirmed name must stay visibly provisional"
            );
        }
        assert!(
            !rules.orphans.claimed_elsewhere,
            "a table row a symbol already carries is a duplicate, not an orphan"
        );
    }

    #[test]
    fn small_circles_are_told_apart_by_what_is_written_inside() {
        let rules = Rules::builtin();
        // The loading-island sheets letter their bubbles in circles of
        // 2.16 .. 3.5 mm; a 2.1 mm circle with a lone S is a spray point.
        assert!(rules
            .circle_rule(2.16, &words(&["HS", "0320B"]))
            .is_some_and(|c| c.class == "bubble"));
        assert!(rules
            .circle_rule(2.25, &words(&["LIA", "0302A"]))
            .is_some_and(|c| c.class == "bubble"));
        assert!(rules
            .circle_rule(2.1, &words(&["K"]))
            .is_some_and(|c| c.class == "s-point"));
        assert!(rules
            .circle_rule(1.0, &words(&["M"]))
            .is_some_and(|c| c.class == "motor"));
        assert!(rules
            .circle_rule(1.75, &words(&["HS", "0302A"]))
            .is_some_and(|c| c.class == "bubble"));
        assert!(rules
            .circle_rule(0.93, &words(&["D"]))
            .is_some_and(|c| c.class == "drain-point"));
        assert!(rules
            .circle_rule(5.19, &[])
            .is_some_and(|c| c.class == "pump"));
        // An unlettered 3 mm circle is a stroke of something, not a bubble.
        assert!(rules.circle_rule(3.0, &[]).is_none());
        // Nor is a circle with a lone actuator letter a bubble.
        assert!(rules.circle_rule(2.94, &words(&["E", "H"])).is_none());
    }

    /// Four characters make a tag; the lone letter inside a spray point does
    /// not, and the limit counts characters, not bytes.
    #[test]
    fn a_tag_is_at_least_four_characters() {
        let rules = Rules::builtin();
        assert_eq!(rules.tag_min_chars, 4);
        for tag in ["XV-3201", "BUV-3101", "P-01", "接图 DWG-0100SP02-03"] {
            assert!(rules.accepts_tag(tag), "{tag}");
        }
        for not in ["S", "K", " S ", "V-1", "S点", ""] {
            assert!(!rules.accepts_tag(not), "{not:?}");
        }
        let lenient = Rules {
            tag_min_chars: 1,
            ..Rules::builtin()
        };
        assert!(lenient.accepts_tag("S"));
        assert!(!lenient.accepts_tag(" "));
    }

    /// An override file whose pipe number pattern does not compile, or whose
    /// family template names a group no pattern captures, is refused whole,
    /// so `load` falls back to the built-in rules rather than trace pipes
    /// with half the patterns.
    #[test]
    fn an_override_with_a_broken_pipe_pattern_is_refused() {
        let dir = std::env::temp_dir().join(format!("ocs-pid-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pipes.json");
        std::fs::write(
            &path,
            r#"{ "pipes": { "number_pattern": ["(?<size>[0-9]+"] } }"#,
        )
        .unwrap();
        let err = Rules::from_path(&path).unwrap_err();
        assert!(err.contains("pipes.number_pattern"), "{err}");
        std::fs::write(&path, r#"{ "pipes": { "family": "{service}-{area}" } }"#).unwrap();
        let err = Rules::from_path(&path).unwrap_err();
        assert!(err.contains("{area}"), "{err}");
        std::fs::write(&path, r#"{ "pipes": { "family": "{service}" } }"#).unwrap();
        let rules = Rules::from_path(&path).unwrap();
        assert_eq!(rules.pipes.family, "{service}");
        assert_eq!(rules.pipes.line_family("200-FS-31001-A2"), "FS");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tag_shapes() {
        assert!(shape_matches("BUV-9999", "BUV-3101"));
        assert!(!shape_matches("BUV-9999", "BUV-310"));
        assert!(!shape_matches("BUV-9999", "BUV-31011"));
        assert!(!shape_matches("BUV-9999", "XV-3101"));
        assert!(shape_matches("T?-9999", "TG-0101"));
        assert!(shape_matches("T?-9999", "TD-0208"));
        assert!(!shape_matches("T?-9999", "T-0208"));
        assert!(shape_matches("DWG-*", "DWG-0100FF02-04"));
        assert!(!shape_matches("DWG-*", "接 DWG-0100FF02-04"));
        assert!(shape_matches("*DWG-*", "接 DWG-0100FF02-04"));
        assert!(shape_matches("*DWG-*", "DWG-0100FF02-04"));
        assert!(!shape_matches("*DWG-*", "接图"));
        assert!(shape_matches("BV9999*", "BV0301A"));
        assert!(shape_matches("BV9999*", "BV0301"));
        assert!(!shape_matches("BV9999*", "BV030"));
        assert!(!shape_matches("CV9999*", "CVV0319"));
        assert!(shape_matches("P-9999*", "P-0302A"));
    }

    /// A sheet with one line on each of `layers`.
    fn sheet(layers: &[&str]) -> Document {
        use document::entities::Line;
        use document::types::Vector3;

        let mut doc = Document::new();
        for (row, layer) in layers.iter().enumerate() {
            let y = row as f64;
            let mut line =
                Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(10.0, y, 0.0));
            line.common.layer = layer.to_string();
            doc.add_entity(EntityType::Line(line)).unwrap();
        }
        doc
    }

    /// A sheet of loose strokes is one that draws on a layer the exploded
    /// family names, or on none of the layers the block family places its
    /// symbols on -- whatever else it calls its layers, layer 0 included.
    #[test]
    fn a_sheet_without_block_layers_is_clustered() {
        let rules = Rules::builtin();
        let shapes = rules.shapes.as_ref().unwrap();
        assert!(shapes.sheets_without_block_layers);
        let applies = |layers: &[&str]| shapes.applies(&sheet(layers), &rules.layer_prefixes);
        assert!(applies(&["DEVICE", "PIPE-消防"]), "an exploded family layer");
        assert!(applies(&["0"]), "everything on layer 0");
        assert!(applies(&["0", "BC", "FMC", "SBC"]));
        assert!(!applies(&["0", "VALVE_消防", "PIPE-消防"]), "the block family");
        assert!(!applies(&["TWT_TEXT", "EQUIP_污水"]));
        let listed_only = ShapeRules {
            sheets_without_block_layers: false,
            ..shapes.clone()
        };
        assert!(!listed_only.applies(&sheet(&["0"]), &rules.layer_prefixes));
        assert!(listed_only.applies(&sheet(&["YIBIAO"]), &rules.layer_prefixes));
    }

    /// The bubbles of the sheets that number loops with seven digits: a
    /// field instrument's circle is 3.85 mm or, on the larger sheets, 4.25.
    #[test]
    fn a_bubble_takes_a_seven_digit_loop_number() {
        let rules = Rules::builtin();
        for radius in [2.7, 3.5, 3.85, 4.25] {
            assert!(
                rules
                    .circle_rule(radius, &words(&["PT", "0103401A"]))
                    .is_some_and(|c| c.class == "bubble"),
                "{radius}"
            );
        }
        // A pump's circle is larger and empty.
        assert!(rules
            .circle_rule(4.6, &[])
            .is_some_and(|c| c.class == "pump"));
        // The globe valves of those sheets carry `GLV` tags.
        assert!(rules
            .tag_classes
            .iter()
            .any(|rule| shape_matches(&rule.shape, "GLV0113403A") && rule.class == "globe-valve"));
    }

    /// A bubble is a bubble by what is lettered inside it, on the sheets that
    /// draw their symbols a size or two up as well: 4.8 mm on a refrigeration
    /// skid's, 5.4 and 6.7 on others. The motor's circle grows with them. An
    /// empty circle that size is still a pump, and one of 8 mm and more a
    /// tank; a sheet whose bubbles are that big is drawn to another scale,
    /// which is `symbol_units_per_mm`'s to find, not a wider rule's.
    #[test]
    fn a_bubble_drawn_a_size_up_is_still_a_bubble() {
        let rules = Rules::builtin();
        for radius in [4.81, 5.4, 6.74] {
            assert!(
                rules
                    .circle_rule(radius, &words(&["PT", "0103401A"]))
                    .is_some_and(|c| c.class == "bubble"),
                "{radius}"
            );
        }
        for radius in [1.0, 2.0, 2.8] {
            assert!(
                rules
                    .circle_rule(radius, &words(&["M"]))
                    .is_some_and(|c| c.class == "motor"),
                "{radius}"
            );
        }
        assert!(rules
            .circle_rule(6.36, &[])
            .is_some_and(|c| c.class == "pump"));
        assert!(rules
            .circle_rule(19.5, &words(&["PG", "34008"]))
            .is_some_and(|c| c.class == "tank"));
    }

    /// An actuated valve is tagged by the bubble drawn at its actuator: the
    /// rules for those tags read bubbles, not lettering, and say what kind of
    /// valve each function names. The bubble then becomes the valve's label;
    /// which bubbles do is told by the last of their function letters.
    #[test]
    fn a_valve_is_tagged_by_the_bubble_at_its_actuator() {
        let rules = Rules::builtin();
        let names = |tag: &str, written: TagWritten| -> Vec<&str> {
            rules
                .tag_classes
                .iter()
                .filter(|rule| rule.written == written && shape_matches(&rule.shape, tag))
                .map(|rule| rule.class.as_str())
                .collect()
        };
        for (tag, class) in [
            ("MOV-0201101A", "evalve"),
            ("ROV-0103303A", "evalve"),
            ("XV-0301", "evalve"),
            ("PV-0201101A", "control-valve"),
            ("LV-0201401", "control-valve"),
            ("FV-0112301", "control-valve"),
            ("PCV-0104701", "control-valve"),
            ("ESDV-0113101", "shutdown-valve"),
            ("BDV-0114301", "shutdown-valve"),
        ] {
            assert_eq!(names(tag, TagWritten::Bubble), [class], "{tag}");
        }
        // Lettered as text, only the loading islands' `XV-0407A` names a valve.
        assert_eq!(names("XV-0407A", TagWritten::Lettering), ["evalve"]);
        assert!(names("MOV-0201101A", TagWritten::Lettering).is_empty());
        // An instrument's bubble names no valve.
        for tag in ["PT-0201101A", "HS-0301", "FT-0201101A", "PSV-0801401"] {
            assert!(names(tag, TagWritten::Bubble).is_empty(), "{tag}");
        }
        // The reach of a bubble is the clear space to the valve's box.
        assert!(rules
            .tag_classes
            .iter()
            .filter(|rule| rule.written == TagWritten::Bubble)
            .all(|rule| rule.radius_mm == Some(6.0) && rule.min_side_mm == 1.5));
        let label = rules.valve_label.as_ref().expect("the valve's label");
        assert_eq!(
            (label.class.as_str(), label.letters_end.as_str()),
            ("valve-label", "V")
        );
    }
}
