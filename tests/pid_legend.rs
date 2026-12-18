//! `io::pid_legend` against a sheet built in memory and against the real CPECC
//! sheets when they are on this machine.
//!
//! The real sheets live beside the OCS checkout
//! (`../0版重新处理dxf-12张/`), or in the folder `OCS_PID_LEGEND_SHEETS` names;
//! those tests soft-skip when the folder is not there, the in-memory one
//! always runs.

use std::collections::BTreeSet;
use std::path::PathBuf;

use document::entities::{Block, BlockEnd, Circle, Insert, Line, LwPolyline, Point, Text};
use document::objects::{Group, ObjectType};
use document::tables::BlockRecord;
use document::types::{Color, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
use OpenCADStudio::io;
use OpenCADStudio::io::pid_legend::{self, Rules};
use OpenCADStudio::io::pid_pipes;

/// Generate both encodings of each in-memory sheet without reading project data.
#[test]
#[ignore = "requires a new QA_DIR for the 12 public DWG/DXF pairs"]
fn layer_table_ab() {
    use document::tables::Layer;

    let base = PathBuf::from(std::env::var_os("QA_DIR").expect("set QA_DIR to a new directory"));
    std::fs::create_dir(&base).expect("QA_DIR must not already exist");
    let fixtures: [(&str, fn() -> Document); 6] = [
        ("symbols", synthetic_sheet),
        ("piped", piped_block_sheet),
        ("exploded", exploded_sheet),
        ("framed", framed_sheet),
        ("loading", loading_island_pipe_sheet),
        ("vent", vented_block_sheet),
    ];
    for (name, make) in fixtures {
        for explicit in [false, true] {
            let mut doc = make();
            if explicit {
                let known: BTreeSet<_> = doc.layers.iter().map(|l| l.name.clone()).collect();
                let used: BTreeSet<_> = doc.entities().map(|e| e.common().layer.clone()).collect();
                for layer in used.difference(&known) {
                    doc.layers.add(Layer::new(layer.clone())).unwrap();
                }
            }
            for ext in ["dwg", "dxf"] {
                let path = base.join(format!("{name}_{explicit}.{ext}"));
                let bytes = io::save_to_bytes(&doc, ext, doc.version).unwrap();
                std::fs::write(&path, bytes).unwrap();
                io::load_file(&path).expect("generated fixture must reopen");
            }
        }
    }
}

// ── in-memory sheet ─────────────────────────────────────────────────────

/// Define `name` as a block whose body is `members` (block-local, base at the
/// origin), the way the scene's own block definer does it.
fn define_block(doc: &mut Document, name: &str, members: Vec<EntityType>) {
    let next = doc.next_handle();
    let br_handle = Handle::new(next);
    let block_handle = Handle::new(next + 1);
    let end_handle = Handle::new(next + 2);
    let mut record = BlockRecord::new(name);
    record.handle = br_handle;
    record.block_entity_handle = block_handle;
    record.block_end_handle = end_handle;
    doc.block_records.add(record).unwrap();
    let mut block = Block::new(name, Vector3::ZERO);
    block.common.handle = block_handle;
    block.common.owner_handle = br_handle;
    doc.add_entity(EntityType::Block(block)).unwrap();
    let mut end = BlockEnd::new();
    end.common.handle = end_handle;
    end.common.owner_handle = br_handle;
    doc.add_entity(EntityType::BlockEnd(end)).unwrap();
    for mut member in members {
        member.common_mut().owner_handle = br_handle;
        doc.add_entity(member).unwrap();
    }
}

fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(x0, y0, 0.0),
        Vector3::new(x1, y1, 0.0),
    ))
}

fn point(x: f64, y: f64) -> EntityType {
    let mut p = Point::new();
    p.location = Vector3::new(x, y, 0.0);
    EntityType::Point(p)
}

fn polyline(points: &[(f64, f64)], closed: bool) -> EntityType {
    let mut polyline =
        LwPolyline::from_points(points.iter().map(|&(x, y)| Vector2::new(x, y)).collect());
    polyline.is_closed = closed;
    EntityType::LwPolyline(polyline)
}

fn text(value: &str, x: f64, y: f64) -> EntityType {
    EntityType::Text(Text::with_value(value, Vector3::new(x, y, 0.0)).with_height(2.0))
}

fn circle(x: f64, y: f64, r: f64) -> EntityType {
    let mut c = Circle::new();
    c.center = Vector3::new(x, y, 0.0);
    c.radius = r;
    EntityType::Circle(c)
}

fn insert(name: &str, x: f64, y: f64, layer: &str) -> EntityType {
    let mut i = Insert::new(name, Vector3::new(x, y, 0.0));
    i.common.layer = layer.to_string();
    EntityType::Insert(i)
}

/// Register a DXF GROUP over `members`, carrying a P&ID description.
fn group(doc: &mut Document, name: &str, description: &str, members: Vec<Handle>) -> Handle {
    let dictionary = doc.header.acad_group_dict_handle;
    let mut group = Group::new(name);
    group.handle = doc.allocate_handle();
    group.owner = dictionary;
    group.description = description.to_string();
    group.add_entities(members);
    let handle = group.handle;
    doc.objects.insert(handle, ObjectType::Group(group));
    if let Some(ObjectType::Dictionary(dict)) = doc.objects.get_mut(&dictionary) {
        dict.add_entry(name, handle);
    }
    handle
}

/// A sheet in paper millimetres: two butterfly valves 9 mm apart with their
/// two BUV tags between them (the ambiguity one-to-one pairing must
/// resolve), a motorised valve with an XV bubble, a panel-mounted HS bubble
/// in its square, a tank, and a block id the rules have never met.
fn synthetic_sheet() -> Document {
    let mut doc = Document::new();
    define_block(
        &mut doc,
        "$VALVE$00000316",
        vec![
            line(-1.25, -0.72, 1.25, -0.72),
            line(1.25, -0.72, 1.25, 0.72),
            line(1.25, 0.72, -1.25, 0.72),
            line(-1.25, 0.72, -1.25, -0.72),
            line(-1.25, -0.72, 1.25, 0.72),
            point(-1.25, 0.0),
            point(1.25, 0.0),
        ],
    );
    define_block(
        &mut doc,
        "$EVALVE$00000018",
        vec![
            line(-1.25, -0.6, 1.25, 0.6),
            line(-1.25, 0.6, 1.25, -0.6),
            line(0.0, 0.0, 0.0, 2.2),
            point(-1.25, 0.0),
            point(1.25, 0.0),
        ],
    );
    define_block(
        &mut doc,
        "$VALVE$00000999",
        vec![line(-1.0, -0.5, 1.0, 0.5), line(-1.0, 0.5, 1.0, -0.5)],
    );

    // Two butterfly valves on a vertical run, tags lettered between them.
    doc.add_entity(insert("$VALVE$00000316", 10.0, 10.0, "VALVE_消防"))
        .unwrap();
    doc.add_entity(insert("$VALVE$00000316", 10.0, 19.0, "VALVE_消防"))
        .unwrap();
    doc.add_entity(text("BUV-3101", 12.0, 13.0)).unwrap();
    doc.add_entity(text("BUV-3102", 12.0, 16.0)).unwrap();
    // Sizes lettered near a valve must not be taken for tags.
    doc.add_entity(text("1/2\"NPT", 8.0, 9.0)).unwrap();

    // Motorised valve, its XV bubble 6 mm above it.
    doc.add_entity(insert("$EVALVE$00000018", 30.0, 4.0, "EVALVE_消防"))
        .unwrap();
    doc.add_entity(circle(30.0, 10.0, 3.85)).unwrap();
    doc.add_entity(text("XV", 30.0, 11.0)).unwrap();
    doc.add_entity(text("3101", 30.0, 9.0)).unwrap();

    // Panel-mounted HS bubble: circle in a square of loose lines.
    doc.add_entity(circle(50.0, 10.0, 3.7)).unwrap();
    doc.add_entity(text("HS", 50.0, 11.0)).unwrap();
    doc.add_entity(text("3101", 50.0, 9.0)).unwrap();
    doc.add_entity(line(46.3, 6.3, 53.7, 6.3)).unwrap();
    doc.add_entity(line(53.7, 6.3, 53.7, 13.7)).unwrap();
    doc.add_entity(line(53.7, 13.7, 46.3, 13.7)).unwrap();
    doc.add_entity(line(46.3, 13.7, 46.3, 6.3)).unwrap();

    // A tank with its equipment number inside.
    doc.add_entity(circle(90.0, 40.0, 13.4)).unwrap();
    doc.add_entity(text("TD-0201", 90.0, 41.0)).unwrap();
    doc.add_entity(text("5000m", 90.0, 38.0)).unwrap();

    // A block id the rules do not know, on a valve layer.
    doc.add_entity(insert("$VALVE$00000999", 70.0, 20.0, "VALVE_雨水"))
        .unwrap();

    // Sheet frame so the extent is a real A3 in paper millimetres.
    doc.add_entity(line(0.0, 0.0, 420.0, 0.0)).unwrap();
    doc.add_entity(line(0.0, 0.0, 0.0, 297.0)).unwrap();
    doc
}

fn tags_of<'a>(recognition: &'a pid_legend::Recognition, class: &str) -> Vec<&'a str> {
    let mut tags: Vec<&str> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == class)
        .filter_map(|s| s.tag.as_deref())
        .collect();
    tags.sort_unstable();
    tags
}

fn count(recognition: &pid_legend::Recognition, class: &str) -> usize {
    recognition
        .symbols
        .iter()
        .filter(|s| s.class == class)
        .count()
}

#[test]
fn synthetic_sheet_is_recognised_and_tagged_one_to_one() {
    let doc = synthetic_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);

    assert_eq!(recognition.units_per_mm, 1.0, "an A3 in paper mm");
    assert_eq!(count(&recognition, "butterfly"), 2);
    assert_eq!(tags_of(&recognition, "butterfly"), ["BUV-3101", "BUV-3102"]);
    // The lower valve is nearer BUV-3101, the upper one nearer BUV-3102.
    let lower = recognition
        .symbols
        .iter()
        .find(|s| s.class == "butterfly" && s.at.1 == 10.0)
        .unwrap();
    assert_eq!(lower.tag.as_deref(), Some("BUV-3101"));
    assert!(lower.tag_distance_mm.unwrap() < 4.0);
    // Its box is the placed body plus nothing else: 2.5 x 1.44 mm about (10, 10).
    assert!((lower.bbox.0 - 8.75).abs() < 0.01 && (lower.bbox.2 - 11.25).abs() < 0.01);
    assert!((lower.bbox.1 - 9.28).abs() < 0.01 && (lower.bbox.3 - 10.72).abs() < 0.01);

    // The XV bubble gave its tag to the motorised valve: it is that valve's
    // label now, not an instrument with the valve's number.
    assert_eq!(count(&recognition, "bubble"), 0);
    assert_eq!(tags_of(&recognition, "valve-label"), ["XV-3101"]);
    assert_eq!(count(&recognition, "evalve"), 1);
    assert_eq!(tags_of(&recognition, "evalve"), ["XV-3101"]);
    assert_eq!(count(&recognition, "bubble-panel"), 1);
    assert_eq!(tags_of(&recognition, "bubble-panel"), ["HS-3101"]);
    // The panel bubble is its circle, its two lines of lettering and the
    // four sides of the square it sits in.
    let panel = recognition
        .symbols
        .iter()
        .find(|s| s.class == "bubble-panel")
        .unwrap();
    assert_eq!(panel.handles.len(), 7, "{:?}", panel.handles);
    assert_eq!(count(&recognition, "tank"), 1);
    assert_eq!(tags_of(&recognition, "tank"), ["TD-0201"]);

    // The unknown id is still boxed, classified by its layer, and reported.
    assert_eq!(count(&recognition, "valve-unknown"), 1);
    let unknown = recognition
        .symbols
        .iter()
        .find(|s| s.class == "valve-unknown")
        .unwrap();
    assert!(!unknown.known);
    assert_eq!(unknown.color, [255, 255, 255]);
    assert_eq!(
        recognition
            .unknown_blocks
            .get("$VALVE$00000999 on VALVE_雨水"),
        Some(&1)
    );
    let unknown_location =
        &recognition.exceptions.unknown_blocks["$VALVE$00000999 on VALVE_雨水"][0];
    assert_eq!(unknown_location.handles, unknown.handles);
    assert_eq!(unknown_location.bbox, unknown.bbox);
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );
    assert_eq!(recognition.symbols.len(), 7);

    let lines = pid_legend::report(&recognition);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("蝶阀 (butterfly) x2  tagged 2/2")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("UNKNOWN BLOCK $VALVE$00000999")),
        "{lines:?}"
    );
}

/// A spray point is a circle with a lone `S` or `K` inside. That letter says
/// what the point is, not which one it is, and is not a tag: a tag has at
/// least four characters. The point is still recognised, is not reported as
/// one that lost its tag, and makes no plot group; a rules file that lowers
/// the minimum gets the letter back.
#[test]
fn a_lone_letter_inside_a_spray_point_is_not_a_tag() {
    let mut doc = synthetic_sheet();
    doc.add_entity(circle(120.0, 40.0, 2.1)).unwrap();
    doc.add_entity(text("S", 120.0, 40.0)).unwrap();
    doc.add_entity(circle(130.0, 40.0, 2.1)).unwrap();
    doc.add_entity(text("K", 130.0, 40.0)).unwrap();

    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(count(&recognition, "s-point"), 2);
    assert!(tags_of(&recognition, "s-point").is_empty());
    let points: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "s-point")
        .collect();
    assert!(
        points
            .iter()
            .all(|s| !s.wants_tag && s.inner_text.len() == 1),
        "lettered, not tagged"
    );
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );
    let lines = pid_legend::report(&recognition);
    let line = lines
        .iter()
        .find(|l| l.contains("(s-point)"))
        .expect("the points are reported");
    assert!(
        !line.contains("tagged") && !line.contains("UNTAGGED"),
        "{line}"
    );
    assert!(pid_legend::plot_groups(&recognition)
        .iter()
        .all(|g| g.tag != "S" && g.tag != "K"));
    // The rest of the sheet reads as before.
    assert_eq!(tags_of(&recognition, "butterfly"), ["BUV-3101", "BUV-3102"]);
    assert_eq!(tags_of(&recognition, "tank"), ["TD-0201"]);

    let lenient = Rules {
        tag_min_chars: 1,
        ..Rules::builtin()
    };
    let recognition = pid_legend::recognise(&doc, &lenient);
    assert_eq!(tags_of(&recognition, "s-point"), ["K", "S"]);
    assert!(recognition
        .symbols
        .iter()
        .filter(|s| s.class == "s-point")
        .all(|s| s.wants_tag));
}

/// A loop number wider than its bubble, lettered from its left end, has its
/// anchor outside the circle. It is read by where its middle is: the bubble
/// composes its tag and owns the number. The same number lettered beside a
/// circle, its middle well outside, is not what that circle says.
#[test]
fn a_loop_number_wider_than_its_bubble_is_read_by_its_middle() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    let lettered = |value: &str, x: f64, y: f64, height: f64| {
        EntityType::Text(Text::with_value(value, Vector3::new(x, y, 0.0)).with_height(height))
    };

    // Seven digits 1.5 mm high run about 8.4 mm. Starting 4.2 mm left of the
    // centre of a 3.7 mm bubble and 2 mm below it, the anchor is 4.65 mm from
    // the centre -- past the rim -- and the middle 1.25 mm from it.
    doc.add_entity(circle(50.0, 50.0, 3.7)).unwrap();
    doc.add_entity(lettered("PT", 48.6, 50.6, 1.7)).unwrap();
    let number = doc
        .add_entity(lettered("0103401", 45.8, 48.0, 1.5))
        .unwrap();

    // The same lettering starting right of another circle: the anchor as far
    // from that centre, the middle 8.8 mm from it.
    doc.add_entity(circle(80.0, 50.0, 3.7)).unwrap();
    doc.add_entity(lettered("PG", 78.6, 50.6, 1.7)).unwrap();
    let beside = doc
        .add_entity(lettered("0103402", 84.6, 49.25, 1.5))
        .unwrap();

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(tags_of(&recognition, "bubble"), ["PT-0103401"]);
    let bubble = recognition
        .symbols
        .iter()
        .find(|s| s.class == "bubble")
        .unwrap();
    assert_eq!(bubble.inner_text, ["PT", "0103401"]);
    assert!(
        bubble.handles.contains(&number),
        "the bubble owns its number"
    );
    assert!(
        recognition
            .symbols
            .iter()
            .all(|s| !s.handles.contains(&beside)),
        "lettering beside a circle is not inside it"
    );
}

/// Unclaimed lettering with the shape of a tag is sorted, not lumped: a
/// range annotation is checked member by member, a value a symbol already
/// carries (a table row) is a duplicate, and only what is neither is an
/// orphan -- with a range's missing member counted among those.
#[test]
fn unclaimed_lettering_is_sorted_into_ranges_duplicates_and_orphans() {
    let mut doc = synthetic_sheet();
    // Far from any valve (the search radius is 15 mm): an interlock table's
    // two ways of writing a group, one complete and one naming a valve the
    // sheet does not place; an equipment table's row repeating BUV-3101; and
    // a tag no symbol has.
    doc.add_entity(text("BUV-3101/3102", 200.0, 200.0)).unwrap();
    doc.add_entity(text("BUV-3101～3103", 200.0, 190.0))
        .unwrap();
    doc.add_entity(text("BUV-3101", 200.0, 180.0)).unwrap();
    doc.add_entity(text("BUV-3199", 200.0, 170.0)).unwrap();
    let mut rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);

    // The valves keep the tags lettered beside them.
    assert_eq!(tags_of(&recognition, "butterfly"), ["BUV-3101", "BUV-3102"]);
    let ranges = &recognition.range_annotations["蝶阀"];
    assert_eq!(ranges.len(), 2, "{ranges:?}");
    assert_eq!(ranges[0].value, "BUV-3101/3102");
    assert_eq!(ranges[0].members, ["BUV-3101", "BUV-3102"]);
    assert!(ranges[0].missing.is_empty());
    assert_eq!(ranges[1].value, "BUV-3101～3103");
    assert_eq!(ranges[1].members, ["BUV-3101", "BUV-3102", "BUV-3103"]);
    assert_eq!(ranges[1].missing, ["BUV-3103"]);
    assert_eq!(recognition.duplicate_tags["蝶阀"], ["BUV-3101"]);
    assert_eq!(recognition.orphan_tags["蝶阀"], ["BUV-3103", "BUV-3199"]);
    assert_eq!(
        recognition.exceptions.orphan_tags["蝶阀"]
            .iter()
            .map(|location| location.value.as_str())
            .collect::<Vec<_>>(),
        ["BUV-3103", "BUV-3199"]
    );
    assert_eq!(
        recognition.exceptions.range_annotations["蝶阀"]
            .iter()
            .map(|location| location.value.as_str())
            .collect::<Vec<_>>(),
        ["BUV-3101/3102", "BUV-3101～3103"]
    );
    assert_eq!(
        recognition.exceptions.duplicate_tags["蝶阀"][0].value,
        "BUV-3101"
    );
    assert!(recognition.exceptions.orphan_tags["蝶阀"]
        .iter()
        .all(|location| location.handles.len() == 1));

    let lines = pid_legend::report(&recognition);
    for expected in [
        "ORPHAN 蝶阀 tags (no symbol claimed them): BUV-3103, BUV-3199",
        "RANGE 蝶阀 annotations, 1/2 with every member on a symbol: BUV-3101/3102, BUV-3101～3103 (missing BUV-3103)",
        "DUPLICATE 蝶阀 tags (a symbol already carries them): BUV-3101",
    ] {
        assert!(
            lines.iter().any(|l| l.contains(expected)),
            "missing {expected:?} in {lines:#?}"
        );
    }

    // The rules can keep table rows among the orphans instead.
    rules.orphans.claimed_elsewhere = true;
    let recognition = pid_legend::recognise(&doc, &rules);
    assert!(recognition.duplicate_tags.is_empty());
    assert_eq!(
        recognition.orphan_tags["蝶阀"],
        ["BUV-3101", "BUV-3103", "BUV-3199"]
    );
}

/// A column of loading arms the way the loading-island sheets place them
/// (SP02-07's left column, to the millimetre): the `11111` block draws its
/// 27 x 5.5 mm body two metres from its base point, the arms stand 9.5 mm
/// apart and each tag is lettered under its own arm's body, starting at the
/// body's left edge. Measured from the body's middle, every tag is nearer
/// the arm *below* the one it names (13 mm against 14), so nearest-first
/// shifts the whole column by one: the top arm gets nothing and the bottom
/// tag, 23 mm from the only arm it can reach, is an orphan. Pairing as many
/// as possible, then shortest, names all three.
#[test]
fn a_column_of_loading_arms_lettered_under_their_bodies_is_paired_arm_by_arm() {
    let mut doc = Document::new();
    doc.add_entity(line(0.0, 0.0, 420.0, 0.0)).unwrap();
    doc.add_entity(line(0.0, 0.0, 0.0, 297.0)).unwrap();
    define_block(
        &mut doc,
        "11111",
        vec![
            line(2000.0, 2000.0, 2027.15, 2000.0),
            line(2027.15, 2000.0, 2027.15, 2005.52),
            line(2027.15, 2005.52, 2000.0, 2005.52),
            line(2000.0, 2005.52, 2000.0, 2000.0),
            line(2000.0, 2000.0, 2027.15, 2005.52),
        ],
    );
    // Bodies at x 122.67..149.82, y from 245.94, 255.03, 265.04.
    for y in [245.94, 255.03, 265.04] {
        doc.add_entity(insert("11111", 122.67 - 2000.0, y - 2000.0, "0"))
            .unwrap();
    }
    doc.add_entity(text("LA-0304", 114.09, 242.11)).unwrap();
    doc.add_entity(text("LA-0303", 123.55, 251.83)).unwrap();
    doc.add_entity(text("LA-0320", 123.61, 261.47)).unwrap();

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(recognition.units_per_mm, 1.0);
    let mut arms: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "loading-arm")
        .collect();
    arms.sort_by(|a, b| a.at.1.total_cmp(&b.at.1));
    assert_eq!(arms.len(), 3);
    for (arm, tag, mm) in [
        (arms[0], "LA-0304", 23.1),
        (arms[1], "LA-0303", 14.0),
        (arms[2], "LA-0320", 14.1),
    ] {
        assert!(
            (arm.at.0 - 136.245).abs() < 0.01,
            "measured from the body, not the base point: {:?}",
            arm.at
        );
        assert_eq!(arm.tag.as_deref(), Some(tag), "arm at {:?}", arm.at);
        let d = arm.tag_distance_mm.unwrap();
        assert!((d - mm).abs() < 0.1, "{tag}: {d:.2} mm");
    }
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );
    let lines = pid_legend::report(&recognition);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("鹤管总成 (loading-arm) x3  tagged 3/3")),
        "{lines:?}"
    );
}

#[test]
fn legend_entities_go_on_coloured_class_layers_and_come_off_again() {
    let mut doc = synthetic_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    let before = doc.entity_count();

    let added = pid_legend::apply(&mut doc, &recognition, &rules);
    assert_eq!(
        added,
        recognition.symbols.len() * 2,
        "a rectangle and a label each"
    );
    assert_eq!(doc.entity_count(), before + added);

    let butterfly_layer = doc
        .layers
        .get("PID-LEGEND-BUTTERFLY")
        .expect("class layer created");
    assert_eq!(
        butterfly_layer.color,
        Color::Rgb {
            r: 255,
            g: 140,
            b: 0
        },
        "layer colour is the class colour"
    );
    assert!(doc.layers.get("PID-LEGEND-VALVE-UNKNOWN").is_some());

    let legend: Vec<&EntityType> = doc
        .model_space_entities()
        .filter(|e| pid_legend::is_legend_layer(&e.common().layer))
        .collect();
    assert_eq!(legend.len(), added);
    let rectangles = legend
        .iter()
        .filter(|e| matches!(e, EntityType::LwPolyline(p) if p.is_closed && p.vertices.len() == 4))
        .count();
    assert_eq!(rectangles, recognition.symbols.len());
    let labels: BTreeSet<String> = legend
        .iter()
        .filter_map(|e| match e {
            EntityType::Text(t) => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert!(labels.contains("蝶阀 BUV-3101"), "{labels:?}");
    assert!(labels.contains("电动阀 XV-3101"), "{labels:?}");
    assert!(labels.contains("盘装仪表 HS-3101"), "{labels:?}");
    assert!(labels.contains("储罐 TD-0201"), "{labels:?}");
    assert!(labels.contains("未知阀 $VALVE$00000999"), "{labels:?}");
    // Legend entities draw ByLayer, so recolouring the layer recolours them.
    assert!(legend.iter().all(|e| e.common().color == Color::ByLayer));

    let removed = pid_legend::clear(&mut doc);
    assert_eq!(removed, added);
    assert_eq!(doc.entity_count(), before);
    assert!(pid_legend::legend_handles(&doc).is_empty());
}

// ── symbols a .pid import placed ────────────────────────────────────────

/// The XDATA application the `.pid` import and legend recognition both
/// write their `key=value` records under.
const PID_SEMANTICS: &str = "PID_SEMANTICS";

/// The block a `.pid` import builds for the symbol `Ball Valve`.
const BALL_VALVE: &str = "SPPID_Ball Valve";

/// `entity`, carrying `pairs` as its `PID_SEMANTICS` record.
fn saying(mut entity: EntityType, pairs: &[&str]) -> EntityType {
    let mut record = ExtendedDataRecord::new(PID_SEMANTICS);
    for pair in pairs {
        record.add_value(XDataValue::String(pair.to_string()));
    }
    entity.common_mut().extended_data.add_record(record);
    entity
}

/// A sheet in paper millimetres: one valve block placed three times, a note
/// lettered beside them and a frame. The block is as a `.pid` import builds
/// one for a symbol -- two stubs and a ring, and the symbol's name next to
/// them -- but none of the three references is the import's. The first
/// says nothing, as a block a person inserted. The second carries the
/// identity a publisher gave it and no role. The role of the third only
/// begins like a symbol's. Returns the sheet and the three, in that order.
fn sheet_of_valves_no_import_placed() -> (Document, [Handle; 3]) {
    let mut doc = Document::new();
    define_block(
        &mut doc,
        BALL_VALVE,
        vec![
            line(-2.0, 0.0, -1.0, 0.0),
            circle(0.0, 0.0, 1.0),
            line(1.0, 0.0, 2.0, 0.0),
            layered(text("Ball Valve", 2.5, -1.0), "PID-SYMBOL-LABEL"),
        ],
    );
    let placed = [
        insert(BALL_VALVE, 100.0, 140.0, "Process"),
        saying(
            insert(BALL_VALVE, 170.0, 140.0, "Process"),
            &[
                "class=PIDInlineComponent",
                "label=V-102",
                "oid=4712",
                "resolved=direct",
            ],
        ),
        saying(
            insert(BALL_VALVE, 240.0, 140.0, "Process"),
            &["role=symbol-label"],
        ),
    ]
    .map(|reference| doc.add_entity(reference).unwrap());
    doc.add_entity(text("NOTE 1", 300.0, 200.0)).unwrap();
    // Sheet frame so the extent is a real A3 in paper millimetres.
    doc.add_entity(line(0.0, 0.0, 420.0, 0.0)).unwrap();
    doc.add_entity(line(0.0, 0.0, 0.0, 297.0)).unwrap();
    (doc, placed)
}

/// What recognition makes of the three references of
/// `sheet_of_valves_no_import_placed`: each is boxed as an unknown block,
/// counted, given a location to go to and a connection point for pipe; and
/// the note is the sheet's one piece of lettering -- the name inside the
/// block is none.
fn assert_three_unknown_blocks(recognition: &pid_legend::Recognition, placed: &[Handle; 3]) {
    let boxed: Vec<Handle> = recognition
        .symbols
        .iter()
        .flat_map(|symbol| symbol.handles.iter().copied())
        .collect();
    assert_eq!(boxed, placed, "the symbols are the three references");
    assert!(
        recognition
            .symbols
            .iter()
            .all(|symbol| !symbol.known && symbol.source == BALL_VALVE),
        "{:?}",
        recognition.symbols
    );
    let unknown: Vec<(&str, usize)> = recognition
        .unknown_blocks
        .iter()
        .map(|(what, placements)| (what.as_str(), *placements))
        .collect();
    assert_eq!(unknown, [("SPPID_Ball Valve on Process", 3)]);
    let located: Vec<Handle> = recognition
        .exceptions
        .unknown_blocks
        .values()
        .flatten()
        .flat_map(|location| location.handles.iter().copied())
        .collect();
    assert_eq!(located, placed, "each has a location to go to");
    assert_eq!(recognition.pipes.ports, 3, "a connection point each");
    assert_eq!(
        recognition.lettering, 1,
        "the note, and not the name inside the block"
    );
}

/// A block reference that does not say `role=symbol` is read as it always
/// was, whatever else its record says and whichever block it places: each
/// of the three is an unknown block.
#[test]
fn a_reference_that_is_not_an_imports_symbol_is_read_as_ever() {
    let (sheet, placed) = sheet_of_valves_no_import_placed();
    let recognition = pid_legend::recognise(&sheet, &Rules::builtin());
    assert_eq!(recognition.units_per_mm, 1.0, "an A3 in paper mm");
    assert_three_unknown_blocks(&recognition, &placed);
}

/// A block reference a `.pid` import placed says `role=symbol`, and
/// recognition leaves it out: the sheet reads word for word as it does
/// without the reference -- no symbol, no unknown block, no location to go
/// to, no connection point for pipe. (Listing such a symbol under the name
/// the import gave it is another matter: SPEC-pid-symbol-block §9, Q3.) The
/// role is found wherever the record has it: first, as the import writes it
/// for a symbol the drawing files under no layer; or after the sheet layer
/// and before what the published data adds.
#[test]
fn a_symbol_a_pid_import_placed_is_left_out_of_recognition() {
    let rules = Rules::builtin();
    let (without, placed) = sheet_of_valves_no_import_placed();
    let (mut with, _) = sheet_of_valves_no_import_placed();
    for imported in [
        saying(
            insert(BALL_VALVE, 100.0, 100.0, "PID-SYMBOL"),
            &["role=symbol", "extent=4.00x2.00", "symbol=Ball Valve"],
        ),
        saying(
            insert(BALL_VALVE, 170.0, 100.0, "Process"),
            &[
                "sheet_layer=Process",
                "sheet_layer_oid=12",
                "role=symbol",
                "extent=4.00x2.00",
                "class=PIDInlineComponent",
                "label=V-101",
                "oid=4711",
                "resolved=direct",
                "symbol=Ball Valve",
            ],
        ),
    ] {
        with.add_entity(imported).unwrap();
    }

    let recognition = pid_legend::recognise(&with, &rules);
    assert_three_unknown_blocks(&recognition, &placed);
    assert_eq!(
        format!("{recognition:#?}"),
        format!("{:#?}", pid_legend::recognise(&without, &rules)),
        "the sheet reads as it does without the two"
    );
}

// ── piped block sheet ───────────────────────────────────────────────────

fn insert_turned(name: &str, x: f64, y: f64, layer: &str, rotation: f64) -> EntityType {
    let mut i = Insert::new(name, Vector3::new(x, y, 0.0));
    i.common.layer = layer.to_string();
    i.rotation = rotation;
    EntityType::Insert(i)
}

/// A header on `PIPE-消防` from an open end at x = 10 to a sheet connector at
/// x = 60, lettered `100-FW`; a vent stub off it at x = 20 ending in the air;
/// at x = 30 and x = 45 a branch down through a butterfly valve (turned a
/// quarter, so its connection points face up and down) to an S point --
/// BUV-3101's branch lettered `80-FW` below the valve, BUV-3102's lettered
/// nowhere.
fn piped_block_sheet() -> Document {
    let mut doc = Document::new();
    define_block(
        &mut doc,
        "$VALVE$00000316",
        vec![
            line(-1.25, -0.72, 1.25, -0.72),
            line(1.25, -0.72, 1.25, 0.72),
            line(1.25, 0.72, -1.25, 0.72),
            line(-1.25, 0.72, -1.25, -0.72),
            line(-1.25, -0.72, 1.25, 0.72),
            point(-1.25, 0.0),
            point(1.25, 0.0),
        ],
    );
    define_block(
        &mut doc,
        "$TwtSys$00000132",
        vec![line(0.0, 0.0, 1.0, 1.0), line(0.0, 0.0, 1.0, -1.0)],
    );
    doc.add_entity(line(0.0, 0.0, 420.0, 0.0)).unwrap();
    doc.add_entity(line(0.0, 0.0, 0.0, 297.0)).unwrap();

    let pipe = |doc: &mut Document, x0: f64, y0: f64, x1: f64, y1: f64| {
        doc.add_entity(layered(line(x0, y0, x1, y1), "PIPE-消防"))
            .unwrap();
    };
    pipe(&mut doc, 10.0, 50.0, 30.0, 50.0);
    pipe(&mut doc, 30.0, 50.0, 45.0, 50.0);
    pipe(&mut doc, 45.0, 50.0, 60.0, 50.0);
    pipe(&mut doc, 20.0, 50.0, 20.0, 53.0);
    doc.add_entity(insert("$TwtSys$00000132", 60.0, 50.0, "EQUIP_消防"))
        .unwrap();
    doc.add_entity(text("100-FW", 37.0, 51.5)).unwrap();
    for (x, tag) in [(30.0, "BUV-3101"), (45.0, "BUV-3102")] {
        pipe(&mut doc, x, 50.0, x, 41.25);
        doc.add_entity(insert_turned(
            "$VALVE$00000316",
            x,
            40.0,
            "VALVE_消防",
            std::f64::consts::FRAC_PI_2,
        ))
        .unwrap();
        doc.add_entity(text(tag, x + 2.0, 40.5)).unwrap();
        pipe(&mut doc, x, 38.75, x, 30.0);
        doc.add_entity(circle(x, 27.9, 2.1)).unwrap();
        doc.add_entity(text("S", x, 27.9)).unwrap();
    }
    doc.add_entity(text("80-FW", 31.5, 34.0)).unwrap();
    doc
}

/// Pipe strokes join into runs cut at the valves' connection points, at tees
/// and at open ends; a line number goes to the run it is lettered along and
/// on to the runs that continue it straight through a tee or through a valve,
/// not to a branch; each symbol knows the lines at its connection points.
#[test]
fn pipe_runs_join_symbols_and_carry_the_line_number_lettered_along_them() {
    let doc = piped_block_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(recognition.units_per_mm, 1.0);
    let pipes = &recognition.pipes;
    assert_eq!(pipes.segments, 8);
    // Header in four pieces (open end, vent tee, two branch tees, connector),
    // the vent, two pieces per branch.
    assert_eq!(pipes.runs.len(), 9, "{:?}", pipes.runs);
    assert_eq!((pipes.connected_ports, pipes.ports), (7, 7));
    assert_eq!(pipes.open_ends, 2);

    let symbol = |tag: &str| {
        recognition
            .symbols
            .iter()
            .position(|s| s.tag.as_deref() == Some(tag))
            .unwrap_or_else(|| panic!("no symbol tagged {tag}"))
    };
    let (v1, v2) = (symbol("BUV-3101"), symbol("BUV-3102"));
    let connector = recognition
        .symbols
        .iter()
        .position(|s| s.source == "$TwtSys$00000132")
        .expect("the sheet connector");
    let run_between = |a: pid_pipes::End, b: pid_pipes::End| {
        pipes
            .runs
            .iter()
            .find(|r| r.ends == [a, b] || r.ends == [b, a])
            .unwrap_or_else(|| panic!("no run {a:?} -- {b:?} in {:?}", pipes.runs))
    };
    use pid_pipes::End::{Open, Symbol, Tee};
    // The header: lettered on its middle piece, the same line straight through
    // both tees to the open end and to the connector.
    let middle = run_between(Tee, Tee);
    assert_eq!(middle.numbers, ["100-FW"]);
    assert!((middle.length_mm - 15.0).abs() < 0.01, "{middle:?}");
    let last = run_between(Tee, Symbol(connector));
    assert!(
        last.numbers.is_empty() && last.lines == ["100-FW"],
        "{last:?}"
    );
    assert_eq!(recognition.symbols[connector].lines, ["100-FW"]);
    let mut header_open: Vec<&pid_pipes::Run> = pipes
        .runs
        .iter()
        .filter(|r| r.ends.contains(&Open))
        .collect();
    header_open.sort_by(|a, b| a.length_mm.total_cmp(&b.length_mm));
    assert_eq!(header_open.len(), 2);
    assert!(
        header_open[0].lines.is_empty() && (header_open[0].length_mm - 3.0).abs() < 0.01,
        "the vent stub is a branch and carries no line: {:?}",
        header_open[0]
    );
    assert_eq!(header_open[1].lines, ["100-FW"], "{:?}", header_open[1]);
    // BUV-3101: 80-FW lettered below the valve, carried up through the valve
    // to the piece above it -- but not on to the header, which it branches
    // off.
    let below = run_between(Symbol(v1), Symbol(symbol_s(&recognition, 30.0)));
    assert_eq!(below.numbers, ["80-FW"]);
    let above = run_between(Tee, Symbol(v1));
    assert!(
        above.numbers.is_empty() && above.lines == ["80-FW"],
        "{above:?}"
    );
    assert_eq!(recognition.symbols[v1].lines, ["80-FW"]);
    assert_eq!(
        recognition.symbols[symbol_s(&recognition, 30.0)].lines,
        ["80-FW"]
    );
    // BUV-3102: nothing lettered on its branch, so no line -- the header's
    // number does not turn down a branch.
    let above2 = run_between(Tee, Symbol(v2));
    assert!(above2.lines.is_empty(), "{above2:?}");
    assert!(recognition.symbols[v2].lines.is_empty());
    assert!(recognition.symbols[symbol_s(&recognition, 45.0)]
        .lines
        .is_empty());
}

/// A marked group replaces the ordinary block symbol rather than adding a
/// duplicate. Its auto tag is read from current lettering (not the cached
/// description), and the block's placed POINT ports still cut and name pipe.
#[test]
fn a_grouped_block_owns_its_tag_body_and_pipe_ports() {
    let mut doc = piped_block_sheet();
    let valve = doc
        .model_space_entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert)
                if insert.block_name == "$VALVE$00000316"
                    && (insert.insert_point.x - 30.0).abs() < 1e-9 =>
            {
                Some(insert.common.handle)
            }
            _ => None,
        })
        .expect("the first butterfly valve");
    let lettering = doc
        .model_space_entities()
        .find_map(|entity| match entity {
            EntityType::Text(text) if text.value == "BUV-3101" => Some(text.common.handle),
            _ => None,
        })
        .expect("the valve's tag");
    let group_handle = group(
        &mut doc,
        "VALVE-OVERRIDE",
        "tagName=STALE-CACHE;tagSource=auto",
        vec![valve, lettering],
    );
    if let Some(ObjectType::Group(group)) = doc.objects.get_mut(&group_handle) {
        // acadrust's DXF reader currently leaves this empty; the dictionary
        // key still names the group.
        group.name.clear();
    }

    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(count(&recognition, "butterfly"), 2);
    assert_eq!(tags_of(&recognition, "butterfly"), ["BUV-3101", "BUV-3102"]);
    let grouped = recognition
        .symbols
        .iter()
        .find(|symbol| symbol.source == "group VALVE-OVERRIDE")
        .expect("the group is the symbol");
    assert_eq!(grouped.tag.as_deref(), Some("BUV-3101"));
    assert_eq!(grouped.tag_distance_mm, Some(0.0));
    assert_eq!(grouped.handles, [valve]);
    assert_eq!(grouped.tag_handles, [lettering]);
    assert_eq!(grouped.lines, ["80-FW"]);
    assert_eq!(
        grouped
            .group
            .as_ref()
            .map(|origin| (origin.name.as_str(), origin.tag_source)),
        Some(("VALVE-OVERRIDE", pid_legend::TagSource::Auto))
    );
    assert_eq!(
        (recognition.pipes.connected_ports, recognition.pipes.ports),
        (7, 7),
        "grouping did not lose either block POINT"
    );
    assert!(
        recognition
            .symbols
            .iter()
            .all(|symbol| symbol.source != "$VALVE$00000316" || symbol.at.0 != 30.0),
        "the grouped INSERT is not recognised a second time"
    );

    let Some(ObjectType::Group(group)) = doc.objects.get_mut(&group_handle) else {
        panic!("group disappeared");
    };
    group.description = "tagName=BUV-3999;tagSource=manual".to_string();
    let recognition = pid_legend::recognise(&doc, &rules);
    let grouped = recognition
        .symbols
        .iter()
        .find(|symbol| symbol.source == "group VALVE-OVERRIDE")
        .unwrap();
    assert_eq!(grouped.tag.as_deref(), Some("BUV-3999"));
    assert_eq!(
        grouped.group.as_ref().map(|origin| origin.tag_source),
        Some(pid_legend::TagSource::Manual)
    );
    assert!(pid_legend::report(&recognition)
        .iter()
        .any(|line| line == "  GROUP 1 manual symbols, 1 tagged (1 manual tags)"));
}

/// The runs are drawn in with the legend: a polyline per run on a layer per
/// line number in a colour of its own, the runs on no line in grey, a ring
/// at every open end -- and `clear` takes them off with the rectangles.
#[test]
fn pipe_runs_are_drawn_on_a_layer_per_line_number_and_come_off_again() {
    let mut doc = piped_block_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    let before = doc.entity_count();
    let added = pid_legend::apply(&mut doc, &recognition, &rules);
    // A rectangle and a label per symbol, a polyline per run (none carries
    // two lines here), a ring at each of the two open ends.
    assert_eq!(added, recognition.symbols.len() * 2 + 9 + 2);

    let on = |doc: &Document, layer: &str| -> Vec<EntityType> {
        doc.model_space_entities()
            .filter(|e| e.common().layer == layer)
            .cloned()
            .collect()
    };
    let open_polylines = |es: &[EntityType]| {
        es.iter()
            .filter(|e| matches!(e, EntityType::LwPolyline(p) if !p.is_closed))
            .count()
    };
    fn rings(es: &[EntityType]) -> Vec<&Circle> {
        es.iter()
            .filter_map(|e| match e {
                EntityType::Circle(c) => Some(c),
                _ => None,
            })
            .collect()
    }
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;

    // 100-FW: the header's four pieces, ringed where it starts in the air
    // at x = 10; the middle piece runs tee to tee, x = 30 to x = 45.
    let header = on(&doc, "PID-PIPE-100-FW");
    assert_eq!(open_polylines(&header), 4, "{header:?}");
    let header_rings = rings(&header);
    assert_eq!(header_rings.len(), 1);
    assert!(
        near(header_rings[0].center.x, 10.0)
            && near(header_rings[0].center.y, 50.0)
            && near(header_rings[0].radius, 0.6),
        "{:?}",
        header_rings[0]
    );
    assert!(header.iter().any(|e| match e {
        EntityType::LwPolyline(p) => {
            let mut xs: Vec<f64> = p.vertices.iter().map(|v| v.location.x).collect();
            xs.sort_by(f64::total_cmp);
            xs.len() == 2 && near(xs[0], 30.0) && near(xs[1], 45.0)
        }
        _ => false,
    }));
    // 80-FW: the two pieces either side of BUV-3101, no open end.
    let branch = on(&doc, "PID-PIPE-80-FW");
    assert_eq!(open_polylines(&branch), 2, "{branch:?}");
    assert!(rings(&branch).is_empty());
    // No line: the vent stub, ringed where it stops at (20, 53), and both
    // pieces of BUV-3102's unlettered branch; grey.
    let none = on(&doc, pid_legend::PIPE_NONE_LAYER);
    assert_eq!(open_polylines(&none), 3, "{none:?}");
    let none_rings = rings(&none);
    assert_eq!(none_rings.len(), 1);
    assert!(near(none_rings[0].center.x, 20.0) && near(none_rings[0].center.y, 53.0));
    let colour = |name: &str| {
        doc.layers
            .get(name)
            .unwrap_or_else(|| panic!("{name}"))
            .color
    };
    assert_eq!(
        colour(pid_legend::PIPE_NONE_LAYER),
        Color::Rgb {
            r: 128,
            g: 128,
            b: 128
        }
    );
    assert_ne!(colour("PID-PIPE-100-FW"), colour("PID-PIPE-80-FW"));
    assert_ne!(
        colour("PID-PIPE-100-FW"),
        colour(pid_legend::PIPE_NONE_LAYER)
    );
    // Every run and ring is there, all ByLayer.
    let pipe_entities: Vec<&EntityType> = doc
        .model_space_entities()
        .filter(|e| e.common().layer.starts_with(pid_legend::PIPE_LAYER_PREFIX))
        .collect();
    assert_eq!(pipe_entities.len(), 11);
    assert!(pipe_entities
        .iter()
        .all(|e| e.common().color == Color::ByLayer));

    assert_eq!(pid_legend::clear(&mut doc), added);
    assert_eq!(doc.entity_count(), before);
    assert!(doc
        .model_space_entities()
        .all(|e| !pid_legend::is_legend_layer(&e.common().layer)));
}

/// A header on `PIPE-消防` from an open end at x = 10 to one at x = 60,
/// lettered `150-FW`; at x = 30 a vent stub hangs off it, turned a quarter
/// to point down and drawn the way TWT draws it -- a 12.15 mm stem from the
/// insertion point and a cup closed 1.23 mm past the stem's end -- with the
/// pipe stroke drawn over the stem right through to the cup's closed end.
fn vented_block_sheet() -> Document {
    let mut doc = Document::new();
    define_block(
        &mut doc,
        "$Standard$00000144",
        vec![
            line(-12.15, 0.0, 0.0, 0.0),
            line(-13.38, 1.26, -13.38, -1.26),
            line(-13.38, -1.26, -12.15, -1.26),
            line(-13.38, 1.26, -12.15, 1.26),
        ],
    );
    doc.add_entity(line(0.0, 0.0, 420.0, 0.0)).unwrap();
    doc.add_entity(line(0.0, 0.0, 0.0, 297.0)).unwrap();
    let pipe = |doc: &mut Document, x0: f64, y0: f64, x1: f64, y1: f64| {
        doc.add_entity(layered(line(x0, y0, x1, y1), "PIPE-消防"))
            .unwrap();
    };
    pipe(&mut doc, 10.0, 50.0, 30.0, 50.0);
    pipe(&mut doc, 30.0, 50.0, 60.0, 50.0);
    doc.add_entity(text("150-FW", 40.0, 51.5)).unwrap();
    doc.add_entity(insert_turned(
        "$Standard$00000144",
        30.0,
        50.0,
        "EQUIP_消防",
        std::f64::consts::FRAC_PI_2,
    ))
    .unwrap();
    pipe(&mut doc, 30.0, 50.0, 30.0, 50.0 - 13.38);
    doc
}

/// A block without a `POINT` joins pipe at its insertion point -- unless its
/// rule says `"port": "stem-end"`, as the vent stub's does: the pipe is drawn
/// over the stub's stem right through to the closed end of its cup, 13 mm
/// from the insertion point, and that is where the run must meet it instead
/// of stopping in the air.
#[test]
fn a_vent_stub_joins_the_pipe_at_the_far_end_of_its_stem() {
    let doc = vented_block_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    let vent = recognition
        .symbols
        .iter()
        .position(|s| s.source == "$Standard$00000144")
        .expect("the vent stub");
    assert_eq!(recognition.symbols[vent].class, "vent");
    let pipes = &recognition.pipes;
    assert_eq!((pipes.connected_ports, pipes.ports), (1, 1));
    // The header in two pieces either side of the tee, and the piece down the
    // stem to the vent: only the header's two ends are in the air.
    assert_eq!(pipes.runs.len(), 3, "{:?}", pipes.runs);
    assert_eq!(pipes.open_ends, 2, "{:?}", pipes.runs);
    let stem = pipes
        .runs
        .iter()
        .find(|r| r.ends.contains(&pid_pipes::End::Symbol(vent)))
        .unwrap_or_else(|| panic!("no run reaches the vent: {:?}", pipes.runs));
    assert!(stem.ends.contains(&pid_pipes::End::Tee), "{stem:?}");
    assert!((stem.length_mm - 13.38).abs() < 0.01, "{stem:?}");
    let far = if stem.ends[0] == pid_pipes::End::Symbol(vent) {
        stem.path[0]
    } else {
        stem.path[stem.path.len() - 1]
    };
    assert!(
        (far.0 - 30.0).abs() < 1e-6 && (far.1 - 36.62).abs() < 1e-6,
        "the run meets the vent at the cup's closed end: {far:?}"
    );
    // The stem is a branch off the header: its number does not turn down it.
    assert!(stem.lines.is_empty(), "{stem:?}");
    assert!(recognition.symbols[vent].lines.is_empty());

    // Without the rule the port is the insertion point, up on the header, and
    // the pipe's end in the cup is one more open end.
    let mut plain = Rules::builtin();
    plain.blocks.get_mut("$Standard$00000144").unwrap().port = None;
    let without = pid_legend::recognise(&doc, &plain);
    assert_eq!(without.pipes.open_ends, 3, "{:?}", without.pipes.runs);
}

/// A loading-island sheet: a header on `PIPE-工艺` from an open end at x = 10
/// to one at x = 60 through a butterfly valve at x = 35, lettered
/// `100-CGA-0319-A1` left of the valve and `80-CGA-0319-A1` right of it --
/// the islands' spelling, a 4-digit sequence number -- with the bare
/// `100-CGA-0319` written under the right piece; and below it a second
/// header lettered `200-FS-31001-A2`, the tank farms' 5-digit spelling.
fn loading_island_pipe_sheet() -> Document {
    let mut doc = Document::new();
    define_block(
        &mut doc,
        "$VALVE$00000316",
        vec![
            line(-1.25, -0.72, 1.25, -0.72),
            line(1.25, -0.72, 1.25, 0.72),
            line(1.25, 0.72, -1.25, 0.72),
            line(-1.25, 0.72, -1.25, -0.72),
            line(-1.25, -0.72, 1.25, 0.72),
            point(-1.25, 0.0),
            point(1.25, 0.0),
        ],
    );
    doc.add_entity(line(0.0, 0.0, 420.0, 0.0)).unwrap();
    doc.add_entity(line(0.0, 0.0, 0.0, 297.0)).unwrap();
    let pipe = |doc: &mut Document, x0: f64, y0: f64, x1: f64, y1: f64| {
        doc.add_entity(layered(line(x0, y0, x1, y1), "PIPE-工艺"))
            .unwrap();
    };
    pipe(&mut doc, 10.0, 50.0, 33.75, 50.0);
    doc.add_entity(insert("$VALVE$00000316", 35.0, 50.0, "VALVE_工艺"))
        .unwrap();
    doc.add_entity(text("BUV-0319", 35.0, 47.5)).unwrap();
    pipe(&mut doc, 36.25, 50.0, 60.0, 50.0);
    doc.add_entity(text("100-CGA-0319-A1", 18.0, 51.5)).unwrap();
    doc.add_entity(text("80-CGA-0319-A1", 45.0, 51.5)).unwrap();
    doc.add_entity(text("100-CGA-0319", 50.0, 48.0)).unwrap();
    pipe(&mut doc, 10.0, 30.0, 60.0, 30.0);
    doc.add_entity(text("200-FS-31001-A2", 35.0, 31.5)).unwrap();
    doc
}

/// The loading islands letter their line numbers with a 4-digit sequence
/// number, `100-CGA-0319-A1`: the built-in rules' second pattern reads them,
/// and the family template unites the two sizes either side of the valve as
/// `CGA-0319` -- beside the tank farms' 5-digit spelling on the same sheet,
/// a family of its own. The bare `100-CGA-0319`, with no class, is no line
/// number under either pattern.
#[test]
fn loading_island_line_numbers_with_a_four_digit_sequence_are_read_and_familied() {
    let doc = loading_island_pipe_sheet();
    let rules = Rules::builtin();
    // The compiled-in JSON spells the same patterns as the code's default.
    assert!(rules
        .pipes
        .number_pattern
        .iter()
        .map(String::as_str)
        .eq(pid_pipes::DEFAULT_NUMBER_PATTERN));
    assert_eq!(rules.pipes.family, "{service}-{seq}");

    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(recognition.units_per_mm, 1.0);
    let pipes = &recognition.pipes;
    assert_eq!(pipes.segments, 3);
    assert_eq!(pipes.runs.len(), 3, "{:?}", pipes.runs);
    assert_eq!((pipes.connected_ports, pipes.ports), (2, 2));
    assert_eq!(pipes.open_ends, 4, "{:?}", pipes.runs);

    let numbered = |number: &str| {
        pipes
            .runs
            .iter()
            .find(|r| r.numbers.iter().any(|n| n == number))
            .unwrap_or_else(|| panic!("no run lettered {number} in {:?}", pipes.runs))
    };
    let left = numbered("100-CGA-0319-A1");
    let right = numbered("80-CGA-0319-A1");
    let farm = numbered("200-FS-31001-A2");
    assert_eq!(left.numbers, ["100-CGA-0319-A1"]);
    assert_eq!(
        right.numbers,
        ["80-CGA-0319-A1"],
        "the bare 100-CGA-0319 is no line number"
    );
    // Each piece keeps its own number through the valve; the valve sits on
    // both.
    assert_eq!(left.lines, ["100-CGA-0319-A1"]);
    assert_eq!(right.lines, ["80-CGA-0319-A1"]);
    assert_eq!(farm.lines, ["200-FS-31001-A2"]);
    let valve = recognition
        .symbols
        .iter()
        .find(|s| s.tag.as_deref() == Some("BUV-0319"))
        .expect("the valve tagged BUV-0319");
    let mut valve_lines = valve.lines.clone();
    valve_lines.sort();
    assert_eq!(valve_lines, ["100-CGA-0319-A1", "80-CGA-0319-A1"]);

    // The families the panel and PIDLINE read off the index: both sizes of
    // the island line are one, the farm line another.
    assert_eq!(pipes.family_of("100-CGA-0319-A1"), "CGA-0319");
    assert_eq!(pipes.family_of("80-CGA-0319-A1"), "CGA-0319");
    assert_eq!(pipes.family_of("200-FS-31001-A2"), "FS-31001");
    let families = pipes.by_family();
    assert_eq!(
        families.keys().collect::<Vec<_>>(),
        ["CGA-0319", "FS-31001"]
    );
    assert_eq!(
        families["CGA-0319"].keys().copied().collect::<Vec<_>>(),
        ["100-CGA-0319-A1", "80-CGA-0319-A1"]
    );
    assert_eq!(families["FS-31001"].len(), 1);
}

/// The S point (circle) at x on the piped block sheet.
fn symbol_s(recognition: &pid_legend::Recognition, x: f64) -> usize {
    recognition
        .symbols
        .iter()
        .position(|s| s.source.starts_with("circle") && (s.at.0 - x).abs() < 0.01)
        .unwrap_or_else(|| panic!("no S point at x = {x}"))
}

// ── exploded sheet ──────────────────────────────────────────────────────

fn layered(mut entity: EntityType, layer: &str) -> EntityType {
    entity.common_mut().layer = layer.to_string();
    entity
}

/// A bowtie valve of four touching lines, 2.4 x 1.2 mm about (x, y), turned
/// by `turn`.
fn bowtie(doc: &mut Document, x: f64, y: f64, turn: fn((f64, f64)) -> (f64, f64)) {
    let p = |dx: f64, dy: f64| {
        let (tx, ty) = turn((dx, dy));
        (x + tx, y + ty)
    };
    for (a, b) in [
        (p(-1.2, -0.6), p(-1.2, 0.6)),
        (p(-1.2, 0.6), p(1.2, -0.6)),
        (p(1.2, -0.6), p(1.2, 0.6)),
        (p(1.2, 0.6), p(-1.2, -0.6)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "DEVICE"))
            .unwrap();
    }
}

/// A ball valve the way the loading-island sheets draw one: two uprights
/// 2.8 mm apart, a 0.4 mm ball in the middle, and four half-diagonals from
/// the corners to the ball's rim. Seven strokes about (x, y), turned by
/// `turn`.
fn ball_valve(doc: &mut Document, x: f64, y: f64, turn: fn((f64, f64)) -> (f64, f64)) {
    let _handles = ball_valve_handles(doc, x, y, turn);
}

fn ball_valve_handles(
    doc: &mut Document,
    x: f64,
    y: f64,
    turn: fn((f64, f64)) -> (f64, f64),
) -> Vec<Handle> {
    let p = |dx: f64, dy: f64| {
        let (tx, ty) = turn((dx, dy));
        (x + tx, y + ty)
    };
    // A corner is 1.565 mm from the centre; the rim point on the way to it
    // is 0.4 mm out along the same direction.
    let (rx, ry) = (0.4 * 1.4 / 1.565, 0.4 * 0.7 / 1.565);
    let mut handles = Vec::new();
    for (a, b) in [
        (p(-1.4, -0.7), p(-1.4, 0.7)),
        (p(1.4, -0.7), p(1.4, 0.7)),
        (p(-1.4, -0.7), p(-rx, -ry)),
        (p(-1.4, 0.7), p(-rx, ry)),
        (p(1.4, -0.7), p(rx, -ry)),
        (p(1.4, 0.7), p(rx, ry)),
    ] {
        handles.push(
            doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "DEVICE"))
                .unwrap(),
        );
    }
    handles.push(
        doc.add_entity(layered(circle(x, y, 0.4), "DEVICE"))
            .unwrap(),
    );
    handles
}

/// A triangle of three touching lines, 2 mm, about (x, y).
fn triangle(doc: &mut Document, x: f64, y: f64) {
    for (a, b) in [
        ((x - 1.0, y - 1.0), (x + 1.0, y - 1.0)),
        ((x + 1.0, y - 1.0), (x, y + 1.0)),
        ((x, y + 1.0), (x - 1.0, y - 1.0)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "DEVICE"))
            .unwrap();
    }
}

/// A sheet in paper millimetres whose symbols are loose strokes, the way the
/// loading-island sheets are drawn: ball valves lettered BV, a check valve,
/// an XV bubble and a motor mark, a pump with its number, a shape the rules
/// do not name repeated three times, and one that occurs once.
fn exploded_sheet() -> Document {
    let mut doc = Document::new();
    // Frame, so the extent is an A3 in paper mm; "A" is a skipped layer.
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();

    // Two ball valves on a pipe run, 9 mm apart, tags lettered beside them;
    // the pipe stubs between are straight axis runs and must not chain them.
    bowtie(&mut doc, 20.0, 20.0, |(x, y)| (x, y));
    bowtie(&mut doc, 29.0, 20.0, |(x, y)| (-y, x));
    doc.add_entity(layered(line(21.2, 20.0, 27.8, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(10.0, 20.0, 18.8, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(text("BV0301", 18.0, 22.0), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("BV0302", 27.0, 23.0), "DEVICE"))
        .unwrap();
    // A check valve: the same bowtie, named by its tag alone.
    bowtie(&mut doc, 60.0, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(text("CV0301", 58.0, 22.5), "DEVICE"))
        .unwrap();

    // An XV bubble (small, as this family draws them) and a motor mark.
    doc.add_entity(circle(80.0, 30.0, 2.45)).unwrap();
    doc.add_entity(text("XV", 80.0, 30.8)).unwrap();
    doc.add_entity(text("0301", 80.0, 29.0)).unwrap();
    doc.add_entity(circle(80.0, 24.0, 1.0)).unwrap();
    doc.add_entity(text("M", 80.0, 24.0)).unwrap();

    // A pump, its number lettered below.
    doc.add_entity(circle(120.0, 60.0, 5.2)).unwrap();
    doc.add_entity(layered(text("P-0301", 118.0, 50.0), "DEVICE"))
        .unwrap();

    // Three of a shape nobody has named, one of them mirrored.
    triangle(&mut doc, 150.0, 100.0);
    triangle(&mut doc, 170.0, 100.0);
    for (a, b) in [
        ((189.0, 101.0), (191.0, 101.0)),
        ((191.0, 101.0), (190.0, 99.0)),
        ((190.0, 99.0), (189.0, 101.0)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "DEVICE"))
            .unwrap();
    }
    // And a one-off: a lone pentagon-ish zigzag.
    for (a, b) in [
        ((200.0, 200.0), (201.0, 202.0)),
        ((201.0, 202.0), (202.5, 200.3)),
        ((202.5, 200.3), (203.0, 202.0)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "DEVICE"))
            .unwrap();
    }
    doc
}

#[test]
fn exploded_sheet_symbols_are_named_by_their_tags_or_boxed_by_shape() {
    let doc = exploded_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(recognition.units_per_mm, 1.0);

    // Tags name the strokes beside them, one to one.
    assert_eq!(
        count(&recognition, "ball-valve"),
        2,
        "{:?}",
        recognition.symbols
    );
    assert_eq!(tags_of(&recognition, "ball-valve"), ["BV0301", "BV0302"]);
    let left = recognition
        .symbols
        .iter()
        .find(|s| s.class == "ball-valve" && s.at.0 < 25.0)
        .unwrap();
    assert_eq!(left.tag.as_deref(), Some("BV0301"));
    assert!((left.bbox.0 - 18.8).abs() < 0.01 && (left.bbox.2 - 21.2).abs() < 0.01);
    assert_eq!(count(&recognition, "check-valve"), 1);
    assert_eq!(tags_of(&recognition, "check-valve"), ["CV0301"]);

    // Small circles are told apart by their lettering.
    assert_eq!(tags_of(&recognition, "bubble"), ["XV-0301"]);
    assert_eq!(count(&recognition, "motor"), 1);
    assert_eq!(tags_of(&recognition, "pump"), ["P-0301"]);

    // The repeated unnamed shape is boxed under one id, the one-off is not.
    let shapes: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| pid_legend::is_shape_class(&s.class))
        .collect();
    assert_eq!(shapes.len(), 3, "{shapes:?}");
    let ids: BTreeSet<&str> = shapes.iter().map(|s| s.class.as_str()).collect();
    assert_eq!(ids.len(), 1, "the mirrored one has the same id: {ids:?}");
    assert!(shapes
        .iter()
        .all(|s| !s.known && s.color != [255, 255, 255]));
    assert_eq!(recognition.unknown_shapes.len(), 1);
    assert_eq!(recognition.unknown_shapes[0].count, 3);
    assert_eq!(recognition.unknown_shapes[0].strokes, 3);
    let locations = &recognition.exceptions.unknown_shapes[&recognition.unknown_shapes[0].id];
    assert_eq!(locations.len(), 3);
    assert!(locations
        .iter()
        .all(|location| !location.handles.is_empty()));
    assert!(locations
        .iter()
        .all(|location| shapes.iter().any(|shape| shape.bbox == location.bbox)));
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );

    let lines = pid_legend::report(&recognition);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("UNKNOWN SHAPE") && l.contains("x3")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("球阀 (ball-valve) x2  tagged 2/2")),
        "{lines:?}"
    );
}

/// Group membership is stronger than geometric proximity on an exploded
/// sheet: grouped strokes and lettering disappear from the automatic pools,
/// while nearby ungrouped symbols are still recognised normally. A marked
/// group with an empty tag remains one explicit UNTAGGED symbol.
#[test]
fn manual_groups_override_exploded_pairing_and_leave_other_shapes_automatic() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();

    let mut forced = ball_valve_handles(&mut doc, 20.0, 20.0, |point| point);
    let forced_tag = doc
        .add_entity(layered(text("BV0301", 28.0, 22.0), "DEVICE"))
        .unwrap();
    forced.push(forced_tag);
    group(
        &mut doc,
        "FORCED-BALL",
        "tagName=OLD;tagSource=auto",
        forced,
    );

    // BV0301 is much nearer this valve than the grouped one, but is already
    // owned by FORCED-BALL and cannot be paired here.
    ball_valve(&mut doc, 30.0, 20.0, |point| point);
    ball_valve(&mut doc, 50.0, 20.0, |point| point);
    doc.add_entity(layered(text("BV0302", 48.0, 22.0), "DEVICE"))
        .unwrap();

    let untagged = ball_valve_handles(&mut doc, 80.0, 20.0, |point| point);
    group(
        &mut doc,
        "UNTAGGED-BY-HAND",
        "tagName=;tagSource=auto",
        untagged,
    );

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(count(&recognition, "ball-valve"), 3);
    assert_eq!(tags_of(&recognition, "ball-valve"), ["BV0301", "BV0302"]);
    let forced = recognition
        .symbols
        .iter()
        .find(|symbol| symbol.source == "group FORCED-BALL")
        .expect("the forced group");
    assert_eq!(forced.class, "ball-valve");
    assert_eq!(forced.tag.as_deref(), Some("BV0301"));
    assert_eq!(forced.handles.len(), 7);
    assert_eq!(forced.tag_handles, [forced_tag]);

    let nearby = recognition
        .symbols
        .iter()
        .find(|symbol| symbol.class == "ball-valve" && (symbol.at.0 - 30.0).abs() < 0.01)
        .expect("the nearby ungrouped valve");
    assert_eq!(nearby.tag, None, "the grouped tag cannot be stolen");
    assert!(nearby.source.starts_with("shape "));

    let explicit_untagged = recognition
        .symbols
        .iter()
        .find(|symbol| symbol.source == "group UNTAGGED-BY-HAND")
        .expect("an empty tag still marks a group");
    assert_eq!(explicit_untagged.class, "manual");
    assert_eq!(explicit_untagged.tag, None);
    assert!(explicit_untagged.wants_tag && explicit_untagged.report_untagged);
    assert!(recognition.unknown_shapes.is_empty());
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );
    assert!(pid_legend::report(&recognition)
        .iter()
        .any(|line| line == "  GROUP 2 manual symbols, 1 tagged (0 manual tags)"));
}

#[test]
fn the_shape_dictionary_names_or_drops_a_shape_by_its_id() {
    let doc = exploded_sheet();
    let mut rules = Rules::builtin();
    let first = pid_legend::recognise(&doc, &rules);
    let id = first.unknown_shapes[0].id.clone();

    // Named: the three triangles become a class of their own, on their layer.
    let shapes = rules.shapes.as_mut().unwrap();
    shapes.dictionary.insert(
        id.clone(),
        serde_json::from_str(r#"{"class":"vent-hood","label":"放空罩","color":[1,2,3]}"#).unwrap(),
    );
    let named = pid_legend::recognise(&doc, &rules);
    assert_eq!(count(&named, "vent-hood"), 3);
    assert!(named.unknown_shapes.is_empty());
    assert!(named
        .symbols
        .iter()
        .all(|s| !pid_legend::is_shape_class(&s.class)));

    // Dropped: class "ignore" means it is not a symbol at all.
    rules.shapes.as_mut().unwrap().dictionary.insert(
        id,
        serde_json::from_str(r#"{"class":"ignore","label":"-","color":[0,0,0]}"#).unwrap(),
    );
    let dropped = pid_legend::recognise(&doc, &rules);
    assert_eq!(count(&dropped, "vent-hood"), 0);
    assert!(dropped.unknown_shapes.is_empty());
    assert_eq!(dropped.symbols.len(), first.symbols.len() - 3);
}

/// A shape several classes are drawn with. Named without `any_tag`, it sits
/// out the pairing of other classes' tags: the tag lettered beside it goes to
/// the unnamed shape further off. With `any_tag` -- under its id or under its
/// family -- the nearer shape takes the tag and the tag's class, and the ones
/// with no tag are what the dictionary says.
#[test]
fn a_named_shape_takes_another_classes_tag_only_with_any_tag() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    triangle(&mut doc, 150.0, 100.0);
    triangle(&mut doc, 190.0, 100.0);
    triangle(&mut doc, 210.0, 100.0);
    bowtie(&mut doc, 156.0, 100.0, |(x, y)| (x, y));

    // No dictionary but this test's own, whatever the built-in one names.
    let mut rules = Rules::builtin();
    rules.shapes.as_mut().unwrap().dictionary.clear();
    let first = pid_legend::recognise(&doc, &rules);
    assert_eq!(first.unknown_shapes.len(), 1, "{:?}", first.unknown_shapes);
    assert_eq!(first.unknown_shapes[0].count, 3);
    let id = first.unknown_shapes[0].id.clone();
    let family = first.unknown_shapes[0].family.clone();
    assert!(family.starts_with('~') && family != id);

    // A ball valve's tag 2.7 mm from the first triangle, 7.4 mm from the bowtie.
    doc.add_entity(layered(text("BV0301", 149.0, 102.5), "DEVICE"))
        .unwrap();
    let with = |key: &str, rule: &str| {
        let mut rules = rules.clone();
        rules
            .shapes
            .as_mut()
            .unwrap()
            .dictionary
            .insert(key.to_string(), serde_json::from_str(rule).unwrap());
        pid_legend::recognise(&doc, &rules)
    };
    let tagged_x = |recognition: &pid_legend::Recognition| {
        assert_eq!(tags_of(recognition, "ball-valve"), ["BV0301"]);
        assert_eq!(count(recognition, "ball-valve"), 1);
        recognition
            .symbols
            .iter()
            .find(|s| s.class == "ball-valve")
            .unwrap()
            .at
            .0
    };

    let own_class_only = with(&id, r#"{"class":"gate","label":"闸阀","color":[1,2,3]}"#);
    assert_eq!(count(&own_class_only, "gate"), 3);
    assert!((tagged_x(&own_class_only) - 156.0).abs() < 0.01);

    for key in [&id, &family] {
        let any = with(
            key,
            r#"{"class":"gate","label":"闸阀","color":[1,2,3],"any_tag":true}"#,
        );
        assert_eq!(count(&any, "gate"), 2, "{key}");
        assert!((tagged_x(&any) - 150.0).abs() < 0.01, "{key}");
    }
}

/// A gauge taps a header between two valves: its leader runs from the
/// bubble's rim down to the pipe and ends on it, and a signal line hangs off
/// the leader. The leader and what hangs off it are instrumentation; the
/// header it ends on is not -- it is traced from valve to valve and carries
/// the line number lettered along it, sequence number of seven digits,
/// insulation code and all.
#[test]
fn a_gauge_leader_does_not_take_the_header_it_taps() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    ball_valve(&mut doc, 20.0, 20.0, |point| point);
    ball_valve(&mut doc, 80.0, 20.0, |point| point);
    doc.add_entity(layered(text("BV0301", 18.0, 22.5), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("BV0302", 78.0, 22.5), "DEVICE"))
        .unwrap();
    // The header, from one valve's upright to the other's.
    doc.add_entity(layered(line(21.4, 20.0, 78.6, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(text("25-CI-0802103-B5-EH40", 30.0, 21.0), "0"))
        .unwrap();
    // The gauge 12 mm above it, its leader down to the header, and a signal
    // line off the leader.
    doc.add_entity(circle(50.0, 32.0, 2.45)).unwrap();
    doc.add_entity(text("PG", 50.0, 32.8)).unwrap();
    doc.add_entity(text("0301", 50.0, 31.0)).unwrap();
    doc.add_entity(layered(line(50.0, 29.55, 50.0, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(50.0, 25.0, 62.0, 25.0), "0"))
        .unwrap();

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(tags_of(&recognition, "ball-valve"), ["BV0301", "BV0302"]);
    assert_eq!(tags_of(&recognition, "bubble"), ["PG-0301"]);
    let valve = |tag: &str| {
        recognition
            .symbols
            .iter()
            .position(|s| s.tag.as_deref() == Some(tag))
            .unwrap_or_else(|| panic!("no symbol tagged {tag}"))
    };
    let (first, second) = (valve("BV0301"), valve("BV0302"));
    let pipes = &recognition.pipes;
    use pid_pipes::End::Symbol;
    let header = pipes
        .runs
        .iter()
        .find(|r| {
            r.ends == [Symbol(first), Symbol(second)] || r.ends == [Symbol(second), Symbol(first)]
        })
        .unwrap_or_else(|| panic!("no run from valve to valve in {:?}", pipes.runs));
    assert!((header.length_mm - 57.2).abs() < 0.01, "{header:?}");
    assert_eq!(header.numbers, ["25-CI-0802103-B5-EH40"]);
    assert_eq!(pipes.family_of("25-CI-0802103-B5-EH40"), "CI-0802103");
    assert_eq!(
        pipes.runs.len(),
        1,
        "the leader and the signal line off it are not pipe: {:?}",
        pipes.runs
    );
}

/// A panel-mounted bubble is a circle in a square with a line across it. The
/// square and the line are strokes of the bubble: they are among its
/// entities, each bubble's its own though two squares share a side, and they
/// are no shape of their own. A stroke that ends on the square is a signal
/// line, as one that ends on a bubble's rim is, with whatever hangs off it;
/// the header below is the only pipe on the sheet. A square drawn as a block
/// reference -- a block the rules do not count a symbol -- frames its bubble
/// just the same and is among the bubble's entities.
#[test]
fn a_panel_bubbles_square_is_its_own_and_a_stroke_off_it_is_a_leader() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    ball_valve(&mut doc, 20.0, 20.0, |point| point);
    ball_valve(&mut doc, 80.0, 20.0, |point| point);
    doc.add_entity(layered(text("BV0301", 18.0, 22.5), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("BV0302", 78.0, 22.5), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(line(21.4, 20.0, 78.6, 20.0), "0"))
        .unwrap();
    // Two panel bubbles side by side, their squares sharing a side.
    let mut drawn = Vec::new();
    for (letters, cx) in [("HS", 50.0), ("ZI", 57.7)] {
        doc.add_entity(circle(cx, 60.0, 3.85)).unwrap();
        doc.add_entity(text(letters, cx, 60.8)).unwrap();
        doc.add_entity(text("0301", cx, 59.0)).unwrap();
        let square = doc
            .add_entity(layered(
                polyline(
                    &[
                        (cx - 3.85, 56.15),
                        (cx + 3.85, 56.15),
                        (cx + 3.85, 63.85),
                        (cx - 3.85, 63.85),
                    ],
                    true,
                ),
                "0",
            ))
            .unwrap();
        let across = doc
            .add_entity(layered(line(cx - 3.85, 60.0, cx + 3.85, 60.0), "0"))
            .unwrap();
        drawn.push((format!("{letters}-0301"), square, across));
    }
    // A signal line off the first square's lower side, 2 mm along from where
    // the circle touches it, and another hanging off that one.
    doc.add_entity(layered(line(52.0, 56.15, 52.0, 40.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(52.0, 45.0, 70.0, 45.0), "0"))
        .unwrap();
    // A third bubble whose square is a block reference.
    define_block(
        &mut doc,
        "SQUARE",
        vec![
            line(-3.85, -3.85, 3.85, -3.85),
            line(3.85, -3.85, 3.85, 3.85),
            line(3.85, 3.85, -3.85, 3.85),
            line(-3.85, 3.85, -3.85, -3.85),
        ],
    );
    doc.add_entity(circle(90.0, 60.0, 3.85)).unwrap();
    doc.add_entity(text("PIC", 90.0, 60.8)).unwrap();
    doc.add_entity(text("0301", 90.0, 59.0)).unwrap();
    let boxed = doc.add_entity(insert("SQUARE", 90.0, 60.0, "0")).unwrap();

    let mut rules = Rules::builtin();
    rules.ignore_blocks.push("SQUARE".to_string());
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(
        tags_of(&recognition, "bubble-panel"),
        ["HS-0301", "PIC-0301", "ZI-0301"]
    );
    let in_a_block = recognition
        .symbols
        .iter()
        .find(|s| s.tag.as_deref() == Some("PIC-0301"))
        .unwrap();
    assert!(
        in_a_block.handles.contains(&boxed) && in_a_block.handles.len() == 4,
        "{:?}",
        in_a_block.handles
    );
    for (tag, square, across) in &drawn {
        let bubble = recognition
            .symbols
            .iter()
            .find(|s| s.tag.as_deref() == Some(tag.as_str()))
            .unwrap_or_else(|| panic!("no bubble {tag}"));
        assert!(
            bubble.handles.contains(square) && bubble.handles.contains(across),
            "{tag}: {:?}",
            bubble.handles
        );
        // The circle, two pieces of lettering, the square, the line across.
        assert_eq!(bubble.handles.len(), 5, "{tag}: {:?}", bubble.handles);
    }
    assert!(
        recognition
            .symbols
            .iter()
            .all(|s| !pid_legend::is_shape_class(&s.class)),
        "{:?}",
        recognition.symbols
    );
    assert!(recognition.unknown_shapes.is_empty());
    assert_eq!(
        recognition.pipes.runs.len(),
        1,
        "the lines off the square are not pipe: {:?}",
        recognition.pipes.runs
    );
    assert!((recognition.pipes.runs[0].length_mm - 57.2).abs() < 0.01);
}

/// A valve body the size the gas storage sheets draw one in a line a bubble
/// names: the bowtie at twice the size, four touching lines 4.8 x 2.4 mm
/// about (x, y).
fn valve_body(doc: &mut Document, x: f64, y: f64) -> Vec<Handle> {
    [
        ((-2.4, -1.2), (-2.4, 1.2)),
        ((-2.4, 1.2), (2.4, -1.2)),
        ((2.4, -1.2), (2.4, 1.2)),
        ((2.4, 1.2), (-2.4, -1.2)),
    ]
    .into_iter()
    .map(|(a, b): ((f64, f64), (f64, f64))| {
        doc.add_entity(layered(line(x + a.0, y + a.1, x + b.0, y + b.1), "DEVICE"))
            .unwrap()
    })
    .collect()
}

/// A bubble lettered `letters` over `number`, `r` in radius, with a leader
/// from its rim to `lead` when one is given. The leader is drawn on the
/// annotation layer, which the symbol pass does not read.
fn valve_bubble(
    doc: &mut Document,
    at: (f64, f64),
    r: f64,
    letters: &str,
    number: &str,
    lead: Option<(f64, f64)>,
) {
    doc.add_entity(circle(at.0, at.1, r)).unwrap();
    doc.add_entity(text(letters, at.0, at.1 + 0.8)).unwrap();
    doc.add_entity(text(number, at.0, at.1 - 1.0)).unwrap();
    if let Some(lead) = lead {
        let away = ((lead.0 - at.0).hypot(lead.1 - at.1)).max(1e-9);
        let rim = (
            at.0 + r * (lead.0 - at.0) / away,
            at.1 + r * (lead.1 - at.1) / away,
        );
        doc.add_entity(layered(line(rim.0, rim.1, lead.0, lead.1), "BZC"))
            .unwrap();
    }
}

/// A motorised valve as the gas storage sheets draw it: a plain valve body in
/// the line, a stem up to the motor's circle, and beside the motor a bubble
/// lettered `MOV` over the loop number, a thin leader from it to the body.
/// The bubble names the valve: the body becomes a motorised valve carrying
/// the bubble's tag, the bubble that valve's label and no instrument. That
/// holds though a relief valve's tag is lettered nearer the body than
/// anything else is -- the leader is the better evidence -- and that tag,
/// with no valve of its own drawn, is reported as lost rather than given the
/// valve.
#[test]
fn a_bubble_drawn_to_a_valve_names_it_and_becomes_its_label() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    let body = valve_body(&mut doc, 20.0, 20.0);
    doc.add_entity(layered(line(5.0, 20.0, 17.6, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(22.4, 20.0, 40.0, 20.0), "0"))
        .unwrap();
    // Stem and motor.
    doc.add_entity(layered(line(20.0, 20.0, 20.0, 25.0), "0"))
        .unwrap();
    doc.add_entity(circle(20.0, 27.0, 2.0)).unwrap();
    doc.add_entity(text("M", 20.0, 27.0)).unwrap();
    // The bubble beside the motor, its leader to the body's near corner.
    valve_bubble(
        &mut doc,
        (26.5, 27.5),
        3.85,
        "MOV",
        "0201101A",
        Some((22.4, 21.2)),
    );
    // A relief valve's tag lettered right beside the body.
    doc.add_entity(layered(text("PSV0301", 17.0, 22.5), "DEVICE"))
        .unwrap();

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(tags_of(&recognition, "evalve"), ["MOV-0201101A"]);
    let valve = recognition
        .symbols
        .iter()
        .find(|s| s.class == "evalve")
        .unwrap();
    assert!(
        valve.handles.len() == body.len() && body.iter().all(|h| valve.handles.contains(h)),
        "the valve is the body's four strokes: {:?}",
        valve.handles
    );
    assert!(
        valve.tag_handles.is_empty(),
        "the tag's lettering is the bubble's, a symbol of its own"
    );
    assert_eq!(tags_of(&recognition, "valve-label"), ["MOV-0201101A"]);
    assert_eq!(count(&recognition, "bubble"), 0);
    assert_eq!(count(&recognition, "motor"), 1);
    assert_eq!(count(&recognition, "relief-valve"), 0);
    assert_eq!(
        recognition.orphan_tags.get("安全阀").map(Vec::as_slice),
        Some(&["PSV0301".to_string()][..]),
        "{:?}",
        recognition.orphan_tags
    );

    // Without the rule that says what such a bubble becomes it stays a
    // bubble; the valve has its tag all the same.
    let mut plain = Rules::builtin();
    plain.valve_label = None;
    let kept = pid_legend::recognise(&doc, &plain);
    assert_eq!(tags_of(&kept, "evalve"), ["MOV-0201101A"]);
    assert_eq!(tags_of(&kept, "bubble"), ["MOV-0201101A"]);
    assert_eq!(count(&kept, "valve-label"), 0);
}

/// A bubble with no leader names the valve it stands at by standing there:
/// within 6 mm of clear space between its rim and the valve's box. It comes
/// after the lettering -- the ball valve beside it keeps the tag lettered
/// against it though the bubble stands nearer that valve than its own -- and
/// takes what the lettering left. A bubble further off than that names
/// nothing and stays the instrument it looks like; so does an instrument's
/// bubble however near a valve it stands.
#[test]
fn a_bubble_with_no_leader_takes_the_valve_lettering_left() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    // A lettered ball valve and, 16 mm along the line, a control valve's body.
    valve_body(&mut doc, 20.0, 20.0);
    doc.add_entity(layered(text("BV0301", 18.0, 22.5), "DEVICE"))
        .unwrap();
    let body = valve_body(&mut doc, 36.0, 20.0);
    doc.add_entity(layered(line(22.4, 20.0, 33.6, 20.0), "0"))
        .unwrap();
    // The level valve's bubble between them, a little nearer the ball valve:
    // 2.8 mm clear of its box, 3.6 mm clear of the control valve's.
    valve_bubble(&mut doc, (27.5, 25.5), 3.85, "LV", "0301", None);
    // A pressure valve's bubble 30 mm from any valve.
    valve_bubble(&mut doc, (80.0, 60.0), 3.85, "PV", "0302", None);
    // A gauge's bubble hard by a third valve, which is lettered nothing.
    valve_body(&mut doc, 120.0, 20.0);
    valve_bubble(&mut doc, (120.0, 26.0), 3.85, "PG", "0303", None);

    // No dictionary: the three bodies are shapes nothing names.
    let mut rules = Rules::builtin();
    rules.shapes.as_mut().unwrap().dictionary.clear();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(tags_of(&recognition, "ball-valve"), ["BV0301"]);
    let lettered = recognition
        .symbols
        .iter()
        .find(|s| s.tag.as_deref() == Some("BV0301"))
        .unwrap();
    assert!((lettered.at.0 - 20.0).abs() < 0.01, "{lettered:?}");
    assert_eq!(tags_of(&recognition, "control-valve"), ["LV-0301"]);
    let valve = recognition
        .symbols
        .iter()
        .find(|s| s.class == "control-valve")
        .unwrap();
    assert!(valve.handles.iter().all(|h| body.contains(h)), "{valve:?}");
    let gap = valve.tag_distance_mm.unwrap();
    assert!((gap - 3.61).abs() < 0.05, "clear space, rim to box: {gap}");
    assert_eq!(tags_of(&recognition, "valve-label"), ["LV-0301"]);
    assert_eq!(tags_of(&recognition, "bubble"), ["PG-0303", "PV-0302"]);
    // The third body took no tag: a gauge's bubble names no valve.
    assert!(
        recognition
            .symbols
            .iter()
            .all(|s| (s.at.0 - 120.0).abs() > 0.01 || s.class == "bubble"),
        "{:?}",
        recognition.symbols
    );
}

/// Sheet connectors as the gas storage sheets draw them: an arrow-ended box
/// on the annotation layer, what the line is lettered above it and, inside,
/// the number of the sheet the line goes on to -- or nothing at all. Each
/// box is a sheet reference tagged with what is lettered inside it, though
/// the symbol passes read nothing else on that layer, and the pipe that ends
/// at the middle of the box's back is traced to it. A supplier's sheet draws
/// the box with lines, rules it off where the point begins and letters the
/// number as MTEXT with a font set inside it: the same symbol, its tag the
/// number without the font. The sheet's own number in a cell of the title
/// block is no connector, nor is a number in a box with square ends.
#[test]
fn an_arrow_ended_box_is_a_sheet_connector_tagged_with_what_is_lettered_inside() {
    use document::entities::MText;
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    ball_valve(&mut doc, 20.0, 20.0, |point| point);
    doc.add_entity(layered(text("BV0301", 18.0, 22.5), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(line(21.4, 20.0, 60.0, 20.0), "0"))
        .unwrap();
    // The connector: 22 mm long, 4.2 mm tall, pointing right.
    let outline = doc
        .add_entity(layered(
            polyline(
                &[
                    (60.0, 17.9),
                    (80.0, 17.9),
                    (82.0, 20.0),
                    (80.0, 22.1),
                    (60.0, 22.1),
                ],
                true,
            ),
            "BZC",
        ))
        .unwrap();
    let number = doc
        .add_entity(layered(text("DWG-0100SP02-03", 61.5, 19.0), "BZC"))
        .unwrap();
    doc.add_entity(layered(text("去发油泵棚", 61.0, 23.5), "BZC"))
        .unwrap();
    // The sheet's own number in the title block: rulings that run on.
    for y in [5.0, 10.0] {
        doc.add_entity(layered(line(300.0, y, 420.0, y), "A"))
            .unwrap();
    }
    for x in [340.0, 380.0] {
        doc.add_entity(layered(line(x, 0.0, x, 15.0), "A"))
            .unwrap();
    }
    doc.add_entity(layered(text("DWG-0100SP02-02", 345.0, 6.5), "A"))
        .unwrap();
    // A number in a box with square ends.
    doc.add_entity(layered(
        polyline(
            &[(100.0, 40.0), (126.0, 40.0), (126.0, 44.2), (100.0, 44.2)],
            true,
        ),
        "BZC",
    ))
    .unwrap();
    doc.add_entity(layered(text("DWG-0100SP02-04", 101.5, 41.1), "BZC"))
        .unwrap();

    // An empty box, where the line goes lettered above it.
    let empty = doc
        .add_entity(layered(
            polyline(
                &[
                    (60.0, 37.9),
                    (80.0, 37.9),
                    (82.0, 40.0),
                    (80.0, 42.1),
                    (60.0, 42.1),
                ],
                true,
            ),
            "BZC",
        ))
        .unwrap();
    doc.add_entity(layered(text("去A、B井场", 61.0, 43.5), "BZC"))
        .unwrap();
    // A supplier's sheet: six lines, pointing left, the point ruled off.
    let mut ruled = Vec::new();
    for (a, b) in [
        ((103.8, 62.4), (100.0, 60.0)),
        ((100.0, 60.0), (103.8, 57.6)),
        ((103.8, 62.4), (130.9, 62.4)),
        ((103.8, 57.6), (130.9, 57.6)),
        ((130.9, 62.4), (130.9, 57.6)),
        ((103.8, 62.4), (103.8, 57.6)),
    ] {
        ruled.push(
            doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "CAXA4"))
                .unwrap(),
        );
    }
    let mut styled = MText::new();
    styled.value = "{\\fSimSun|b0|i0|c0|p34;DWG-0002TP02-12}".to_string();
    styled.insertion_point = Vector3::new(106.4, 61.7, 0.0);
    styled.height = 3.0;
    let styled = doc
        .add_entity(layered(EntityType::MText(Box::new(styled)), "CAXA4"))
        .unwrap();

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(count(&recognition, "sheet-ref"), 3);
    assert_eq!(
        tags_of(&recognition, "sheet-ref"),
        ["DWG-0002TP02-12", "DWG-0100SP02-03"]
    );
    let connector = |handle: Handle| {
        recognition
            .symbols
            .iter()
            .position(|s| s.class == "sheet-ref" && s.handles.contains(&handle))
            .unwrap_or_else(|| panic!("no connector holds {handle:?}"))
    };
    let numbered = &recognition.symbols[connector(outline)];
    assert_eq!(numbered.tag.as_deref(), Some("DWG-0100SP02-03"));
    assert!(
        numbered.handles.len() == 2 && numbered.handles.contains(&number),
        "{:?}",
        numbered.handles
    );
    let b = numbered.bbox;
    assert!(
        (b.0 - 60.0).abs() < 1e-9
            && (b.1 - 17.9).abs() < 1e-9
            && (b.2 - 82.0).abs() < 1e-9
            && (b.3 - 22.1).abs() < 1e-9,
        "{b:?}"
    );
    assert!(numbered.source.starts_with("outline"), "{}", numbered.source);
    let bare = &recognition.symbols[connector(empty)];
    assert!(bare.tag.is_none() && bare.handles == [empty], "{bare:?}");
    let supplied = &recognition.symbols[connector(styled)];
    assert_eq!(supplied.tag.as_deref(), Some("DWG-0002TP02-12"));
    assert!(
        supplied.handles.len() == 7 && ruled.iter().all(|h| supplied.handles.contains(h)),
        "{:?}",
        supplied.handles
    );
    use pid_pipes::End::Symbol;
    let valve = recognition
        .symbols
        .iter()
        .position(|s| s.class == "ball-valve")
        .expect("the valve");
    let end = connector(outline);
    assert!(
        recognition.pipes.runs.iter().any(|r| {
            r.ends == [Symbol(valve), Symbol(end)] || r.ends == [Symbol(end), Symbol(valve)]
        }),
        "the pipe is traced from the valve to the connector: {:?}",
        recognition.pipes.runs
    );
}

/// A pipe drawn as one polyline round its corners: from a valve along, up
/// and along again to the next valve. Each straight piece of it is pipe and
/// the three are one run, lettered. A closed polyline is a box -- a skid's
/// edge -- and stays out though a line number is lettered right on it.
#[test]
fn a_pipe_drawn_as_one_polyline_round_its_corners_is_one_run() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    ball_valve(&mut doc, 20.0, 20.0, |point| point);
    ball_valve(&mut doc, 100.0, 50.0, |point| point);
    doc.add_entity(layered(text("BV0301", 18.0, 22.5), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("BV0302", 98.0, 52.5), "DEVICE"))
        .unwrap();
    let pipe = doc
        .add_entity(layered(
            polyline(
                &[(21.4, 20.0), (60.0, 20.0), (60.0, 50.0), (98.6, 50.0)],
                false,
            ),
            "0",
        ))
        .unwrap();
    doc.add_entity(layered(text("100-CGA-0319-A1", 30.0, 21.0), "0"))
        .unwrap();
    doc.add_entity(layered(
        polyline(
            &[(10.0, 5.0), (110.0, 5.0), (110.0, 65.0), (10.0, 65.0)],
            true,
        ),
        "0",
    ))
    .unwrap();
    doc.add_entity(layered(text("200-FS-31001-A2", 40.0, 6.0), "0"))
        .unwrap();

    let recognition = pid_legend::recognise(&doc, &Rules::builtin());
    assert_eq!(tags_of(&recognition, "ball-valve"), ["BV0301", "BV0302"]);
    let valve = |tag: &str| {
        recognition
            .symbols
            .iter()
            .position(|s| s.tag.as_deref() == Some(tag))
            .unwrap_or_else(|| panic!("no symbol tagged {tag}"))
    };
    let pipes = &recognition.pipes;
    assert_eq!(pipes.runs.len(), 1, "{:?}", pipes.runs);
    let run = &pipes.runs[0];
    use pid_pipes::End::Symbol;
    let (first, second) = (Symbol(valve("BV0301")), Symbol(valve("BV0302")));
    assert!(
        run.ends == [first, second] || run.ends == [second, first],
        "{run:?}"
    );
    assert_eq!(run.segments, 3, "{run:?}");
    assert!((run.length_mm - 107.2).abs() < 0.01, "{run:?}");
    assert_eq!(run.numbers, ["100-CGA-0319-A1"]);
    assert_eq!(run.handles, [pipe]);
}

/// A header drawn broken where other lines cross it. Between its two valves
/// it steps over one pipe -- a 3 mm gap, the crossing stroke through the
/// middle -- and then over two more 4 mm apart, which leaves a piece of 1 mm
/// between their gaps, too short to be offered as pipe on its own. It is one
/// run from valve to valve all the same, and the pipe it steps over does not
/// join it. On the header below, a gap nothing crosses stays a gap, and so
/// does one a stroke ends at instead of crossing. On the third, a check
/// valve sits in the line where a skid's edge crosses it: the edge runs
/// through the gap the valve is drawn in, and the pipe still ends at the
/// valve on either side.
#[test]
fn a_pipe_drawn_broken_where_lines_cross_it_is_one_run() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    for (x, y, tag) in [
        (20.0, 20.0, "BV0301"),
        (120.0, 20.0, "BV0302"),
        (20.0, 60.0, "BV0303"),
        (120.0, 60.0, "BV0304"),
        (20.0, 100.0, "BV0305"),
        (120.0, 100.0, "BV0306"),
    ] {
        ball_valve(&mut doc, x, y, |point| point);
        doc.add_entity(layered(text(tag, x - 2.0, y + 2.5), "DEVICE"))
            .unwrap();
    }
    // The header that steps over three lines, in four pieces.
    let header: Vec<Handle> = [
        (21.4, 48.5),
        (51.5, 68.5),
        (71.5, 72.5),
        (75.5, 118.6),
    ]
    .into_iter()
    .map(|(from, to)| {
        doc.add_entity(layered(line(from, 20.0, to, 20.0), "0"))
            .unwrap()
    })
    .collect();
    for x in [50.0, 70.0, 74.0] {
        doc.add_entity(layered(line(x, 5.0, x, 35.0), "0")).unwrap();
    }
    doc.add_entity(layered(text("100-CGA-0319-A1", 52.0, 30.0), "0"))
        .unwrap();
    // The header below: a gap with nothing in it, and one a stub ends at.
    for (from, to) in [(21.4, 48.5), (51.5, 78.5), (81.5, 118.6)] {
        doc.add_entity(layered(line(from, 60.0, to, 60.0), "0"))
            .unwrap();
    }
    doc.add_entity(layered(line(80.0, 60.0, 80.0, 45.0), "0"))
        .unwrap();
    // The third: a check valve in the line, and a skid's edge through it.
    bowtie(&mut doc, 50.0, 100.0, |point| point);
    doc.add_entity(layered(text("CV0301", 48.0, 102.5), "DEVICE"))
        .unwrap();
    for (from, to) in [(21.4, 48.8), (51.2, 118.6)] {
        doc.add_entity(layered(line(from, 100.0, to, 100.0), "0"))
            .unwrap();
    }
    doc.add_entity(layered(line(50.0, 85.0, 50.0, 115.0), "0"))
        .unwrap();

    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(
        tags_of(&recognition, "ball-valve"),
        ["BV0301", "BV0302", "BV0303", "BV0304", "BV0305", "BV0306"]
    );
    assert_eq!(tags_of(&recognition, "check-valve"), ["CV0301"]);
    let valve = |recognition: &pid_legend::Recognition, tag: &str| {
        recognition
            .symbols
            .iter()
            .position(|s| s.tag.as_deref() == Some(tag))
            .unwrap_or_else(|| panic!("no symbol tagged {tag}"))
    };
    use pid_pipes::End::{Open, Symbol};
    let run_from = |recognition: &pid_legend::Recognition, tag: &str| {
        let symbol = valve(recognition, tag);
        recognition
            .pipes
            .runs
            .iter()
            .find(|r| r.ends.contains(&Symbol(symbol)))
            .unwrap_or_else(|| panic!("no run from {tag} in {:?}", recognition.pipes.runs))
            .clone()
    };
    let other_end = |recognition: &pid_legend::Recognition, run: &pid_pipes::Run, tag: &str| {
        let symbol = valve(recognition, tag);
        if run.ends[0] == Symbol(symbol) {
            run.ends[1]
        } else {
            run.ends[0]
        }
    };

    let pipes = &recognition.pipes;
    let stepped = run_from(&recognition, "BV0301");
    assert_eq!(
        other_end(&recognition, &stepped, "BV0301"),
        Symbol(valve(&recognition, "BV0302")),
        "{stepped:?}"
    );
    assert!((stepped.length_mm - 97.2).abs() < 0.01, "{stepped:?}");
    let mut handles = stepped.handles.clone();
    handles.sort_unstable_by_key(|h| h.value());
    let mut expected = header.clone();
    expected.sort_unstable_by_key(|h| h.value());
    assert_eq!(handles, expected, "every piece is the run's, the short one too");
    // The lettered line it steps over passes without joining it.
    let crossing = pipes
        .runs
        .iter()
        .find(|r| r.numbers == ["100-CGA-0319-A1"])
        .unwrap_or_else(|| panic!("no run lettered 100-CGA-0319-A1 in {:?}", pipes.runs));
    assert_eq!(crossing.ends, [Open, Open], "{crossing:?}");
    assert!((crossing.length_mm - 30.0).abs() < 0.01, "{crossing:?}");
    assert!(stepped.numbers.is_empty(), "{stepped:?}");
    // Below, the pipe stops at the gap nothing crosses and at the one the
    // stub ends at.
    let left = run_from(&recognition, "BV0303");
    assert_eq!(other_end(&recognition, &left, "BV0303"), Open, "{left:?}");
    assert!((left.length_mm - 27.1).abs() < 0.01, "{left:?}");
    let right = run_from(&recognition, "BV0304");
    assert_eq!(other_end(&recognition, &right, "BV0304"), Open, "{right:?}");
    assert!((right.length_mm - 37.1).abs() < 0.01, "{right:?}");
    // And at the valve a skid's edge runs through.
    let check = Symbol(valve(&recognition, "CV0301"));
    let into = run_from(&recognition, "BV0305");
    assert_eq!(other_end(&recognition, &into, "BV0305"), check, "{into:?}");
    assert!((into.length_mm - 27.4).abs() < 0.01, "{into:?}");
    let out_of = run_from(&recognition, "BV0306");
    assert_eq!(
        other_end(&recognition, &out_of, "BV0306"),
        check,
        "{out_of:?}"
    );
    assert!((out_of.length_mm - 67.4).abs() < 0.01, "{out_of:?}");
    assert_eq!(pipes.runs.len(), 6, "{:?}", pipes.runs);

    // Without the rule the header ends at its first gap.
    let mut as_drawn = Rules::builtin();
    as_drawn.shapes.as_mut().unwrap().pipe_gap_mm = 0.0;
    let recognition = pid_legend::recognise(&doc, &as_drawn);
    let first = run_from(&recognition, "BV0301");
    assert_eq!(other_end(&recognition, &first, "BV0301"), Open, "{first:?}");
    assert!((first.length_mm - 27.1).abs() < 0.01, "{first:?}");
}

/// A sheet whose symbols touch the pipe they sit on: a check valve and a
/// ball valve joined by a 1.5 mm piece of pipe, three ball valves each with a
/// different length of pipe stub left touching them, and a valve with a stem
/// up to a two-stroke actuator, on a pipe run.
fn piped_sheet() -> Document {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();

    // Pipe run, check valve, 1.5 mm of pipe -- drawn twice over, as the
    // sheets do -- ball valve, 1.5 mm stub, pipe run.
    doc.add_entity(layered(line(10.0, 20.0, 17.8, 20.0), "0"))
        .unwrap();
    bowtie(&mut doc, 19.0, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(20.2, 20.0, 21.7, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(21.7, 20.0, 20.2, 20.0), "1"))
        .unwrap();
    ball_valve(&mut doc, 23.1, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(24.5, 20.0, 26.0, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(26.0, 20.0, 40.0, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(text("CV0301", 17.5, 22.3), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("BV0301", 23.5, 22.5), "DEVICE"))
        .unwrap();

    // The same ball valve three times, untagged, with 1.0, 2.2 and 0.8 mm of
    // pipe left touching it -- one of them turned a quarter.
    doc.add_entity(layered(line(50.0, 50.0, 57.6, 50.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(57.6, 50.0, 58.6, 50.0), "0"))
        .unwrap();
    ball_valve(&mut doc, 60.0, 50.0, |(x, y)| (x, y));
    ball_valve(&mut doc, 80.0, 50.0, |(x, y)| (-y, x));
    doc.add_entity(layered(line(80.0, 51.4, 80.0, 53.6), "0"))
        .unwrap();
    ball_valve(&mut doc, 100.0, 50.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(101.4, 50.0, 102.2, 50.0), "0"))
        .unwrap();
    // ... this one with a half-diagonal drawn twice.
    doc.add_entity(layered(line(98.6, 49.3, 99.6422, 49.8211), "DEVICE"))
        .unwrap();

    // A valve on a pipe run with a 2 mm stem up from its centre to a
    // three-line actuator: one symbol, the stem is not pipe.
    doc.add_entity(layered(line(50.0, 80.0, 58.8, 80.0), "0"))
        .unwrap();
    doc.add_entity(layered(line(61.2, 80.0, 70.0, 80.0), "0"))
        .unwrap();
    bowtie(&mut doc, 60.0, 80.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(60.0, 80.0, 60.0, 82.0), "DEVICE"))
        .unwrap();
    for (a, b) in [
        ((59.3, 82.0), (60.7, 82.0)),
        ((60.7, 82.0), (60.0, 83.2)),
        ((60.0, 83.2), (59.3, 82.0)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "DEVICE"))
            .unwrap();
    }
    doc.add_entity(layered(text("GV0301", 62.5, 82.5), "DEVICE"))
        .unwrap();
    doc
}

fn shape_id(symbol: &pid_legend::Recognized) -> &str {
    symbol
        .source
        .strip_prefix("shape ")
        .and_then(|s| s.split(' ').next())
        .unwrap_or_else(|| panic!("not an exploded shape: {}", symbol.source))
}

#[test]
fn pipe_is_cut_away_from_exploded_symbols_and_a_stem_is_not() {
    let doc = piped_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(recognition.units_per_mm, 1.0);

    // Two symbols joined by a piece of pipe are two symbols, each its own tag.
    let check = recognition
        .symbols
        .iter()
        .find(|s| s.class == "check-valve")
        .expect("check valve");
    assert_eq!(check.tag.as_deref(), Some("CV0301"));
    assert!(
        (check.bbox.0 - 17.8).abs() < 0.01 && (check.bbox.2 - 20.2).abs() < 0.01,
        "the pipe piece is not part of the check valve: {:?}",
        check.bbox
    );
    let ball = recognition
        .symbols
        .iter()
        .find(|s| s.class == "ball-valve" && s.tag.is_some())
        .expect("the ball valve beside BV0301");
    assert_eq!(ball.tag.as_deref(), Some("BV0301"));
    assert!(
        (ball.bbox.0 - 21.7).abs() < 0.01 && (ball.bbox.2 - 24.5).abs() < 0.01,
        "neither the pipe piece nor the stub is part of the ball valve: {:?}",
        ball.bbox
    );
    assert!(ball.source.contains("(7 strokes)"), "{}", ball.source);

    // Whatever pipe was drawn touching it, and however it is turned, a ball
    // valve has the id of the tagged one -- which, drawn to the loading-island
    // sheets' measure, is the dictionary's ball valve, so the three untagged
    // ones are named too rather than boxed as an unknown shape.
    assert_eq!(
        count(&recognition, "ball-valve"),
        4,
        "{:?}",
        recognition.symbols
    );
    assert!(
        recognition.unknown_shapes.is_empty(),
        "{:?}",
        recognition.unknown_shapes
    );
    let untagged: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "ball-valve" && s.tag.is_none())
        .collect();
    assert_eq!(untagged.len(), 3);
    for s in untagged {
        assert_eq!(shape_id(s), shape_id(ball), "{}", s.source);
        assert!(s.known);
        let (w, h) = (s.bbox.2 - s.bbox.0, s.bbox.3 - s.bbox.1);
        assert!(
            (w.max(h) - 2.8).abs() < 0.01 && (w.min(h) - 1.4).abs() < 0.01,
            "boxed without its stub: {:?}",
            s.bbox
        );
    }

    // The stem to the actuator stays: the pipe runs through the valve the
    // other way, so the vertical stroke is part of the symbol.
    let gate = recognition
        .symbols
        .iter()
        .find(|s| s.class == "gate")
        .expect("the actuated valve is one component, claimed by GV0301");
    assert_eq!(gate.tag.as_deref(), Some("GV0301"));
    assert!(gate.source.contains("(8 strokes)"), "{}", gate.source);
    assert!((gate.bbox.3 - 83.2).abs() < 0.01, "{:?}", gate.bbox);
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );
}

/// Two bowtie valves joined by 2 mm of pipe, GV0301 and GV0302, with a small
/// arrow -- another symbol, four strokes of its own -- drawn under the second
/// valve, its shaft ending 0.07 mm short of the valve's lower edge, the way
/// SP02-05 draws a stem arrow beside the lower gate of each relief branch.
/// Only pipe, or a stub trimmed off the component itself, entering a part
/// from the side keeps the pipe between two symbols from being cut; the
/// arrow's shaft is neither, so the two valves come apart and each takes
/// its tag.
#[test]
fn another_symbols_stroke_at_the_edge_does_not_hold_two_valves_together() {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(10.0, 20.0, 18.8, 20.0), "0"))
        .unwrap();
    bowtie(&mut doc, 20.0, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(21.2, 20.0, 23.2, 20.0), "0"))
        .unwrap();
    bowtie(&mut doc, 24.4, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(25.6, 20.0, 40.0, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(text("GV0301", 18.0, 22.3), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("GV0302", 25.0, 22.3), "DEVICE"))
        .unwrap();
    for (a, b) in [
        ((24.4, 18.0), (24.4, 19.33)),
        ((24.4, 18.0), (24.2, 18.6)),
        ((24.4, 18.0), (24.6, 18.6)),
        ((24.2, 18.6), (24.6, 18.6)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "0"))
            .unwrap();
    }

    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    let mut gates: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "gate")
        .collect();
    gates.sort_by(|a, b| a.at.0.total_cmp(&b.at.0));
    assert_eq!(
        gates.iter().map(|s| s.tag.as_deref()).collect::<Vec<_>>(),
        [Some("GV0301"), Some("GV0302")],
        "{:?}",
        recognition.symbols
    );
    for (s, x0, x1) in [(gates[0], 18.8, 21.2), (gates[1], 23.2, 25.6)] {
        assert!(
            (s.bbox.0 - x0).abs() < 0.01
                && (s.bbox.2 - x1).abs() < 0.01
                && (s.bbox.1 - 19.4).abs() < 0.01,
            "each valve boxed alone, without the pipe or the arrow: {:?}",
            s.bbox
        );
        assert!(s.source.contains("(4 strokes)"), "{}", s.source);
    }
    assert!(
        recognition.orphan_tags.is_empty(),
        "{:?}",
        recognition.orphan_tags
    );
}

/// A flame arrester the way the loading-island sheets draw one, to their
/// measure: a frame of two 3.18 mm uprights 1.81 mm apart and two 2.72 mm
/// bars across the top and bottom, sticking out 0.45 mm each side, with two
/// 1.81 mm lines through the middle -- every stroke of the frame longer than
/// a pipe stub -- on a vertical pipe, 3.6 mm of stub from each bar to the
/// run.
fn flame_arrester(doc: &mut Document, x: f64, y: f64) {
    for (a, b) in [
        ((x - 0.905, y - 1.59), (x - 0.905, y + 1.59)),
        ((x + 0.905, y - 1.59), (x + 0.905, y + 1.59)),
        ((x - 1.36, y + 1.59), (x + 1.36, y + 1.59)),
        ((x - 1.36, y - 1.59), (x + 1.36, y - 1.59)),
        ((x - 0.905, y + 0.2), (x + 0.905, y + 0.2)),
        ((x - 0.905, y - 0.2), (x + 0.905, y - 0.2)),
        ((x, y + 1.59), (x, y + 5.2)),
        ((x, y - 1.59), (x, y - 5.2)),
        ((x, y + 5.2), (x, y + 30.0)),
        ((x, y - 5.2), (x, y - 30.0)),
    ] {
        doc.add_entity(layered(line(a.0, a.1, b.0, b.1), "0"))
            .unwrap();
    }
}

/// A sheet with a flame arrester lettered FA0301 on a riser and another,
/// unlettered, on a second riser; and two ball valves 8 mm apart joined by
/// 5.6 mm of pipe with a stray FA0302 lettered over the pipe.
fn framed_sheet() -> Document {
    let mut doc = Document::new();
    doc.add_entity(layered(line(0.0, 0.0, 420.0, 0.0), "A"))
        .unwrap();
    doc.add_entity(layered(line(0.0, 0.0, 0.0, 297.0), "A"))
        .unwrap();

    flame_arrester(&mut doc, 40.0, 100.0);
    doc.add_entity(layered(text("FA0301", 34.0, 101.0), "DEVICE"))
        .unwrap();
    flame_arrester(&mut doc, 120.0, 200.0);

    doc.add_entity(layered(line(50.0, 20.0, 58.8, 20.0), "0"))
        .unwrap();
    bowtie(&mut doc, 60.0, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(61.2, 20.0, 66.8, 20.0), "0"))
        .unwrap();
    bowtie(&mut doc, 68.0, 20.0, |(x, y)| (x, y));
    doc.add_entity(layered(line(69.2, 20.0, 80.0, 20.0), "0"))
        .unwrap();
    doc.add_entity(layered(text("BV0301", 58.0, 22.3), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("BV0302", 66.0, 22.3), "DEVICE"))
        .unwrap();
    doc.add_entity(layered(text("FA0302", 64.0, 23.0), "DEVICE"))
        .unwrap();
    doc
}

/// The pipe rule takes every stroke of the flame arrester's frame, so the
/// first pass has nothing for FA0301; the second pass brings back the
/// pipe-length strokes that other strokes hold at two or more points -- the
/// frame, but not the stubs, held only at the frame end -- and the tag names
/// the frame. The unlettered frame is the dictionary's flame arrester
/// (`2bbe9e32`, the loading-island sheets' seven) and is named by it. The
/// pipe between the two ball valves is held only by symbols and stays pipe:
/// the stray FA0302 gets nothing.
#[test]
fn a_symbol_drawn_in_pipe_length_strokes_is_found_for_its_tag() {
    let doc = framed_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    assert_eq!(recognition.units_per_mm, 1.0);

    let arrester = recognition
        .symbols
        .iter()
        .find(|s| s.class == "flame-arrester" && s.tag.is_some())
        .expect("the lettered frame is a flame arrester");
    assert_eq!(arrester.tag.as_deref(), Some("FA0301"));
    assert!(
        arrester.source.contains("(6 strokes, second pass)"),
        "{}",
        arrester.source
    );
    let (x0, y0, x1, y1) = arrester.bbox;
    assert!(
        (x0 - 38.64).abs() < 0.01
            && (x1 - 41.36).abs() < 0.01
            && (y0 - 98.41).abs() < 0.01
            && (y1 - 101.59).abs() < 0.01,
        "the frame without its stubs: {:?}",
        arrester.bbox
    );
    assert_eq!(shape_id(arrester), "2bbe9e32", "{}", arrester.source);
    assert_eq!(count(&recognition, "flame-arrester"), 2);
    let unlettered = recognition
        .symbols
        .iter()
        .find(|s| s.class == "flame-arrester" && s.tag.is_none())
        .expect("the unlettered frame is named by the dictionary");
    assert!(unlettered.known);
    assert_eq!(shape_id(unlettered), "2bbe9e32", "{}", unlettered.source);
    assert!(
        unlettered.source.contains("second pass") && (unlettered.at.0 - 120.0).abs() < 0.01,
        "{} at {:?}",
        unlettered.source,
        unlettered.at
    );

    let mut balls: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "ball-valve")
        .collect();
    balls.sort_by(|a, b| a.at.0.total_cmp(&b.at.0));
    assert_eq!(
        balls.iter().map(|s| s.tag.as_deref()).collect::<Vec<_>>(),
        [Some("BV0301"), Some("BV0302")]
    );
    for (s, x0, x1) in [(balls[0], 58.8, 61.2), (balls[1], 66.8, 69.2)] {
        assert!(
            (s.bbox.0 - x0).abs() < 0.01 && (s.bbox.2 - x1).abs() < 0.01,
            "the pipe between the valves is not part of either: {:?}",
            s.bbox
        );
    }
    assert_eq!(
        recognition.orphan_tags.get("阻火器").map(Vec::as_slice),
        Some(&["FA0302".to_string()][..]),
        "{:?}",
        recognition.orphan_tags
    );
    assert_eq!(
        recognition.orphan_tags.len(),
        1,
        "{:?}",
        recognition.orphan_tags
    );
}

#[test]
fn unnamed_shapes_draw_in_their_own_colour_on_one_layer() {
    let mut doc = exploded_sheet();
    let rules = Rules::builtin();
    let recognition = pid_legend::recognise(&doc, &rules);
    let added = pid_legend::apply(&mut doc, &recognition, &rules);
    assert_eq!(
        added,
        recognition.symbols.len() * 2 + pid_legend::pipe_entities(&recognition, &rules).len()
    );
    let shape_entities: Vec<&EntityType> = doc
        .model_space_entities()
        .filter(|e| e.common().layer == pid_legend::SHAPE_LAYER)
        .collect();
    assert_eq!(shape_entities.len(), 6);
    assert!(shape_entities
        .iter()
        .all(|e| matches!(e.common().color, Color::Rgb { .. })));
    let valve_entities = doc
        .model_space_entities()
        .filter(|e| e.common().layer == "PID-LEGEND-BALL-VALVE")
        .count();
    assert_eq!(valve_entities, 4);
    assert_eq!(pid_legend::clear(&mut doc), added);
}

#[test]
fn a_broken_rules_override_falls_back_to_the_builtin_rules() {
    let dir = std::env::temp_dir().join(format!("ocs-pid-legend-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{ not json").unwrap();
    assert!(Rules::from_path(&bad).is_err());
    let good = dir.join("good.json");
    std::fs::write(
        &good,
        r#"{"blocks": {"X": {"class": "x", "label": "X", "color": [1,2,3]}}}"#,
    )
    .unwrap();
    let rules = Rules::from_path(&good).unwrap();
    assert_eq!(
        rules.radius_mm, 15.0,
        "defaults fill what the file leaves out"
    );
    assert_eq!(rules.blocks["X"].class, "x");
    assert!(!rules.blocks["X"].tag.inner);
    let _ = std::fs::remove_dir_all(&dir);
}

// ── real sheets ─────────────────────────────────────────────────────────

/// A real sheet by its file name: in the folder `OCS_PID_LEGEND_SHEETS`
/// names when that is set (a checkout that does not sit beside the corpus),
/// else in `0版重新处理dxf-12张` beside the checkout.
fn sheet(name: &str) -> Option<PathBuf> {
    let folder = match std::env::var_os("OCS_PID_LEGEND_SHEETS") {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()?
            .join("0版重新处理dxf-12张"),
    };
    let path = folder.join(name);
    path.is_file().then_some(path)
}

/// `OCS_PID_SHEETS_REQUIRED=1` turns a skipped sheet into a failure: for a
/// run on the machine that has the sheets, where a silent skip would hide a
/// missing or locked file behind a green light. Unset, a sheet that is not
/// there -- or that an editor holds byte-range locks on -- is skipped with a
/// line on stderr, as a checkout without the corpus must still pass and an
/// editor may have a sheet open while the tests run.
fn sheets_required() -> bool {
    std::env::var_os("OCS_PID_SHEETS_REQUIRED").is_some_and(|v| v == "1")
}

fn skip_sheet(name: &str, why: &str) {
    if sheets_required() {
        panic!("{name}: {why} -- and OCS_PID_SHEETS_REQUIRED=1 does not skip");
    }
    eprintln!("skipping {name}: {why}");
}

fn load_sheet(name: &str) -> Option<Document> {
    let Some(path) = sheet(name) else {
        skip_sheet(name, "not present");
        return None;
    };
    match io::load_file(&path) {
        Ok(doc) => Some(doc),
        Err(error) => {
            // The editor holding the file open locks byte ranges; that is not
            // a recognition failure.
            skip_sheet(name, &error);
            None
        }
    }
}

/// The sheets a test asked for and which of them it skipped, for the line it
/// prints at the end -- so a green run says which sheets it covered instead
/// of a skip hiding behind `cargo test`'s captured stderr.
struct Ran {
    asked: usize,
    skipped: Vec<String>,
}

impl Ran {
    fn new() -> Self {
        Ran {
            asked: 0,
            skipped: Vec::new(),
        }
    }

    /// [`load_sheet`], counted.
    fn sheet(&mut self, name: &str) -> Option<Document> {
        self.asked += 1;
        let doc = load_sheet(name);
        if doc.is_none() {
            self.skipped.push(name.to_string());
        }
        doc
    }

    fn finish(self, test: &str) {
        let read = self.asked - self.skipped.len();
        if self.skipped.is_empty() {
            eprintln!("{test}: ran {read}/{} sheets", self.asked);
        } else {
            eprintln!(
                "{test}: ran {read}/{} sheets, skipped {}: {}",
                self.asked,
                self.skipped.len(),
                self.skipped.join(", ")
            );
        }
    }
}

struct Expected {
    file: &'static str,
    butterfly: usize,
    evalve: usize,
    tanks: usize,
    field_bubbles: usize,
    panel_bubbles: usize,
    total: usize,
    /// The pipe: strokes, runs, connection points a pipe meets of those the
    /// symbols offer, open ends.
    pipe_strokes: usize,
    runs: usize,
    connected_ports: (usize, usize),
    open_ends: usize,
    /// Every motorised valve sits in this line ...
    evalve_line: &'static str,
    /// ... and these butterfly valves in this one; the other butterfly valves
    /// are on branches the sheet letters nowhere and carry no line.
    butterfly_line: (&'static [&'static str], &'static str),
    /// This many vent stubs sit in this line: the pipe drawn over a stub's
    /// stem meets it at the far end of the stem (`"port": "stem-end"`), not
    /// in the air.
    vents_in_line: (usize, &'static str),
}

const SHEETS: &[Expected] = &[
    Expected {
        file: "DWG-0100FF02-06 罐组II消防冷却水流程图.dxf",
        butterfly: 16,
        evalve: 8,
        tanks: 8,
        field_bubbles: 16,
        panel_bubbles: 8,
        total: 118,
        pipe_strokes: 124,
        runs: 118,
        // 120 with the eight vent stubs met at the far end of their stems;
        // the eight open ends left are the 1/2" NPT stubs.
        connected_ports: (120, 167),
        open_ends: 8,
        evalve_line: "150-FW",
        butterfly_line: (
            &[
                "BUV-3201", "BUV-3202", "BUV-3203", "BUV-3204", "BUV-3205", "BUV-3206", "BUV-3207",
                "BUV-3208", "BUV-3209", "BUV-3210", "BUV-3211", "BUV-3212", "BUV-3213", "BUV-3214",
                "BUV-3215", "BUV-3216",
            ],
            "100-FW",
        ),
        vents_in_line: (8, "150-FW"),
    },
    Expected {
        file: "DWG-0100FF02-05 罐组I泡沫混合液流程图.dxf",
        butterfly: 24,
        evalve: 11,
        tanks: 6,
        field_bubbles: 22,
        panel_bubbles: 11,
        total: 145,
        pipe_strokes: 218,
        runs: 174,
        // 156 with the six vent stubs met; the six open ends left are the
        // 1/2" NPT stubs.
        connected_ports: (156, 201),
        open_ends: 6,
        evalve_line: "",
        butterfly_line: (
            &[
                "BUV-3113", "BUV-3114", "BUV-3115", "BUV-3116", "BUV-3125", "BUV-3126", "BUV-3127",
                "BUV-3128",
            ],
            "80-FS",
        ),
        // Four of the six; the other two hang off branches lettered nowhere.
        vents_in_line: (4, "150-FS"),
    },
    Expected {
        file: "DWG-0100FF02-04 罐组I消防冷却水流程图.dxf",
        butterfly: 12,
        evalve: 6,
        tanks: 6,
        field_bubbles: 12,
        panel_bubbles: 6,
        total: 108,
        pipe_strokes: 135,
        runs: 119,
        // The six open ends are the 1/2" NPT stubs; the eleven hydrants sit
        // on the 250-FW ring with no pipe drawn to them, as on FF02-06.
        connected_ports: (112, 153),
        open_ends: 6,
        evalve_line: "200-FW",
        butterfly_line: (
            &[
                "BUV-3101", "BUV-3102", "BUV-3103", "BUV-3104", "BUV-3105", "BUV-3106", "BUV-3107",
                "BUV-3108", "BUV-3109", "BUV-3110", "BUV-3111", "BUV-3112",
            ],
            "150-FW",
        ),
        vents_in_line: (6, "200-FW"),
    },
    Expected {
        file: "DWG-0100FF02-07 罐组II泡沫混合液流程图.dxf",
        butterfly: 30,
        evalve: 8,
        tanks: 8,
        field_bubbles: 16,
        panel_bubbles: 8,
        total: 155,
        pipe_strokes: 196,
        runs: 192,
        // The eight open ends are the 1/2" NPT stubs. The foam lines and
        // the water lines share this sheet: the butterfly valves sit in the
        // foam branches, the motorised valves and vent stubs in the water
        // header.
        connected_ports: (178, 218),
        open_ends: 8,
        evalve_line: "150-FW",
        butterfly_line: (
            &[
                "BUV-3217", "BUV-3218", "BUV-3219", "BUV-3220", "BUV-3221", "BUV-3222", "BUV-3223",
                "BUV-3224", "BUV-3225", "BUV-3226", "BUV-3227", "BUV-3228", "BUV-3229", "BUV-3230",
                "BUV-3231", "BUV-3232", "BUV-3233", "BUV-3234", "BUV-3235", "BUV-3236", "BUV-3237",
                "BUV-3238", "BUV-3239", "BUV-3240", "BUV-3241", "BUV-3242", "BUV-3243", "BUV-3244",
                "BUV-3245", "BUV-3246",
            ],
            "80-FS",
        ),
        vents_in_line: (8, "150-FW"),
    },
    // The WS02 drainage sheets have no butterfly / motorised valves, tanks
    // or instrument bubbles. Zeroes are intentional: putting them in the
    // same table makes the shared symbol and pipe invariants cover them too.
    Expected {
        file: "DWG-0100WS02-05 辅助生产区排水流程图.dxf",
        butterfly: 0,
        evalve: 0,
        tanks: 0,
        field_bubbles: 0,
        panel_bubbles: 0,
        total: 11,
        pipe_strokes: 17,
        runs: 17,
        connected_ports: (11, 11),
        open_ends: 10,
        evalve_line: "",
        butterfly_line: (&[], ""),
        vents_in_line: (0, ""),
    },
    Expected {
        file: "DWG-0100WS02-06 水池排水流程图一.dxf",
        butterfly: 0,
        evalve: 0,
        tanks: 0,
        field_bubbles: 0,
        panel_bubbles: 0,
        total: 24,
        pipe_strokes: 31,
        runs: 24,
        connected_ports: (27, 33),
        open_ends: 9,
        evalve_line: "",
        butterfly_line: (&[], ""),
        vents_in_line: (0, ""),
    },
];

struct ExplodedPipeExpected {
    file: &'static str,
    symbols: usize,
    segments: usize,
    runs: usize,
    connected_ports: usize,
    ports: usize,
    open_ends: usize,
    lines: &'static [&'static str],
}

const EXPLODED_PIPES: &[ExplodedPipeExpected] = &[
    ExplodedPipeExpected {
        file: "DWG-0100SP02-05 发油泵棚(二)工艺自控流程图.dxf",
        symbols: 254,
        segments: 264,
        runs: 321,
        connected_ports: 146,
        ports: 161,
        open_ends: 49,
        lines: &[
            "150-LD0-0410A-A1",
            "150-LD0-0410E-A1",
            "150-LD10-0410C-A1",
            "150-LD10-0410F-A1",
            "150-LD20-0407F-A1",
            "150-LD20-0410B-A1",
            "150-LD20-0410G-A1",
            "150-LD35-0410D-A1",
            "150-LD35-0410H-A1",
            "150-LD35-0411A-A1",
            "150-LD35-0411B-A1",
            "150-LD35-0414-A1",
            "150-LD35-0415-A1",
            "150-LG98-0406-A1",
            "150-LG98-0407-A1",
            "200-LD0-0407A-A1",
            "200-LD0-0407D-A1",
            "200-LD0-0408A-A1",
            "200-LD0-0408C-A1",
            "200-LD0-0408E-A1",
            "200-LD0-0409A-A1",
            "200-LD0-0409C-A1",
            "200-LD0-0412-A1",
            "200-LD10-0407C-A1",
            "200-LD10-0407E-A1",
            "200-LD10-0407H-A1",
            "200-LD10-0408B-A1",
            "200-LD10-0408D-A1",
            "200-LD10-0409B-A1",
            "200-LD10-0409D-A1",
            "200-LD10-0411-A1",
            "200-LD20-0407B-A1",
            "200-LD20-0407G-A1",
            "200-LD20-0410-A1",
            "200-LD20-0418-A1",
            "200-LG98-0407-A1",
            "200-LG98-0408-A1",
            "250-LD10-0417-A1",
            "250-LD20-0409-A1",
            "300-LD0-0416-A1",
            "300-LD10-0408-A1",
            "400-LD0-0413-A1",
        ],
    },
    ExplodedPipeExpected {
        file: "DWG-0100SP02-06 汽车装卸岛(一)工艺自控流程图.dxf",
        symbols: 131,
        segments: 179,
        runs: 244,
        connected_ports: 196,
        ports: 233,
        open_ends: 47,
        lines: &[
            "10-LD-0301C-B1",
            "10-LD-0302D-B1",
            "100-CGA-0319-A1",
            "100-LD0-0301A-A1",
            "100-LD0-0302A-A1",
            "100-LD10-0302B-A1",
            "100-LD20-0301B-A1",
            "100-LD35-0302C-A1",
            "100-LG92-0301-A1",
            "100-LG92-0302-A1",
            "100-QGA-0303-A1",
            "150-LD0-0307-A1",
            "150-LD10-0308-A1",
            "150-LD20-0309-A1",
            "150-LD35-0306-A1",
            "150-LD35-0415-A1",
            "150-LG92-0304-A1",
            "150-LG95-0305-A1",
            "150-LG98-0310-A1",
            "200-CGA-0311A-A1",
            "200-LD20-0418-A1",
            "200-LG98-0421-A1",
            "25-LD-0314-B1",
            "250-CGA-0311-A1",
            "250-LD10-0417-A1",
            "250-LG95-0420-A1",
            "300-LD0-0416-A1",
            "300-LG92-0419-A1",
            "300-QGA-0312-A1",
        ],
    },
    ExplodedPipeExpected {
        file: "DWG-0100SP02-07 汽车装卸岛(二)工艺自控流程图.dxf",
        symbols: 217,
        segments: 232,
        runs: 291,
        connected_ports: 261,
        ports: 339,
        open_ends: 38,
        lines: &[
            "10-LD-0304D-B1",
            "10-LD-0306D-B1",
            "10-LD-0307C-B1",
            "10-LG-0303B-B1",
            "10-LG-0305B-B1",
            "100-CGA-0320B-A1",
            "100-CGA-0321B-A1",
            "100-LD0-0304A-A1",
            "100-LD0-0306C-A1",
            "100-LD0-0307A-A1",
            "100-LD10-0304C-A1",
            "100-LD10-0306A-A1",
            "100-LD10-0307B-A1",
            "100-LD20-0304B-A1",
            "100-LD20-0306B-A1",
            "100-LG92-0305A-A1",
            "100-LG95-0303A-A1",
            "100-QGA-0320A-A1",
            "100-QGA-0321A-A1",
            "150-LD0-0307-A1",
            "150-LD10-0308-A1",
            "150-LD20-0309-A1",
            "150-LD35-0306-A1",
            "150-LG92-0304-A1",
            "150-LG95-0305-A1",
            "150-LG98-0310-A1",
            "200-LD20-0418-A1",
            "200-LG98-0421-A1",
            "25-LD-0314-B1",
            "25-LG-0313-B1",
            "250-CGA-0311-A1",
            "250-LD10-0417-A1",
            "250-LG95-0420-A1",
            "300-LD0-0416-A1",
            "300-LG92-0419-A1",
            "300-QGA-0312-A1",
        ],
    },
    ExplodedPipeExpected {
        file: "DWG-0100SP02-08 汽车装卸岛(三)工艺自控流程图.dxf",
        symbols: 227,
        segments: 241,
        runs: 287,
        connected_ports: 264,
        ports: 362,
        open_ends: 53,
        lines: &[
            "10-LD-0310C-B1",
            "10-LG-0308B-B1",
            "10-LG-0309B-B1",
            "10-LG-0311C-B1",
            "10-LG-0312B-B1",
            "10-LG-0313B-B1",
            "100-CGA-0322B-A1",
            "100-LD0-0310A-A1",
            "100-LD10-0310B-A1",
            "100-LG92-0308A-A1",
            "100-LG92-0309A-A1",
            "100-LG92-0311A-A1",
            "100-LG95-0311B-A1",
            "100-LG95-0312A-A1",
            "100-LG98-0313A-A1",
            "100-QGA-0322A-A1",
            "100-QGA-0323-A1",
            "150-LD0-0307-A1",
            "150-LD10-0308-A1",
            "150-LD20-0309-A1",
            "150-LD35-0306-A1",
            "150-LG92-0304-A1",
            "150-LG95-0305-A1",
            "150-LG98-0310-A1",
            "200-LG98-0421-A1",
            "25-LD-0314-B1",
            "25-LG-0313-B1",
            "250-CGA-0311-A1",
            "250-LD10-0417-A1",
            "250-LG95-0420-A1",
            "300-LD0-0416-A1",
            "300-LG92-0419-A1",
            "300-QGA-0312-A1",
        ],
    },
    ExplodedPipeExpected {
        file: "DWG-0100SP02-09 汽车装卸岛(四)工艺自控流程图.dxf",
        symbols: 178,
        segments: 196,
        runs: 226,
        connected_ports: 208,
        ports: 289,
        open_ends: 47,
        lines: &[
            "10-LG-0314B-B1",
            "10-LG-0315B-B1",
            "10-LG-0316B-B1",
            "10-LG-0317B-B1",
            "10-LG-0318B-B1",
            "100-LG92-0314A-A1",
            "100-LG92-0317A-A1",
            "100-LG95-0315A-A1",
            "100-LG95-0318A-A1",
            "100-LG98-0316A-A1",
            "100-QGA-0324-A1",
            "100-QGA-0325-A1",
            "150-LD0-0307-A1",
            "150-LD10-0308-A1",
            "150-LD20-0309-A1",
            "150-LD35-0306-A1",
            "150-LG92-0304-A1",
            "150-LG95-0305-A1",
            "150-LG98-0310-A1",
            "200-LG98-0421-A1",
            "25-LD-0314-B1",
            "25-LG-0313-B1",
            "250-LG95-0420-A1",
            "300-LG92-0419-A1",
            "300-QGA-0312-A1",
        ],
    },
    ExplodedPipeExpected {
        file: "DWG-0100SP02-10 汽车装卸岛(五)工艺自控流程图.dxf",
        symbols: 120,
        segments: 124,
        runs: 144,
        connected_ports: 98,
        ports: 127,
        open_ends: 53,
        lines: &[
            "100-LD0-0327-A1",
            "150-LD0-0307-A1",
            "150-LD10-0308-A1",
            "150-LD20-0309-A1",
            "150-LD35-0306-A1",
            "150-LG92-0304-A1",
            "150-LG95-0305-A1",
            "150-LG98-0310-A1",
            "25-LD-0314-B1",
            "25-LG-0313-B1",
            "80-LD0-0327B-A1",
            "80-LD10-0327C-A1",
            "80-LD20-0327D-A1",
            "80-LD35-0327A-A1",
            "80-LG92-0326A-A1",
            "80-LG95-0326B-A1",
            "80-LG98-0326C-A1",
        ],
    },
];

#[test]
fn cpecc_csv_line_endpoints_cover_every_butterfly_valve_on_ff02_06() {
    let expected = &SHEETS[0];
    let Some(doc) = load_sheet(expected.file) else {
        return;
    };
    let recognition = pid_legend::recognise(&doc, &Rules::load());
    let csv = pid_legend::to_csv(&recognition);
    let row = csv
        .lines()
        .find(|row| row.starts_with("100-FW,"))
        .expect("100-FW pipe row");
    for tag in expected.butterfly_line.0 {
        assert!(row.contains(tag), "{tag} missing from {row}");
    }
}

#[test]
fn cpecc_sheets_every_symbol_is_known_and_every_valve_has_its_own_tag() {
    let rules = Rules::builtin();
    let mut ran = Ran::new();
    for expected in SHEETS {
        let Some(doc) = ran.sheet(expected.file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);
        let name = expected.file;
        assert_eq!(
            recognition.units_per_mm, 100.0,
            "{name}: 1:100 model-space sheet"
        );
        assert!(
            recognition.unknown_blocks.is_empty(),
            "{name}: unknown blocks {:?}",
            recognition.unknown_blocks
        );
        assert_eq!(recognition.symbols.len(), expected.total, "{name}: symbols");

        let butterfly = tags_of(&recognition, "butterfly");
        assert_eq!(
            count(&recognition, "butterfly"),
            expected.butterfly,
            "{name}"
        );
        assert_eq!(
            butterfly.len(),
            expected.butterfly,
            "{name}: every butterfly valve tagged"
        );
        let distinct: BTreeSet<&str> = butterfly.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            butterfly.len(),
            "{name}: no BUV tag used twice"
        );
        assert!(
            butterfly
                .iter()
                .all(|t| pid_legend::shape_matches("BUV-9999", t)),
            "{name}: {butterfly:?}"
        );
        assert!(
            !recognition.orphan_tags.contains_key("蝶阀"),
            "{name}: BUV tags nobody claimed: {:?}",
            recognition.orphan_tags.get("蝶阀")
        );

        let evalve = tags_of(&recognition, "evalve");
        assert_eq!(count(&recognition, "evalve"), expected.evalve, "{name}");
        assert_eq!(
            evalve.len(),
            expected.evalve,
            "{name}: every motorised valve has its XV bubble"
        );
        let distinct: BTreeSet<&str> = evalve.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            evalve.len(),
            "{name}: no XV bubble used twice"
        );
        assert!(
            evalve.iter().all(|t| t.starts_with("XV-")),
            "{name}: {evalve:?}"
        );

        assert_eq!(count(&recognition, "tank"), expected.tanks, "{name}");
        assert_eq!(
            tags_of(&recognition, "tank").len(),
            expected.tanks,
            "{name}: every tank numbered"
        );
        // The XV bubble at a motorised valve is that valve's label once the
        // valve has its tag; the other field bubbles are instruments.
        assert_eq!(
            count(&recognition, "valve-label"),
            expected.evalve,
            "{name}: every motorised valve's bubble is its label"
        );
        assert_eq!(
            count(&recognition, "bubble") + count(&recognition, "valve-label"),
            expected.field_bubbles,
            "{name}"
        );
        assert_eq!(
            count(&recognition, "bubble-panel"),
            expected.panel_bubbles,
            "{name}"
        );
        assert_eq!(
            tags_of(&recognition, "bubble").len()
                + tags_of(&recognition, "valve-label").len()
                + tags_of(&recognition, "bubble-panel").len(),
            expected.field_bubbles + expected.panel_bubbles,
            "{name}: every bubble reads its own lettering"
        );

        // Every box sits on the sheet.
        for s in &recognition.symbols {
            assert!(
                s.bbox.0 >= -100.0
                    && s.bbox.2 <= 43000.0
                    && s.bbox.1 >= -100.0
                    && s.bbox.3 <= 30000.0,
                "{name}: {} boxed off the sheet at {:?}",
                s.source,
                s.bbox
            );
        }

        // The pipe: every PIPE-* stroke is in a run, the runs end at the
        // valves' connection points (0.00 mm off on these sheets), at S / K
        // circles and at the sheet connectors, and each valve knows the line
        // number lettered along the pipe it sits in.
        let pipes = &recognition.pipes;
        assert_eq!(
            pipes.segments, expected.pipe_strokes,
            "{name}: pipe strokes"
        );
        assert_eq!(pipes.runs.len(), expected.runs, "{name}: runs");
        assert_eq!(
            (pipes.connected_ports, pipes.ports),
            expected.connected_ports,
            "{name}: connection points a pipe end meets"
        );
        assert_eq!(pipes.open_ends, expected.open_ends, "{name}: open ends");
        assert!(
            pipes.runs.iter().map(|r| r.segments).sum::<usize>() >= expected.pipe_strokes,
            "{name}: every stroke is in a run (a tee only adds strokes)"
        );
        if !expected.evalve_line.is_empty() {
            for s in recognition
                .symbols
                .iter()
                .filter(|s| s.class == "evalve" && !s.source.starts_with("circle"))
            {
                assert_eq!(
                    s.lines,
                    [expected.evalve_line.to_string()],
                    "{name}: {:?} sits in {}",
                    s.tag,
                    expected.evalve_line
                );
            }
        }
        let (lettered, line) = expected.butterfly_line;
        for s in recognition
            .symbols
            .iter()
            .filter(|s| s.class == "butterfly")
        {
            let tag = s.tag.as_deref().unwrap_or("");
            if lettered.contains(&tag) {
                assert_eq!(s.lines, [line.to_string()], "{name}: {tag} sits in {line}");
            } else {
                assert!(
                    s.lines.is_empty(),
                    "{name}: {tag} is on an unlettered branch: {:?}",
                    s.lines
                );
            }
        }
        // The vent stubs: the pipe drawn over each stub's stem reaches it at
        // the far end of the stem, so the stub sits in the header's line.
        let (vents, vent_line) = expected.vents_in_line;
        let in_line = recognition
            .symbols
            .iter()
            .filter(|s| s.class == "vent" && s.lines == [vent_line.to_string()])
            .count();
        assert_eq!(in_line, vents, "{name}: vent stubs in {vent_line}");
    }
    ran.finish("cpecc_sheets_every_symbol_is_known_and_every_valve_has_its_own_tag");
}

type DrainageCase = (&'static str, &'static [&'static str], &'static [(i64, i64)]);

/// W6: both drainage drawings are first-class fixtures. Before the block
/// ports were described, WS02-05 had 31 open pipe ends: 21 were exactly on
/// the rims of its eight circular drainage nodes. WS02-06 had 14: five were
/// exactly at the throats of its five funnel blocks. The lists below account
/// for every end left after those real connections are represented:
///
/// - WS02-05: four DN110 building laterals, four termini at named treatment
///   facilities, and both ends of one isolated 2.3 mm stroke.
/// - WS02-06: two incoming branches after sheet references, one pool-boundary
///   termination, and the two sides of each of three explicitly drawn pumps.
#[test]
fn cpecc_drainage_sheets_name_references_and_account_for_every_open_end() {
    let cases: &[DrainageCase] = &[
        (
            "DWG-0100WS02-05 辅助生产区排水流程图.dxf",
            &["化粪池", "去往中水池", "生活污水处理装置"],
            &[
                (13071, 16977),
                (14997, 22677),
                (19269, 16977),
                (21541, 13046),
                (21541, 13612),
                (21541, 14204),
                (21541, 18564),
                (23682, 4589),
                (24621, 4929),
                (24621, 5157),
            ],
        ),
        (
            "DWG-0100WS02-06 水池排水流程图一.dxf",
            &["去往雨水监控池", "库区来含油污水", "铁路区域来含油污水"],
            &[
                (8075, 18139),
                (10096, 19557),
                (16308, 6609),
                (18284, 21713),
                (18284, 23963),
                (18769, 21713),
                (18769, 23963),
                (24947, 21713),
                (25432, 21713),
            ],
        ),
    ];

    let rules = Rules::builtin();
    let mut ran = Ran::new();
    for &(file, expected_tags, expected_open) in cases {
        let Some(doc) = ran.sheet(file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);

        let mut tags = tags_of(&recognition, "sheet-ref");
        tags.sort_unstable();
        assert_eq!(tags, expected_tags, "{file}: directional references");

        let mut open: Vec<(i64, i64)> = recognition
            .pipes
            .runs
            .iter()
            .flat_map(|run| {
                run.ends
                    .iter()
                    .enumerate()
                    .filter(|(_, end)| **end == pid_pipes::End::Open)
                    .map(|(side, _)| {
                        let point = if side == 0 {
                            run.path[0]
                        } else {
                            *run.path.last().unwrap()
                        };
                        (point.0.round() as i64, point.1.round() as i64)
                    })
            })
            .collect();
        open.sort_unstable();
        assert_eq!(open, expected_open, "{file}: unexplained pipe end");
    }
    ran.finish("cpecc_drainage_sheets_name_references_and_account_for_every_open_end");
}

/// W7: the exploded sheets hand the long axis runs already discovered by the
/// symbol pass to the ordinary pipe tracer. Components that reach neither a
/// process port nor a line number are table/instrument noise and stay out.
#[test]
fn cpecc_exploded_sheets_trace_process_pipe_and_numbered_families() {
    let rules = Rules::builtin();
    let mut ran = Ran::new();
    for expected in EXPLODED_PIPES {
        let Some(doc) = ran.sheet(expected.file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);
        let pipes = &recognition.pipes;
        assert_eq!(
            recognition.symbols.len(),
            expected.symbols,
            "{}",
            expected.file
        );
        assert_eq!(
            pipes.segments, expected.segments,
            "{}: strokes",
            expected.file
        );
        assert_eq!(pipes.runs.len(), expected.runs, "{}: runs", expected.file);
        assert_eq!(
            (pipes.connected_ports, pipes.ports),
            (expected.connected_ports, expected.ports),
            "{}: ports",
            expected.file
        );
        assert_eq!(
            pipes.open_ends, expected.open_ends,
            "{}: open ends",
            expected.file
        );
        assert!(
            pipes
                .runs
                .iter()
                .all(|run| run.path.len() >= 2 && !run.handles.is_empty()),
            "{}: every run keeps selectable source geometry",
            expected.file
        );
        let by_line = pipes.by_line();
        assert_eq!(
            by_line.keys().copied().collect::<Vec<_>>(),
            expected.lines,
            "{}: line numbers",
            expected.file
        );

        if expected.file.contains("SP02-06") {
            let tags_on = |line: &str| {
                let mut tags: Vec<&str> = pipes
                    .symbols_on(line)
                    .into_iter()
                    .filter_map(|index| recognition.symbols[index].tag.as_deref())
                    .collect();
                tags.sort_unstable();
                tags
            };
            assert_eq!(
                tags_on("100-CGA-0319-A1"),
                ["CVV0319", "FA0319"],
                "the breathing-gas line reaches its breather valve and flame arrester"
            );
            // Each of the lines in from the previous sheet is lettered just
            // above itself, 7 mm from the next. The QGA line's number is its
            // own and not the petrol line's above it, whose reference arrow
            // it used to be given: it runs to its own valve.
            assert_eq!(
                tags_on("100-QGA-0303-A1"),
                ["XV-0301"],
                "the QGA line runs from its arrow to its own valve"
            );
            assert_eq!(
                tags_on("100-LG92-0302-A1"),
                ["接图 DWG-0100SP02-04"],
                "the petrol line above it has the previous-sheet reference"
            );
            assert_eq!(
                tags_on("25-LD-0314-B1"),
                ["接图 DWG-0100SP02-07"],
                "the drain line reaches the next-sheet reference"
            );
            assert_eq!(tags_on("300-QGA-0312-A1"), ["XV-0302"]);
            let classes_on = |line: &str| {
                pipes
                    .symbols_on(line)
                    .into_iter()
                    .map(|index| recognition.symbols[index].class.as_str())
                    .collect::<BTreeSet<_>>()
            };
            assert_eq!(
                classes_on("250-CGA-0311-A1"),
                BTreeSet::from(["flow-arrow"])
            );
            assert_eq!(
                classes_on("300-QGA-0312-A1"),
                BTreeSet::from(["evalve", "flow-arrow"])
            );
            assert_eq!(
                classes_on("100-QGA-0303-A1"),
                BTreeSet::from(["evalve", "flow-arrow"])
            );
            // The drain branches of the two arms, lettered with the letter
            // of the branch, each between its own pair of ball valves.
            assert_eq!(tags_on("10-LD-0301C-B1"), ["BV0301A", "BV0301B"]);
            assert_eq!(tags_on("10-LD-0302D-B1"), ["BV0302A", "BV0302B"]);
            assert_eq!(pipes.family_of("10-LD-0301C-B1"), "LD-0301C");
            assert_eq!(pipes.family_of("100-CGA-0319-A1"), "CGA-0319");
            assert!(pipes.by_family().contains_key("CGA-0319"));
        }
    }
    ran.finish("cpecc_exploded_sheets_trace_process_pipe_and_numbered_families");
}

/// The loading-island sheets: symbols are loose strokes, bubbles are small.
#[test]
fn cpecc_exploded_sheets_read_every_bubble_and_name_the_tagged_valves() {
    let rules = Rules::builtin();
    let mut ran = Ran::new();
    // SP02-07's flame arresters and SP02-05's flow indicators are drawn in
    // pipe-length strokes and are found for their tags by the second pass
    // (`second_pass` names the classes all of whose symbols must be); SP02-07's
    // five flow indicators are ordinary first-pass claims.
    // SP02-05's ten relief branches are each two gates and a relief valve
    // drawn touching; all ten come apart (five used to be held together by
    // the stem arrow beside the lower gate), so no symbol there carries more
    // than one tag.
    for (
        file,
        bubbles,
        ball_valves,
        check_valves,
        evalves,
        gates,
        relief_valves,
        reducers,
        arresters,
        indicators,
        second_pass,
    ) in [
        (
            "DWG-0100SP02-07 汽车装卸岛(二)工艺自控流程图.dxf",
            43 + 9,
            25,
            10,
            4,
            10,
            0,
            0,
            2,
            5,
            &["flame-arrester"][..],
        ),
        (
            "DWG-0100SP02-05 发油泵棚(二)工艺自控流程图.dxf",
            80 + 38,
            0,
            5,
            27,
            20,
            10,
            5,
            0,
            5,
            &["flow-indicator"][..],
        ),
    ] {
        let Some(doc) = ran.sheet(file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);
        assert_eq!(recognition.units_per_mm, 1.0, "{file}: paper mm");
        assert!(
            recognition.unknown_blocks.is_empty(),
            "{file}: {:?}",
            recognition.unknown_blocks
        );
        // The bubble at an actuated valve -- XV at a motorised valve, FV at a
        // control valve -- is that valve's label once the valve has its tag;
        // the rest are instruments.
        let labels = count(&recognition, "valve-label");
        assert_eq!(
            labels,
            evalves + count(&recognition, "control-valve"),
            "{file}: every actuated valve's bubble is its label"
        );
        let all_bubbles =
            count(&recognition, "bubble") + count(&recognition, "bubble-panel") + labels;
        assert_eq!(all_bubbles, bubbles, "{file}: bubbles");
        assert_eq!(
            tags_of(&recognition, "bubble").len()
                + tags_of(&recognition, "bubble-panel").len()
                + tags_of(&recognition, "valve-label").len(),
            bubbles,
            "{file}: every bubble reads its lettering"
        );
        for (class, expected) in [
            ("ball-valve", ball_valves),
            ("check-valve", check_valves),
            ("evalve", evalves),
            ("gate", gates),
            ("relief-valve", relief_valves),
            ("flame-arrester", arresters),
            ("flow-indicator", indicators),
        ] {
            assert_eq!(count(&recognition, class), expected, "{file}: {class}");
            assert_eq!(
                tags_of(&recognition, class).len(),
                expected,
                "{file}: every {class} tagged"
            );
        }
        let joined: Vec<&str> = recognition
            .symbols
            .iter()
            .filter_map(|s| s.tag.as_deref())
            .filter(|t| t.contains(" + "))
            .collect();
        assert!(
            joined.is_empty(),
            "{file}: symbols still joined: {joined:?}"
        );
        let gate_tags = tags_of(&recognition, "gate");
        let distinct: BTreeSet<&str> = gate_tags.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            gate_tags.len(),
            "{file}: no GV tag used twice"
        );
        for s in &recognition.symbols {
            if second_pass.contains(&s.class.as_str()) {
                assert!(s.source.contains("second pass"), "{file}: {}", s.source);
                let (w, h) = (s.bbox.2 - s.bbox.0, s.bbox.3 - s.bbox.1);
                assert!(
                    (2.0..6.0).contains(&w) && (2.0..6.0).contains(&h),
                    "{file}: {} boxed without pipe: {w:.2} x {h:.2}",
                    s.source
                );
            }
        }
        for label in ["阻火器", "流量指示"] {
            assert!(
                !recognition.orphan_tags.contains_key(label),
                "{file}: {label} tags nobody claimed: {:?}",
                recognition.orphan_tags.get(label)
            );
        }
        let ball_tags = tags_of(&recognition, "ball-valve");
        let distinct: BTreeSet<&str> = ball_tags.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            ball_tags.len(),
            "{file}: no BV tag used twice"
        );
        // Dictionary-named shapes: every FV control valve reads its FV bubble.
        let control = tags_of(&recognition, "control-valve");
        assert_eq!(
            control.len(),
            count(&recognition, "control-valve"),
            "{file}"
        );
        assert!(
            control.iter().all(|t| t.starts_with("FV-")),
            "{file}: {control:?}"
        );
        assert!(
            !recognition.orphan_tags.contains_key("球阀"),
            "{file}: BV tags nobody claimed: {:?}",
            recognition.orphan_tags.get("球阀")
        );
        // The eccentric reducer on each pump suction carries no tag and is
        // named by the dictionary; with it named, neither sheet has a shape
        // left unnamed.
        assert_eq!(count(&recognition, "eccentric-reducer"), reducers, "{file}");
        assert!(
            recognition.unknown_shapes.is_empty(),
            "{file}: {:?}",
            recognition.unknown_shapes
        );
    }
    ran.finish("cpecc_exploded_sheets_read_every_bubble_and_name_the_tagged_valves");
}

/// The symbols come out in the same order every time the sheet is read. The
/// exploded family's components once came in the order a union-find's roots
/// happened to land, which followed a HashMap's iteration -- SP02-10 read
/// four times gave the ball valves in four orders, so the panel's rows
/// jumped on every `PIDLEGEND ON` and `End::Symbol(i)` named a different
/// symbol each run. Components now come by their first stroke, in the
/// sheet's own order.
#[test]
fn cpecc_symbols_come_in_the_same_order_every_run() {
    let rules = Rules::builtin();
    let Some(doc) = load_sheet("DWG-0100SP02-10 汽车装卸岛(五)工艺自控流程图.dxf")
    else {
        return;
    };
    let order = || -> Vec<(String, (i64, i64), Option<String>)> {
        pid_legend::recognise(&doc, &rules)
            .symbols
            .iter()
            .map(|s| {
                (
                    s.class.clone(),
                    (
                        (s.at.0 * 10.0).round() as i64,
                        (s.at.1 * 10.0).round() as i64,
                    ),
                    s.tag.clone(),
                )
            })
            .collect()
    };
    let first = order();
    assert_eq!(first.len(), 120);
    for run in 1..4 {
        assert_eq!(
            order(),
            first,
            "run {run} read the symbols in another order"
        );
    }
}

/// SP02-10 draws its valves touching the pipe and each other: a ball valve
/// against a strainer, a check valve against a ball valve, a coupling
/// against a ball valve. Each comes apart into its two symbols, and the
/// ball valve is one dictionary id however much pipe touched it.
#[test]
fn cpecc_sp02_10_joined_symbols_come_apart_and_are_named() {
    let rules = Rules::builtin();
    let Some(doc) = load_sheet("DWG-0100SP02-10 汽车装卸岛(五)工艺自控流程图.dxf")
    else {
        return;
    };
    let recognition = pid_legend::recognise(&doc, &rules);
    for (class, expected, tagged) in [
        ("ball-valve", 24, 2),
        ("check-valve", 8, 2),
        // Seven gates in a row on the 0326/0327 risers, each carrying its
        // own tag (see below), plus the four elsewhere.
        ("gate", 11, 7),
        ("y-strainer", 6, 0),
        ("quick-coupling", 4, 0),
        ("normally-open-valve", 2, 0),
        ("additive-tank", 2, 0),
        ("globe-valve", 2, 0),
        ("pipe-cap", 2, 0),
        ("flame-arrester", 2, 0),
        ("breather-valve", 2, 0),
        ("vent-outlet", 2, 0),
        // The two flow indicators on the 0326 / 0327 risers: a 5 mm D-shaped
        // body of pipe-length strokes, found for FI0326 / FI0327 by the
        // second pass.
        ("flow-indicator", 2, 2),
        // The two unloading arms over BV0326 / BV0327: not the `11111` block
        // of the other islands but a curved polyline with a 3.9 x 1.4 mm
        // bracket at its end, two strokes of which are pipe-length -- a
        // second-pass shape the dictionary names.
        ("loading-arm", 2, 2),
    ] {
        assert_eq!(count(&recognition, class), expected, "{class}");
        assert_eq!(tags_of(&recognition, class).len(), tagged, "{class} tagged");
    }
    let mut indicators: Vec<&str> = tags_of(&recognition, "flow-indicator");
    indicators.sort_unstable();
    assert_eq!(indicators, ["FI0326", "FI0327"]);
    assert!(
        !recognition.orphan_tags.contains_key("流量指示"),
        "{:?}",
        recognition.orphan_tags.get("流量指示")
    );
    // The dictionary's ball valve, 22 times, none carrying a stub: all one
    // size. (The two BV-tagged ones are a larger drawing of their own.)
    let small: Vec<&pid_legend::Recognized> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "ball-valve" && shape_id(s) == "5311cc3f")
        .collect();
    assert_eq!(small.len(), 22);
    for s in small {
        let (w, h) = (s.bbox.2 - s.bbox.0, s.bbox.3 - s.bbox.1);
        assert!(
            (w.max(h) - 2.8).abs() < 0.1 && (w.min(h) - 1.4).abs() < 0.1,
            "{}: {w:.2} x {h:.2} mm",
            s.source
        );
    }
    // Everything the sheet repeats is now named or ignored.
    assert!(
        recognition.unknown_shapes.is_empty(),
        "{:?}",
        recognition.unknown_shapes
    );
    // The row of seven gates on the 80-LG92/LD20-0326A..0327D risers: each
    // tag sits 6 mm left of its own valve and 3 mm right of the neighbour's,
    // so nearest-first paired the whole row one valve to the left, orphaned
    // GV0326A and left the seventh gate unnamed. The one-to-one pairing puts
    // every tag on its own valve, left to right.
    let mut row: Vec<(f64, &str)> = recognition
        .symbols
        .iter()
        .filter(|s| s.class == "gate" && (s.at.1 / recognition.units_per_mm - 150.1).abs() < 0.5)
        .map(|s| {
            (
                s.at.0 / recognition.units_per_mm,
                s.tag.as_deref().unwrap_or("-"),
            )
        })
        .collect();
    row.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(
        row.iter().map(|(_, tag)| *tag).collect::<Vec<_>>(),
        ["GV0326A", "GV0326B", "GV0326C", "GV0327A", "GV0327B", "GV0327C", "GV0327D"],
        "{row:?}"
    );
    assert!(
        !recognition.orphan_tags.contains_key("闸阀"),
        "{:?}",
        recognition.orphan_tags.get("闸阀")
    );
    // QK-0302 / QK-0303 are the additive skids' equipment numbers (they sit in
    // the equipment table too), not quick-coupling tags: no class claims them
    // and none reports them.
    assert!(
        !recognition
            .orphan_tags
            .keys()
            .any(|label| label.contains("快速接头") || label.contains("橇块")),
        "{:?}",
        recognition.orphan_tags
    );
}

/// With the dictionary as named on 2026-09-07, four of the loading-island
/// sheets have nothing left unnamed: every repeated shape is a symbol class
/// or an ignore.
#[test]
fn cpecc_loading_island_sheets_have_no_unnamed_shape_left() {
    let rules = Rules::builtin();
    let mut ran = Ran::new();
    // SP02-08 has four globe valves: the fourth used to be taken for a gate by
    // GV0311A, whose own gate stands 6 mm to the right of it; a tag no longer
    // pulls a shape the dictionary names as another class.
    // Each sheet's flame arresters (one per loading lane's vapour return) are
    // drawn in pipe-length strokes: the second pass finds them for their FA
    // tags, one each, all the same shape.
    for (file, globe_valves, small_check_valves, arresters) in [
        ("DWG-0100SP02-06 汽车装卸岛(一)工艺自控流程图.dxf", 11, 3, 1),
        ("DWG-0100SP02-07 汽车装卸岛(二)工艺自控流程图.dxf", 4, 0, 2),
        ("DWG-0100SP02-08 汽车装卸岛(三)工艺自控流程图.dxf", 4, 0, 2),
        ("DWG-0100SP02-09 汽车装卸岛(四)工艺自控流程图.dxf", 4, 0, 2),
    ] {
        let Some(doc) = ran.sheet(file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);
        assert!(
            recognition.unknown_shapes.is_empty(),
            "{file}: {:?}",
            recognition.unknown_shapes
        );
        assert_eq!(count(&recognition, "globe-valve"), globe_valves, "{file}");
        let found: Vec<&pid_legend::Recognized> = recognition
            .symbols
            .iter()
            .filter(|s| s.class == "flame-arrester")
            .collect();
        assert_eq!(found.len(), arresters, "{file}");
        for s in &found {
            assert!(
                s.tag.as_deref().is_some_and(|t| t.starts_with("FA03")),
                "{file}: {:?}",
                s.tag
            );
            assert_eq!(shape_id(s), "2bbe9e32", "{file}: {}", s.source);
        }
        assert!(
            !recognition.orphan_tags.contains_key("阻火器"),
            "{file}: {:?}",
            recognition.orphan_tags.get("阻火器")
        );
        // The small check valves beside the pumps carry no tag; the tagged
        // ones are the tag-class claims.
        let untagged_checks = recognition
            .symbols
            .iter()
            .filter(|s| s.class == "check-valve" && s.tag.is_none())
            .count();
        assert_eq!(untagged_checks, small_check_valves, "{file}");
    }
    ran.finish("cpecc_loading_island_sheets_have_no_unnamed_shape_left");
}

/// Every loading arm on the five island sheets carries its own tag. The arms
/// stand in columns 9.5 mm apart with each tag lettered under its own arm,
/// which nearest-first read one arm down (top arm unnamed, bottom tag an
/// orphan: 7 arms and 7 tags over SP02-06..09); pairing as many as possible,
/// then shortest, reads each column top to bottom as the sheet numbers it.
/// SP02-10's two unloading arms are not the `11111` block but loose strokes
/// -- a curved polyline into a 3.9 x 1.4 mm bracket -- which the second pass
/// brings back and the dictionary names (`b6f54271`).
#[test]
fn cpecc_every_loading_arm_carries_its_own_tag() {
    let rules = Rules::builtin();
    let mut ran = Ran::new();
    // (file, columns left to right, each top to bottom, drawn as)
    for (file, columns, drawn_as) in [
        (
            "DWG-0100SP02-06 汽车装卸岛(一)工艺自控流程图.dxf",
            &[&["LA-0319", "LA-0301", "LA-0302"][..]][..],
            "11111",
        ),
        (
            "DWG-0100SP02-07 汽车装卸岛(二)工艺自控流程图.dxf",
            &[
                &["LA-0320", "LA-0303", "LA-0304"][..],
                &["LA-0321", "LA-0305", "LA-0306", "LA-0307"][..],
            ][..],
            "11111",
        ),
        (
            "DWG-0100SP02-08 汽车装卸岛(三)工艺自控流程图.dxf",
            &[
                &["LA-0322", "LA-0308", "LA-0309", "LA-0310"][..],
                &["LA-0323", "LA-0311", "LA-0312", "LA-0313"][..],
            ][..],
            "11111",
        ),
        (
            "DWG-0100SP02-09 汽车装卸岛(四)工艺自控流程图.dxf",
            &[
                &["LA-0324", "LA-0314", "LA-0315", "LA-0316"][..],
                &["LA-0325", "LA-0317", "LA-0318"][..],
            ][..],
            "11111",
        ),
        (
            "DWG-0100SP02-10 汽车装卸岛(五)工艺自控流程图.dxf",
            &[&["LA-0326"][..], &["LA-0327"][..]][..],
            "shape b6f54271 (4 strokes, second pass)",
        ),
    ] {
        let Some(doc) = ran.sheet(file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);
        let mut arms: Vec<&pid_legend::Recognized> = recognition
            .symbols
            .iter()
            .filter(|s| s.class == "loading-arm")
            .collect();
        let expected: usize = columns.iter().map(|c| c.len()).sum();
        assert_eq!(arms.len(), expected, "{file}: loading arms");
        for arm in &arms {
            assert_eq!(arm.source, drawn_as, "{file}: {:?}", arm.at);
            assert!(
                arm.tag_distance_mm.is_some_and(|d| d <= 25.0),
                "{file}: arm at {:?} tagged {:?} at {:?} mm",
                arm.at,
                arm.tag,
                arm.tag_distance_mm
            );
        }
        // Columns: arms sorted by x, a new column wherever x jumps; each
        // read top to bottom.
        arms.sort_by(|a, b| a.at.0.total_cmp(&b.at.0));
        let mut by_column: Vec<Vec<&pid_legend::Recognized>> = Vec::new();
        for &arm in &arms {
            match by_column.last_mut() {
                Some(column) if arm.at.0 - column[0].at.0 <= 20.0 => column.push(arm),
                _ => by_column.push(vec![arm]),
            }
        }
        let read: Vec<Vec<&str>> = by_column
            .into_iter()
            .map(|mut column| {
                column.sort_by(|a, b| b.at.1.total_cmp(&a.at.1));
                column
                    .iter()
                    .map(|s| s.tag.as_deref().unwrap_or("-"))
                    .collect()
            })
            .collect();
        let expected: Vec<Vec<&str>> = columns.iter().map(|c| c.to_vec()).collect();
        assert_eq!(read, expected, "{file}");
        assert!(
            !recognition.orphan_tags.contains_key("鹤管总成"),
            "{file}: LA tags nobody claimed: {:?}",
            recognition.orphan_tags.get("鹤管总成")
        );
    }
    ran.finish("cpecc_every_loading_arm_carries_its_own_tag");
}

/// On the six loading-island sheets the 34 pieces of unclaimed tag-shaped
/// lettering were 19 range annotations, 6 table rows and 9 loading-arm tags;
/// with every loading arm now carrying its own tag (see
/// `cpecc_every_loading_arm_carries_its_own_tag`) the 9 are claimed, every
/// range is complete, and no sheet reports an orphan. The 25 pieces that
/// remain unclaimed are still in the report, on the line that says what
/// they are.
#[test]
fn cpecc_unclaimed_lettering_on_the_loading_islands_is_sorted() {
    let rules = Rules::builtin();
    let mut ran = Ran::new();
    // (file, range annotations per label with the ones naming a missing
    // member, duplicates per label, orphans per label)
    for (file, ranges, duplicates, orphans) in [
        (
            "DWG-0100SP02-05 发油泵棚(二)工艺自控流程图.dxf",
            vec![("电动阀", 8, Vec::<&str>::new())],
            vec![("电动阀", vec!["XV-0407C", "XV-0407F", "XV-0408E"])],
            Vec::<(&str, Vec<&str>)>::new(),
        ),
        (
            "DWG-0100SP02-06 汽车装卸岛(一)工艺自控流程图.dxf",
            vec![("鹤管总成", 1, vec![])],
            vec![
                ("电动阀", vec!["XV-0301", "XV-0302"]),
                ("鹤管总成", vec!["LA-0319"]),
            ],
            vec![],
        ),
        (
            "DWG-0100SP02-07 汽车装卸岛(二)工艺自控流程图.dxf",
            vec![("电动阀", 2, vec![]), ("鹤管总成", 2, vec![])],
            vec![],
            vec![],
        ),
        (
            "DWG-0100SP02-08 汽车装卸岛(三)工艺自控流程图.dxf",
            vec![("电动阀", 1, vec![]), ("鹤管总成", 2, vec![])],
            vec![],
            vec![],
        ),
        (
            "DWG-0100SP02-09 汽车装卸岛(四)工艺自控流程图.dxf",
            vec![("鹤管总成", 2, vec![])],
            vec![],
            vec![],
        ),
        (
            "DWG-0100SP02-10 汽车装卸岛(五)工艺自控流程图.dxf",
            vec![("鹤管总成", 1, vec![])],
            vec![],
            vec![],
        ),
    ] {
        let Some(doc) = ran.sheet(file) else {
            continue;
        };
        let recognition = pid_legend::recognise(&doc, &rules);
        assert_eq!(
            recognition.range_annotations.len(),
            ranges.len(),
            "{file}: range labels {:?}",
            recognition.range_annotations.keys()
        );
        for (label, count, incomplete) in ranges {
            let found = &recognition.range_annotations[label];
            assert_eq!(found.len(), count, "{file}: {label} ranges {found:?}");
            let with_missing: Vec<&str> = found
                .iter()
                .filter(|a| !a.missing.is_empty())
                .map(|a| a.value.as_str())
                .collect();
            assert_eq!(with_missing, incomplete, "{file}: {label}");
            // Every member a range names and no symbol carries is an orphan.
            for a in found {
                for m in &a.missing {
                    assert!(
                        recognition.orphan_tags[label].contains(m),
                        "{file}: {m} missing from {a:?} but not an orphan"
                    );
                }
            }
        }
        assert_eq!(
            recognition.duplicate_tags.len(),
            duplicates.len(),
            "{file}: duplicate labels {:?}",
            recognition.duplicate_tags.keys()
        );
        for (label, tags) in duplicates {
            assert_eq!(recognition.duplicate_tags[label], tags, "{file}: {label}");
        }
        assert_eq!(
            recognition.orphan_tags.len(),
            orphans.len(),
            "{file}: orphan labels {:?}",
            recognition.orphan_tags
        );
        for (label, tags) in orphans {
            assert_eq!(recognition.orphan_tags[label], tags, "{file}: {label}");
        }
        // The flow arrows' tags are not worth chasing: their line says how
        // many carry one and nothing about where the others stand.
        let report = pid_legend::report(&recognition);
        let arrows = report
            .iter()
            .find(|l| l.contains("(flow-arrow)"))
            .unwrap_or_else(|| panic!("{file}: no flow-arrow line in {report:#?}"));
        assert!(!arrows.contains("UNTAGGED"), "{file}: {arrows}");
    }
    ran.finish("cpecc_unclaimed_lettering_on_the_loading_islands_is_sorted");
}

#[test]
fn cpecc_sheet_legend_round_trips_through_apply_and_clear() {
    let rules = Rules::builtin();
    let Some(mut doc) = load_sheet(SHEETS[0].file) else {
        return;
    };
    let recognition = pid_legend::recognise(&doc, &rules);
    let before = doc.entity_count();
    let added = pid_legend::apply(&mut doc, &recognition, &rules);
    // A rectangle and a label per symbol; a polyline per run on the layer of
    // each line it carries, a ring at each open end.
    let pipes = &recognition.pipes;
    let drawn_runs: usize = pipes
        .runs
        .iter()
        .map(|r| {
            let layers = r.lines.len().max(1);
            let open = r
                .ends
                .iter()
                .filter(|e| **e == pid_pipes::End::Open)
                .count();
            layers * (1 + open)
        })
        .sum();
    assert_eq!(
        pid_legend::pipe_entities(&recognition, &rules).len(),
        drawn_runs
    );
    assert_eq!(added, recognition.symbols.len() * 2 + drawn_runs);
    assert_eq!(pid_legend::legend_handles(&doc).len(), added);
    for layer in [
        "PID-PIPE-100-FW",
        "PID-PIPE-150-FW",
        pid_legend::PIPE_NONE_LAYER,
    ] {
        assert!(doc.layers.get(layer).is_some(), "{layer}");
    }
    let rings = doc
        .model_space_entities()
        .filter(|e| {
            matches!(e, EntityType::Circle(_))
                && e.common().layer.starts_with(pid_legend::PIPE_LAYER_PREFIX)
        })
        .count();
    assert!(
        rings >= pipes.open_ends,
        "{rings} rings for {} open ends",
        pipes.open_ends
    );
    // Labels are 1.3 mm on a 1:100 sheet: 130 drawing units.
    let label_height = doc
        .model_space_entities()
        .find_map(|e| match e {
            EntityType::Text(t) if pid_legend::is_legend_layer(&t.common.layer) => Some(t.height),
            _ => None,
        })
        .unwrap();
    assert!((label_height - 130.0).abs() < 1e-6, "{label_height}");
    assert_eq!(pid_legend::clear(&mut doc), added);
    assert_eq!(doc.entity_count(), before);
}
