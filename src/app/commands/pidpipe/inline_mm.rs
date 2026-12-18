//! Fixed, opt-in equal-ended variants on a straight horizontal or vertical run.
//! Never infer nominal diameter from geometry, or flow from segment direction.
use super::*;
use crate::pid::symbols::{InlineMm, PortDir, PortKind, SymbolLibrary};
use crate::pid::topology::PipeSegmentRecord;
use document::{types::Vector3, Document, EntityType};

const EPS: f64 = 1e-8;
const DN: &str = "公称直径";
type Pt = [f64; 2];
pub(super) struct Plan {
    pub first: Pt,
    pub second: Pt,
    pub names: [String; 2],
    pub props: String,
    pub block: Vec<EntityType>,
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPS
}

fn xy(v: &Vector3, p: Pt) -> bool {
    near(v.x, p[0]) && near(v.y, p[1]) && near(v.z, 0.)
}

fn reciprocal(
    doc: &Document,
    table: &TopologyTable,
    seg: &PipeSegmentRecord,
    end: &SegmentEnd,
) -> bool {
    let Some(peer) = &end.peer else { return true };
    let Some((h, port)) = peer.split_once(':') else {
        return false;
    };
    let mut matches = table.fittings.iter().filter(|f| f.handle == h);
    let Some(fit) = matches.next() else {
        return false;
    };
    let Some(handle) = parse_handle(h) else {
        return false;
    };
    let Some(EntityType::Insert(insert)) = doc.get_entity(handle) else {
        return false;
    };
    let Some(meta) = PidAuthor::load(doc, handle) else {
        return false;
    };
    let names: Vec<_> = meta.ports.split(',').collect();
    let points = crate::pid::symbols::placed_ports(doc, insert);
    let Some(index) = names.iter().position(|name| *name == port) else {
        return false;
    };
    if names.len() != points.len()
        || names.iter().filter(|name| **name == port).count() != 1
        || !near(end.point[0], points[index].0)
        || !near(end.point[1], points[index].1)
        || meta.topology != ROLE_FITTING
        || !table
            .pipe_runs
            .iter()
            .any(|r| r.tag == seg.run_tag && r.handle == meta.owner)
    {
        return false;
    }
    matches.next().is_none()
        && fit.run_tag == seg.run_tag
        && fit.ports.get(port).and_then(Option::as_ref) == Some(&seg.handle)
}

// Refuse stale or shadowing definitions. Only straight strokes and POINTs
// are compared here; unsupported pre-existing block geometry is not reused.
fn same_entity(a: &EntityType, b: &EntityType) -> bool {
    let same = |v: &Vector3, w: &Vector3| near(v.x, w.x) && near(v.y, w.y) && near(v.z, w.z);
    match (a, b) {
        (EntityType::Line(a), EntityType::Line(b)) => {
            same(&a.start, &b.start)
                && same(&a.end, &b.end)
                && a.common.color == b.common.color
                && a.common.line_weight == b.common.line_weight
                && a.common.linetype.eq_ignore_ascii_case(&b.common.linetype)
        }
        (EntityType::Point(a), EntityType::Point(b)) => same(&a.location, &b.location),
        _ => false,
    }
}

pub(super) fn plan(
    doc: &Document,
    lib: &SymbolLibrary,
    table: &TopologyTable,
    seg: &PipeSegmentRecord,
    sym: &super::super::pidpalette::ResolvedSymbol,
    spec: &InlineMm,
    point: DVec3,
) -> Result<Plan, &'static str> {
    if doc.header.insertion_units != 4 {
        return Err("INLINE_MM_REQUIRED");
    }
    if !point.is_finite() || point.z != 0. {
        return Err("INLINE_HOST");
    }
    let def = lib.symbol(&spec.block).ok_or("INLINE_SYMBOL")?;
    if sym.block != spec.block
        || sym.author_type != TYPE_VALVE
        || sym.type_code != TYPE_VALVE
        || lib.types_of(&spec.block).len() != 1
        || sym.scale != 1.
        || !spec.supported()
        || !spec.span_mm.is_finite()
        || spec.span_mm <= EPS
        || spec.nominal.trim().is_empty()
        || spec.nominal.trim() != spec.nominal
    {
        return Err("INLINE_PROFILE");
    }
    let [a, b] = def.ports.as_slice() else {
        return Err("INLINE_PORTS");
    };
    if [a, b].iter().any(|p| {
        p.port_type != PortKind::Equal
            || !matches!(p.direction, PortDir::Bidir | PortDir::Unknown)
            || p.name.trim().is_empty()
            || p.name.trim() != p.name
            || p.name.chars().any(char::is_control)
            || p.name.contains([':', ','])
            || !p.at[0].is_finite()
            || p.at[1] != 0.
    }) || a.name.eq_ignore_ascii_case(&b.name)
        || a.at[0].signum() == b.at[0].signum()
        || a.at[0].abs() < EPS
        || b.at[0].abs() < EPS
        || !near((a.at[0] - b.at[0]).abs(), spec.span_mm)
    {
        return Err("INLINE_PORTS");
    }

    // Conservative first pilot: compare only geometry we can re-validate
    // when a block with the same name is already in the drawing.
    if !def.geometry.iter().all(|stroke| match stroke {
        crate::pid::symbols::Geometry::Line { from, to } => {
            from.iter().chain(to.iter()).all(|v| v.is_finite())
                && ((from[0] - to[0]).abs() > EPS || (from[1] - to[1]).abs() > EPS)
        }
        _ => false,
    }) {
        return Err("INLINE_STROKES");
    }
    let block = spec.block_entities(def);
    if let Some(record) = doc.block_records.get(&sym.block) {
        let mut existing = doc.entities_in_block(&sym.block);
        if record.base_point != Vector3::ZERO
            || block.iter().any(|expected| {
                !existing
                    .next()
                    .is_some_and(|got| same_entity(got, expected))
            })
            || existing.next().is_some()
        {
            return Err("INLINE_STALE_BLOCK");
        }
    }

    let mut same_handle = table
        .pipe_segments
        .iter()
        .filter(|s| s.handle == seg.handle);
    let seg = same_handle.next().ok_or("INLINE_HOST")?;
    if same_handle.next().is_some() {
        return Err("INLINE_HOST");
    }
    // Work in host coordinates, preserving the definition's order for POINTs.
    let axis = usize::from(spec.angle_deg == 270);
    let project = |p: Pt| [p[axis], p[1 - axis]];
    let [x0, y0] = project(seg.start.point);
    let [x1, y1] = project(seg.end.point);
    if ![x0, y0, x1, y1].into_iter().all(f64::is_finite)
        || y0 != y1
        || project([point.x, point.y])[1] != y0
        || !reciprocal(doc, table, seg, &seg.start)
        || !reciprocal(doc, table, seg, &seg.end)
    {
        return Err("INLINE_AXIS");
    }
    if point_is_endpoint(seg, point) {
        return Err("INLINE_TOO_CLOSE");
    }
    // Quarter turns must stay exactly on axis, even on the origin. Otherwise
    // a tiny sine/cosine residue makes a later split fail the axis check.
    let ports = [a, b].map(|port| {
        let offset = if spec.angle_deg == 0 {
            port.at[0]
        } else {
            -port.at[0]
        };
        let mut at = [point.x, point.y];
        at[axis] += offset;
        at
    });
    let x = ports.map(|port| port[axis]);
    let (lo, hi) = (x[0].min(x[1]), x[0].max(x[1]));
    if !near(hi - lo, spec.span_mm) || lo <= x0.min(x1) + EPS || hi >= x0.max(x1) - EPS {
        return Err("INLINE_TOO_CLOSE");
    }

    // A second segment meeting the full port interval is ambiguous, even
    // when its crossing is not exactly under the cursor.
    for other in &table.pipe_segments {
        if std::ptr::eq(seg, other) {
            continue;
        }
        let [u, v] = project(other.start.point);
        let [w, z] = project(other.end.point);
        if ![u, v, w, z].into_iter().all(f64::is_finite) {
            return Err("INLINE_HOST");
        }
        if v.min(z) > y0 + EPS || v.max(z) < y0 - EPS || u.min(w) > hi + EPS || u.max(w) < lo - EPS
        {
            continue;
        }
        if near(v, z) {
            return Err("INLINE_AMBIGUOUS");
        }
        let cross = u + (w - u) * (y0 - v) / (z - v);
        if !cross.is_finite() || (cross >= lo - EPS && cross <= hi + EPS) {
            return Err("INLINE_AMBIGUOUS");
        }
    }
    let handle = parse_handle(&seg.handle).ok_or("INLINE_HOST")?;
    let Some(EntityType::Line(line)) = doc.get_entity(handle) else {
        return Err("INLINE_HOST");
    };
    if !xy(&line.start, seg.start.point) || !xy(&line.end, seg.end.point) {
        return Err("INLINE_GEOMETRY");
    }
    let mut runs = table.pipe_runs.iter().filter(|r| r.tag == seg.run_tag);
    let run = runs.next().ok_or("INLINE_HOST")?;
    let run_meta = PidAuthor::load(doc, parse_handle(&run.handle).ok_or("INLINE_HOST")?)
        .ok_or("INLINE_HOST")?;
    let seg_meta = PidAuthor::load(doc, handle).ok_or("INLINE_HOST")?;
    let mut lines = table
        .pipe_lines
        .iter()
        .filter(|line| line.tag == run.line_tag);
    let owner = lines.next().ok_or("INLINE_HOST")?;
    let owner_meta = PidAuthor::load(doc, parse_handle(&owner.handle).ok_or("INLINE_HOST")?)
        .ok_or("INLINE_HOST")?;
    if lines.next().is_some()
        || owner.runs.iter().filter(|r| **r == run.tag).count() != 1
        || owner_meta.type_code != TYPE_PIPE_LINE
        || owner_meta.topology != ROLE_PIPE_LINE
        || owner_meta.tag != owner.tag
        || run_meta.owner != owner.handle
        || runs.next().is_some()
        || run.segments.iter().filter(|h| **h == seg.handle).count() != 1
        || run_meta.tag != run.tag
        || run_meta.type_code != TYPE_PIPE_RUN
        || run_meta.topology != ROLE_PIPE_RUN
        || table
            .pipe_runs
            .iter()
            .any(|other| other.handle != run.handle && other.segments.contains(&seg.handle))
        || table
            .pipe_lines
            .iter()
            .any(|other| other.handle != owner.handle && other.runs.contains(&run.tag))
        || seg_meta.owner != run.handle
        || seg_meta.type_code != TYPE_PIPE_SEGMENT
        || seg_meta.topology != ROLE_PIPE_SEGMENT
    {
        return Err("INLINE_HOST");
    }
    // A drawing may have been edited elsewhere without the opt-in catalog.
    // Never accept the next split on a run with a stale registered valve.
    for fit in table.fittings.iter().filter(|f| f.run_tag == run.tag) {
        let h = parse_handle(&fit.handle).ok_or("INLINE_HOST")?;
        if let Some(EntityType::Insert(ins)) = doc.get_entity(h) {
            if let Some(peer) = lib.inline_mm(&ins.block_name) {
                let meta = PidAuthor::load(doc, h).ok_or("INLINE_HOST")?;
                if !peer.supported()
                    || !near(ins.rotation.cos(), peer.rotation().cos())
                    || !near(ins.rotation.sin(), peer.rotation().sin())
                    || !near(ins.x_scale(), 1.)
                    || !near(ins.y_scale(), 1.)
                    || meta.ports != lib.symbol_ports(&peer.block).join(",")
                    || fit.ports.len() != 2
                {
                    return Err("INLINE_HOST");
                }
                let mut seen = std::collections::HashSet::new();
                for (name, handle) in &fit.ports {
                    let handle = handle.as_deref().ok_or("INLINE_HOST")?;
                    if !seen.insert(handle)
                        || run.segments.iter().filter(|s| *s == handle).count() != 1
                    {
                        return Err("INLINE_HOST");
                    }
                    let mut segments = table.pipe_segments.iter().filter(|s| s.handle == handle);
                    let host = segments.next().ok_or("INLINE_HOST")?;
                    let id = parse_handle(handle).ok_or("INLINE_HOST")?;
                    let Some(EntityType::Line(line)) = doc.get_entity(id) else {
                        return Err("INLINE_HOST");
                    };
                    let author = PidAuthor::load(doc, id).ok_or("INLINE_HOST")?;
                    let endpoint = format!("{}:{name}", fit.handle);
                    let mut ends = [&host.start, &host.end]
                        .into_iter()
                        .filter(|end| end.peer.as_deref() == Some(endpoint.as_str()));
                    let end = ends.next().ok_or("INLINE_HOST")?;
                    if segments.next().is_some()
                        || ends.next().is_some()
                        || host.run_tag != run.tag
                        || author.owner != run.handle
                        || author.topology != ROLE_PIPE_SEGMENT
                        || !xy(&line.start, host.start.point)
                        || !xy(&line.end, host.end.point)
                        || !reciprocal(doc, table, host, end)
                    {
                        return Err("INLINE_HOST");
                    }
                    if crate::pid::propagate::split_props(&author.props).0.get(DN)
                        != Some(&peer.nominal)
                    {
                        return Err("INLINE_DIAMETER");
                    }
                }
                if peer.nominal != spec.nominal
                    || meta.owner != run.handle
                    || crate::pid::propagate::split_props(&meta.props).0.get(DN)
                        != Some(&spec.nominal)
                {
                    return Err("INLINE_DIAMETER");
                }
            }
        }
    }
    if run.props.get(DN) != Some(&spec.nominal)
        || [&run_meta, &seg_meta].iter().any(|meta| {
            crate::pid::propagate::split_props(&meta.props).0.get(DN) != Some(&spec.nominal)
        })
    {
        return Err("INLINE_DIAMETER");
    }
    let (first, second) = if (x[0] < x[1]) == (x0 < x1) {
        (0, 1)
    } else {
        (1, 0)
    };
    let props = json!({"公称直径":spec.nominal}).to_string();
    Ok(Plan {
        first: ports[first],
        second: ports[second],
        names: [
            def.ports[first].name.clone(),
            def.ports[second].name.clone(),
        ],
        props,
        block,
    })
}

// Shared property editor: only the exact, active library's own fittings
// constrain edits. A line edit cannot propagate into a manually overridden run.
pub(in crate::app::commands) fn diameter_conflict(
    doc: &Document,
    lib: &SymbolLibrary,
    changed: &[(document::Handle, PidAuthor)],
    value: &str,
) -> bool {
    if !lib.has_inline_mm() {
        return false;
    }
    let table = TopologyTable::load(doc);
    for fit in &table.fittings {
        let Some(h) = parse_handle(&fit.handle) else {
            continue;
        };
        let Some(EntityType::Insert(insert)) = doc.get_entity(h) else {
            continue;
        };
        let Some(spec) = lib.inline_mm(&insert.block_name) else {
            continue;
        };
        if value == spec.nominal {
            continue;
        }
        if changed.iter().any(|(handle, _)| *handle == h) {
            return true;
        }
        for run in table.pipe_runs.iter().filter(|r| r.tag == fit.run_tag) {
            if changed.iter().any(|(handle, meta)| {
                let id = handle_text(*handle);
                id == run.handle
                    || run.segments.contains(&id)
                    || (meta.type_code == TYPE_PIPE_LINE
                        && meta.tag == run.line_tag
                        && !run.overrides.iter().any(|k| k == DN))
            }) {
                return true;
            }
        }
    }
    false
}
