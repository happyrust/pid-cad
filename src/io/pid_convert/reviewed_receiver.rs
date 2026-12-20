//! An explicit, drawing-scoped decision for an exploded horizontal pig receiver.
//! Require the schedule, a second tag inside the barrel and a complete outline.
use super::{parse_equipment_tag, ConfidenceTier, ConvertedSymbol, SheetRecognition};
use crate::io::pid_publish::ClassMapSpec;
use document::{Document, EntityType};

#[path = "receiver_review.rs"]
pub(crate) mod review;

const NOZZLE: &str = r"Equipment Components\Nozzles\Flanged Nozzle.sym";
const SOURCE: &str = "reviewed-new-receiver";
const SYMBOL: &str = r"Equipment\Vessels\Horizontal Drums\Pig Trap.sym";
type Point = (f64, f64);
type Stroke = (Point, Point, u64);
type Bounds = (f64, f64, f64, f64);

fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}

fn near(a: Point, b: Point, tol: f64) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= tol
}

fn outline(lines: &[Stroke], tag: Point, upm: f64) -> Option<(Bounds, Vec<u64>)> {
    let tol = 0.15 * upm;
    let side = |x: Point, y: Point| {
        unique(lines.iter().filter_map(|&(a, b, h)| {
            ((near(a, x, tol) && near(b, y, tol)) || (near(a, y, tol) && near(b, x, tol)))
                .then_some(h)
        }))
    };
    let mut candidates = Vec::new();
    for &(left, right, lower) in lines {
        let (x0, y0) = left;
        let x1 = right.0;
        if (right.1 - y0).abs() > tol || !(x0 < tag.0 && tag.0 < x1 && y0 < tag.1) {
            continue;
        }
        for &(a, b, upper) in lines {
            let y1 = a.1;
            let height = y1 - y0;
            if !(tag.1 < y1 && height > 4. * upm && (2.0..=9.0).contains(&((x1 - x0) / height)))
                || !near(a, (x0, y1), tol)
                || !near(b, (x1, y1), tol)
            {
                continue;
            }
            let Some(divider) = side(left, a) else {
                continue;
            };
            let Some(&(lid_low, lid_high, lid)) = unique(lines.iter().filter(|(c, d, _)| {
                (c.0 - x1).abs() <= tol
                    && (d.0 - x1).abs() <= tol
                    && c.1 < y0 - tol
                    && d.1 > y1 + tol
                    && y0 - c.1 < height * 0.4
                    && d.1 - y1 < height * 0.4
            })) else {
                continue;
            };
            let Some(&(c, d, outer)) = unique(lines.iter().filter(|(c, d, _)| {
                c.0 > x1 + tol
                    && c.0 < x1 + height * 0.4
                    && (c.0 - d.0).abs() <= tol
                    && (c.1 - lid_low.1).abs() <= tol
                    && (d.1 - lid_high.1).abs() <= tol
            })) else {
                continue;
            };
            let (Some(bottom), Some(top)) = (side(lid_low, c), side(lid_high, d)) else {
                continue;
            };
            for &(lo, hi, neck) in lines {
                if !(lo.0 < x0 - tol
                    && lo.0 > x0 - 2.0 * height
                    && (lo.0 - hi.0).abs() <= tol
                    && y0 + tol < lo.1
                    && lo.1 < hi.1
                    && hi.1 < y1 - tol
                    && (0.25..0.95).contains(&((hi.1 - lo.1) / height)))
                {
                    continue;
                }
                let (Some(slope1), Some(slope2)) = (side(lo, left), side(hi, a)) else {
                    continue;
                };
                candidates.push((
                    (lo.0, c.1, c.0, d.1),
                    vec![
                        lower, upper, divider, lid, outer, bottom, top, neck, slope1, slope2,
                    ],
                ));
            }
        }
    }
    unique(candidates.into_iter())
}

pub(crate) fn append(
    doc: &Document,
    rec: &mut SheetRecognition,
    tag: &str,
    catalog: &ClassMapSpec,
) -> Result<(), String> {
    if !matches!(parse_equipment_tag(tag), Some(("PR", _)))
        || tag.trim() != tag
        || rec.symbols.iter().any(|s| s.tag.as_deref() == Some(tag))
    {
        return Err("收球筒审定位号无效或已存在。".into());
    }
    let variant = unique(catalog.variants.iter().filter(|v| {
        v.class == "PIDProcessVessel"
            && v.symbol_paths
                .iter()
                .any(|p| p.replace('/', "\\").eq_ignore_ascii_case(SYMBOL))
            && v.codelist_values
                .get("IPBSItem.ConstructionStatus")
                .is_some_and(|s| s == "@NewConstruction")
    }))
    .ok_or("无法唯一确定已审定的新建收球筒类型。")?;
    let mut tags = Vec::new();
    let mut descriptions = Vec::new();
    let mut lines = Vec::new();
    for e in doc.model_space_entities() {
        let common = e.common();
        if common.layer.eq_ignore_ascii_case("Defpoints")
            || common.invisible
            || doc
                .layers
                .get(&common.layer)
                .is_some_and(|l| !l.is_visible() || !l.is_plottable)
        {
            continue;
        }
        let h = common.handle.value();
        match e {
            EntityType::Text(t) if t.rotation.sin().abs() < 0.02 => {
                let s = t
                    .value
                    .trim()
                    .trim_start_matches("%%U")
                    .trim_start_matches("%%u")
                    .trim();
                let at = (t.insertion_point.x, t.insertion_point.y);
                if s == tag {
                    tags.push((at, h, common.layer.clone(), t.height.abs()));
                }
                if s.ends_with("收球筒") {
                    descriptions.push(at);
                }
            }
            EntityType::Line(l) if l.start.z.abs() < 1e-6 && l.end.z.abs() < 1e-6 => {
                let mut a = (l.start.x, l.start.y);
                let mut b = (l.end.x, l.end.y);
                let reversed = if (a.0 - b.0).abs() < 1e-6 * rec.units_per_mm {
                    a.1 > b.1
                } else {
                    a.0 > b.0
                };
                if reversed {
                    std::mem::swap(&mut a, &mut b);
                }
                lines.push((a, b, h));
            }
            _ => {}
        }
    }
    if tags.len() != 2 {
        return Err("需要设备表和图面各一处收球筒位号。".into());
    }
    let table = unique(tags.iter().filter(|(p, _, _, size)| {
        descriptions
            .iter()
            .filter(|q| {
                (p.0 - q.0).abs() <= 4.0 * size && (0.6 * size..=3.0 * size).contains(&(p.1 - q.1))
            })
            .count()
            == 1
    }))
    .ok_or("设备表中无法唯一对应收球筒说明。")?;
    let (pt, h, layer, _) = tags
        .iter()
        .find(|t| t.1 != table.1)
        .ok_or("缺少图面位号。")?;
    let (bbox, members) =
        outline(&lines, *pt, rec.units_per_mm).ok_or("无法唯一核实收球筒轮廓。")?;
    if rec
        .symbols
        .iter()
        .any(|s| s.member_handles.iter().any(|v| members.contains(v)))
        || rec
            .pipe_segments
            .iter()
            .any(|s| s.entity_handle.is_some_and(|v| members.contains(&v)))
    {
        return Err("收球筒轮廓已被其他对象占用。".into());
    }
    let mut equipment_ports = Vec::new();
    let evidence = review::inspect(doc, &members).ok_or("无法复核收球筒上下壁。")?;
    for neck in &evidence.candidates {
        let Some(_) = neck.outward_handle else {
            continue;
        };
        let [inner, outer] = neck.flange_handles;
        let Some(&(a, b, _)) = lines.iter().find(|l| l.2 == inner) else {
            continue;
        };
        let width = b.0 - a.0;
        let length = (a.1 - neck.root.1).abs();
        let gap = (neck.pipe_side.1 - a.1).abs();
        if !(1.5..=6.).contains(&(width / rec.units_per_mm))
            || !(2.0..=12.).contains(&(length / rec.units_per_mm))
            || !(0.12..=0.5).contains(&(gap / width))
            || length < width * 2. / 3.
        {
            continue;
        }
        let candidate = ConvertedSymbol {
            sppid_class: "PIDNozzle".into(),
            variant_id: Some("PIDNozzle#01".into()),
            symbol_path: Some(NOZZLE.into()),
            source_block: "flanged-neck".into(),
            layer: "nozzle".into(),
            at: (neck.root.0, (a.1 + neck.pipe_side.1) * 0.5),
            bbox: (
                a.0,
                a.1.min(neck.pipe_side.1),
                b.0,
                a.1.max(neck.pipe_side.1),
            ),
            ports: vec![neck.pipe_side],
            tag: None,
            description: None,
            to_from_text: None,
            lines: vec![],
            nominal_diameter: None,
            entity_handle: Some(inner),
            member_handles: vec![inner],
            tag_handles: vec![],
            confidence: 0.96,
            tier: ConfidenceTier::High,
            known: true,
        };
        let reserved = [inner, outer, neck.neck_handle];
        if rec
            .symbols
            .iter()
            .any(|other| other.member_handles.iter().any(|h| reserved.contains(h)))
            || rec
                .pipe_segments
                .iter()
                .any(|v| v.entity_handle.is_some_and(|h| reserved.contains(&h)))
        {
            continue;
        }
        let Some(entry) = unique(catalog.variants.iter().filter(|v| {
            v.variant_id == "PIDNozzle#01"
                && v.class == "PIDNozzle"
                && v.symbol_paths
                    .iter()
                    .any(|s| Some(s.as_str()) == candidate.symbol_path.as_deref())
        })) else {
            return Err("无法唯一确定法兰管口符号。".into());
        };
        if !entry
            .codelist_values
            .get("IPBSItem.ConstructionStatus")
            .is_some_and(|v| v == "@NewConstruction")
        {
            return Err("法兰管口的建设状态与设备不符。".into());
        }
        equipment_ports.push((
            candidate.at.0,
            if candidate.ports[0].1 > candidate.at.1 {
                bbox.3
            } else {
                bbox.1
            },
        ));
        rec.symbols.push(candidate);
        rec.confidence_summary.high += 1;
    }
    rec.symbols.push(ConvertedSymbol {
        sppid_class: variant.class.clone(),
        variant_id: Some(variant.variant_id.clone()),
        symbol_path: Some(SYMBOL.into()),
        source_block: SOURCE.into(),
        layer: layer.clone(),
        at: ((bbox.0 + bbox.2) * 0.5, (bbox.1 + bbox.3) * 0.5),
        bbox,
        ports: equipment_ports,
        tag: Some(tag.into()),
        description: None,
        to_from_text: None,
        lines: Vec::new(),
        nominal_diameter: None,
        entity_handle: members.first().copied(),
        member_handles: members,
        tag_handles: vec![*h],
        confidence: 1.0,
        tier: ConfidenceTier::High,
        known: true,
    });
    rec.confidence_summary.high += 1;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod placement {
    use super::*;
    use crate::io::pid_convert::sheet_layout::{SheetLayout, SymbolPose};
    use crate::io::pid_write::AddedLineSpec;
    use pid_parse::symbol_library::{read_symbol_geometry, SymbolPrimitive};
    use std::path::Path;

    type Wall = (f64, f64, f64);
    type PlacedFace = ((f64, f64, f64, f64), f64, Point);
    // A regular flanged nozzle carries its own short stem. Retain the
    // outer mating face from CAD, including its actual gap and line weight.
    pub(crate) fn fit_nozzle(
        library: &Path,
        bbox: (f64, f64, f64, f64),
        port: Point,
        layout: &SheetLayout,
        pose: &mut SymbolPose,
    ) -> Result<(), String> {
        let body = read_symbol_geometry(&library.join(super::NOZZLE.replace('\\', "/")))
            .map_err(|_| "缺少可读的法兰管口本体。")?;
        let mut face = None;
        let mut stem = None;
        for p in body.displayed_primitives() {
            match &p.primitive {
                SymbolPrimitive::Line { start: a, end: b }
                    if (a.0 - b.0).abs() < 1e-8 && (a.1 + b.1).abs() < 1e-8 && face.is_none() =>
                {
                    face = Some((a.0, (a.1 - b.1).abs()));
                }
                SymbolPrimitive::Line { start: a, end: b }
                    if a.1.abs() < 1e-8 && b.1.abs() < 1e-8 && stem.is_none() =>
                {
                    stem = Some((a.0.min(b.0), a.0.max(b.0)));
                }
                _ => return Err("管口本体并非单法兰直颈。".into()),
            }
        }
        let (Some((x, w)), Some((from, to))) = (face, stem) else {
            return Err("管口缺少法兰或直颈。".into());
        };
        if !(w > 0. && x > 0. && (x - to).abs() < 1e-8 && from.abs() < 1e-8) {
            return Err("管口法兰不在直颈端部。".into());
        }
        let (l, b, r, t) = bbox;
        let sign = if port.1 > (t + b) * 0.5 { 1. } else { -1. };
        let (cx, y) = layout.map(((l + r) * 0.5, if sign > 0. { b } else { t }));
        let width = (r - l) * layout.mm_per_unit();
        pose.scale = width / (w * 1000.);
        pose.mirrored = false;
        pose.rotation_rad = sign * std::f64::consts::FRAC_PI_2;
        pose.insertion_mm = (cx, y - sign * width * x / w);
        if !(pose.scale.is_finite() && pose.scale > 0. && pose.insertion_mm.1.is_finite()) {
            return Err("管口几何无效。".into());
        }
        Ok(())
    }
    pub(crate) struct Barrel {
        source: [Wall; 2],
        target: [Wall; 2],
    }
    fn wall(a: Point, b: Point) -> Wall {
        (a.0.min(b.0), a.0.max(b.0), (a.1 + b.1) * 0.5)
    }
    pub(crate) fn fit(
        doc: &Document,
        sym: &ConvertedSymbol,
        library: &Path,
        layout: &SheetLayout,
        pose: &mut SymbolPose,
    ) -> Result<Barrel, String> {
        // outline() records the lower and upper edges first.
        let original = |i: usize| {
            let h = sym.member_handles.get(i)?;
            let EntityType::Line(l) = doc.get_entity(document::Handle::new(*h))? else {
                return None;
            };
            Some(wall(
                layout.map((l.start.x, l.start.y)),
                layout.map((l.end.x, l.end.y)),
            ))
        };
        let source = [
            original(0).ok_or("缺少筒体下缘。")?,
            original(1).ok_or("缺少筒体上缘。")?,
        ];
        let body = read_symbol_geometry(&library.join(SYMBOL.replace('\\', "/")))
            .map_err(|_| "缺少可读的收球筒符号本体。")?;
        if pose.rotation_rad.abs() > 1e-6 || !pose.scale.is_finite() || pose.scale <= 0. {
            return Err("收球筒符号方向或比例无效。".into());
        }
        let centre = layout.map(sym.at);
        pose.mirrored = true;
        pose.insertion_mm.0 = 2.0 * centre.0 - pose.insertion_mm.0;
        let project = |p: Point| {
            (
                pose.insertion_mm.0 - p.0 * 1000. * pose.scale,
                pose.insertion_mm.1 + p.1 * 1000. * pose.scale,
            )
        };
        let mut walls = Vec::new();
        for primitive in body.displayed_primitives() {
            if let SymbolPrimitive::Line { start, end } = &primitive.primitive {
                let (a, b) = (project(*start), project(*end));
                let (lo, hi, y) = wall(a, b);
                if (a.1 - b.1).abs() < 1e-5 && lo < centre.0 && hi > centre.0 {
                    walls.push((lo, hi, y));
                }
            }
        }
        walls.sort_by(|a, b| a.2.total_cmp(&b.2));
        let [lower, upper] = walls.as_slice() else {
            return Err("原生收球筒上下壁不唯一。".into());
        };
        if !(lower.2 < centre.1 && centre.1 < upper.2)
            || (lower.0 - upper.0).abs() > 0.01
            || (lower.1 - upper.1).abs() > 0.01
        {
            return Err("收球筒本体轮廓不匹配。".into());
        }
        Ok(Barrel {
            source,
            target: [*lower, *upper],
        })
    }

    impl Barrel {
        // Move only the wall end of a short perpendicular loose stroke with
        // a centred flange at its free end. This creates no model ports.
        fn adjusted(&self, p: Point, q: Point, flanges: &[Wall]) -> Option<f64> {
            let height = self.source[1].2 - self.source[0].2;
            let eps = height * 0.001;
            let length = (q.1 - p.1).abs();
            if (p.0 - q.0).abs() > eps || length > height || length < eps {
                return None;
            }
            let side = usize::from(q.1 > p.1);
            let (a, b, old) = self.source[side];
            let (c, d, new) = self.target[side];
            if (old - p.1).abs() > eps
                || p.0 <= a.max(c) + eps
                || p.0 >= b.min(d) - eps
                || (new - old).abs() > height * 0.25
                || (new - q.1) * (old - q.1) <= 0.
            {
                return None;
            }
            unique(flanges.iter().filter(|&&(x0, x1, y)| {
                (y - q.1).abs() < eps
                    && ((x0 + x1) * 0.5 - q.0).abs() < eps
                    && x1 - x0 > eps
                    && x1 - x0 < height
            }))
            .map(|_| new)
        }
        pub(crate) fn align(&self, lines: &mut [AddedLineSpec], placed_faces: &[PlacedFace]) {
            let mut flanges: Vec<_> = lines
                .iter()
                .filter(|l| (l.start_mm.1 - l.end_mm.1).abs() < 1e-5)
                .map(|l| wall(l.start_mm, l.end_mm))
                .collect();
            // A recognised flange is no longer a loose stroke. Its original
            // face still terminates the neck and must follow the barrel.
            flanges.extend(
                placed_faces
                    .iter()
                    .map(|&((left, low, right, high), port_y, _)| {
                        (
                            left,
                            right,
                            if (port_y - high).abs() < (port_y - low).abs() {
                                low
                            } else {
                                high
                            },
                        )
                    }),
            );
            let trim = |p: Point, q: Point| -> Point {
                let Some((_, _, tip)) =
                    unique(placed_faces.iter().filter(|&&((l, b, r, t), py, _)| {
                        let y = if py > (t + b) * 0.5 { b } else { t };
                        near(q, ((l + r) * 0.5, y), 0.001)
                    }))
                else {
                    return q;
                };
                if (tip.1 - p.1) * (q.1 - tip.1) > 0. {
                    *tip
                } else {
                    q
                }
            };
            for line in lines {
                if let Some(y) = self.adjusted(line.start_mm, line.end_mm, &flanges) {
                    line.start_mm.1 = y;
                    line.end_mm = trim(line.start_mm, line.end_mm);
                } else if let Some(y) = self.adjusted(line.end_mm, line.start_mm, &flanges) {
                    line.end_mm.1 = y;
                    line.start_mm = trim(line.end_mm, line.start_mm);
                }
            }
        }
    }
    #[test]
    fn only_outward_necks_with_a_centred_flange_follow_the_native_barrel() {
        let barrel = Barrel {
            source: [(2., 42., 10.), (2., 42., 20.)],
            target: [(4., 40., 9.), (4., 40., 21.)],
        };
        let flanges = [(8., 12., 25.), (18., 22., 5.)];
        assert_eq!(barrel.adjusted((10., 20.), (10., 25.), &flanges), Some(21.));
        assert_eq!(barrel.adjusted((20., 10.), (20., 5.), &flanges), Some(9.));
        for (p, q) in [
            ((10., 19.), (10., 25.)),
            ((3., 20.), (3., 25.)),
            ((12., 20.), (10., 25.)),
            ((10., 10.), (10., 25.)),
            ((15., 20.), (15., 25.)),
        ] {
            assert_eq!(barrel.adjusted(p, q, &flanges), None);
        }
        assert_eq!(barrel.adjusted((10., 20.), (10., 25.), &[]), None);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::pid_publish::default_class_map;
    use document::entities::{Line, Text};
    use document::types::Vector3;

    fn sample(count: usize, text: &str) -> Document {
        let mut doc = Document::new();
        for (x, y, s) in [
            (12., 80., "%%UPR-100"),
            (11., 75., text),
            (28., 15., "PR-100"),
        ] {
            doc.add_entity(EntityType::Text(
                Text::with_value(s, Vector3::new(x, y, 0.)).with_height(3.),
            ))
            .unwrap();
        }
        for &(a, b, c, d) in [
            (20., 10., 60., 10.),
            (20., 20., 60., 20.),
            (20., 20., 20., 10.),
            (60., 9., 60., 21.),
            (61., 21., 61., 9.),
            (60., 9., 61., 9.),
            (60., 21., 61., 21.),
            (10., 12., 10., 18.),
            (10., 12., 20., 10.),
            (20., 20., 10., 18.),
        ]
        .iter()
        .take(count)
        {
            doc.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(a, b, 0.),
                Vector3::new(c, d, 0.),
            )))
            .unwrap();
        }
        doc
    }
    #[test]
    fn only_a_verified_outward_pair_can_own_a_native_nozzle() {
        let mut d = sample(10, "生产收球筒");
        let check = |doc: &Document| {
            let mut rec = SheetRecognition {
                units_per_mm: 1.,
                ..Default::default()
            };
            append(doc, &mut rec, "PR-100", default_class_map()).unwrap();
            rec.symbols
        };
        for (idx, (a, b, c, f)) in [
            (34., 20., 34., 24.),
            (32.5, 24., 35.5, 24.),
            (32.5, 25., 35.5, 25.),
            (34., 25., 34., 31.),
            (34., 25., 34., 29.),
        ]
        .into_iter()
        .enumerate()
        {
            d.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(a, b, 0.),
                Vector3::new(c, f, 0.),
            )))
            .unwrap();
            let found = check(&d);
            if idx == 3 {
                assert_eq!(found.len(), 2);
                assert_eq!(found[0].ports, [(34., 25.)]);
                assert_eq!(found[0].symbol_path.as_deref(), Some(NOZZLE));
                assert_eq!(found[0].member_handles.len(), 1);
            } else {
                assert_eq!(found.len(), 1);
            }
        }
    }

    #[test]
    fn reviewed_receiver_needs_matching_table_body_and_status() {
        let doc = sample(10, "生产收球筒");
        let mut rec = SheetRecognition {
            units_per_mm: 1.,
            ..Default::default()
        };
        let map = default_class_map();
        for (d, t) in [
            (sample(9, "收球筒"), "PR-100"),
            (sample(10, "发球筒"), "PR-100"),
            (sample(10, "收球筒"), "PR-999"),
        ] {
            assert!(append(&d, &mut rec, t, map).is_err());
            assert!(rec.symbols.is_empty());
        }
        let mut altered = map.clone();
        altered
            .variants
            .retain(|v| v.variant_id != "PIDProcessVessel#04");
        assert!(append(&doc, &mut rec, "PR-100", &altered).is_err());
        let mut duplicate = map.clone();
        let repeated = map
            .variants
            .iter()
            .find(|v| v.variant_id == "PIDProcessVessel#04")
            .unwrap()
            .clone();
        duplicate.variants.push(repeated);
        assert!(append(&doc, &mut rec, "PR-100", &duplicate).is_err());
        let mut ambiguous = sample(10, "收球筒");
        ambiguous
            .add_entity(EntityType::Text(
                Text::with_value("PR-100", Vector3::new(26., 14., 0.)).with_height(3.),
            ))
            .unwrap();
        assert!(append(&ambiguous, &mut rec, "PR-100", map).is_err());
        assert!(rec.symbols.is_empty());
        append(&doc, &mut rec, "PR-100", map).unwrap();
        assert_eq!(rec.symbols[0].member_handles.len(), 10);
        assert!(rec.symbols[0].ports.is_empty());
        assert_eq!(
            rec.symbols[0].variant_id.as_deref(),
            Some("PIDProcessVessel#04")
        );
        assert!(append(&doc, &mut rec, "PR-100", map).is_err());
    }
}
