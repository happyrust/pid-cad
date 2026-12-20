//! E01 drawing aids. An intersection mark is never a fitting or a route edge.
use super::{flow, AppMessage, ColorToken, OpenCADStudio, PidAuthor, TopologyTable};
use crate::pid::topology::{parse_handle, TYPE_VALVE};
use crate::snap::{SnapResult, SnapType};
use glam::{DVec3, Vec2};
use iced::{mouse, widget::canvas, Element, Fill, Point, Rectangle};

fn point(v: Vec2) -> Point {
    Point::new(v.x, v.y)
}

fn projected(scene: &crate::scene::Scene, p: DVec3, bounds: Rectangle) -> Option<Vec2> {
    let v = scene.camera.borrow().project(p, bounds)?;
    v.is_finite().then_some(v)
}

#[derive(Debug, Clone, Copy)]
struct Span<'a> {
    line: &'a str,
    a: Vec2,
    b: Vec2,
}

#[derive(Debug, Clone, Copy)]
struct Crossing {
    center: Vec2,
    over: Vec2,
    under: Vec2,
    radius: f32,
}

fn intersection(first: Span<'_>, second: Span<'_>) -> Option<Crossing> {
    if first.line == second.line {
        return None;
    }
    let r = first.b - first.a;
    let s = second.b - second.a;
    let det = r.perp_dot(s);
    if det.abs() < 1e-6 {
        return None;
    }
    let d = second.a - first.a;
    let t = d.perp_dot(s) / det;
    let u = d.perp_dot(r) / det;
    // Endpoints and tees must stay visible, even when zoomed out.
    let radius = 6.0_f32
        .min(r.length() * t.min(1. - t) * 0.8)
        .min(s.length() * u.min(1. - u) * 0.8);
    if !(0.0..1.0).contains(&t) || !(0.0..1.0).contains(&u) || radius < 2. {
        return None;
    }
    let (mut over, under) = if r.x.abs() / r.length() >= s.x.abs() / s.length() {
        (r.normalize(), s.normalize())
    } else {
        (s.normalize(), r.normalize())
    };
    if over.x < 0. {
        over = -over;
    }
    Some(Crossing {
        center: first.a + t * r,
        over,
        under,
        radius,
    })
}

fn crossings(
    scene: &crate::scene::Scene,
    table: &TopologyTable,
    bounds: Rectangle,
) -> Vec<Crossing> {
    let owners: std::collections::BTreeMap<_, _> = table
        .pipe_runs
        .iter()
        .map(|r| (r.tag.as_str(), r.line_tag.as_str()))
        .collect();
    let mut spans: Vec<_> = table
        .pipe_segments
        .iter()
        .filter_map(|seg| {
            let line = *owners.get(seg.run_tag.as_str())?;
            let entity = scene.document.get_entity(parse_handle(&seg.handle)?)?;
            let document::EntityType::Line(l) = entity else {
                return None;
            };
            if !scene.entity_pickable(l.common.handle)
                || line.is_empty()
                || l.start.z != 0.
                || l.end.z != 0.
            {
                return None;
            }
            let a = projected(scene, DVec3::new(l.start.x, l.start.y, 0.), bounds)?;
            let b = projected(scene, DVec3::new(l.end.x, l.end.y, 0.), bounds)?;
            (a.x.max(b.x) >= 0.
                && a.x.min(b.x) <= bounds.width
                && a.y.max(b.y) >= 0.
                && a.y.min(b.y) <= bounds.height)
                .then_some(Span { line, a, b })
        })
        .collect();
    spans.sort_unstable_by(|u, v| u.a.x.min(u.b.x).total_cmp(&v.a.x.min(v.b.x)));
    let mut marks = Vec::new();
    for (i, a) in spans.iter().enumerate() {
        for b in &spans[i + 1..] {
            if b.a.x.min(b.b.x) > a.a.x.max(a.b.x) {
                break;
            }
            if a.a.y.max(a.b.y) < b.a.y.min(b.b.y) || b.a.y.max(b.b.y) < a.a.y.min(a.b.y) {
                continue;
            }
            if let Some(mark) = intersection(*a, *b) {
                if bounds.contains(point(mark.center)) {
                    marks.push(mark)
                }
            }
        }
    }
    marks
}

struct Marks {
    crossings: Vec<Crossing>,
    snap: Option<Point>,
    ink: iced::Color,
    background: iced::Color,
    success: iced::Color,
}

impl canvas::Program<AppMessage> for Marks {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let ink = canvas::Stroke::default()
            .with_color(self.ink)
            .with_width(1.3);
        let erase = canvas::Stroke::default()
            .with_color(self.background)
            .with_width(3.5);
        for mark in &self.crossings {
            let Crossing {
                center,
                over,
                under,
                radius,
            } = *mark;
            let a = center - over * radius;
            let b = center + over * radius;
            let rise = Vec2::new(over.y, -over.x) * radius * 1.25;
            let arc = canvas::Path::new(|path| {
                path.move_to(point(a));
                path.bezier_curve_to(point(a + rise), point(b + rise), point(b));
            });
            frame.stroke(&canvas::Path::line(point(a), point(b)), erase);
            frame.stroke(
                &canvas::Path::line(
                    point(center - under * radius),
                    point(center + under * radius),
                ),
                ink,
            );
            frame.stroke(&arc, erase);
            frame.stroke(&arc, ink);
        }
        if let Some(p) = self.snap {
            frame.fill(&canvas::Path::circle(p, 4.5), self.success);
            frame.stroke(
                &canvas::Path::circle(p, 6.),
                canvas::Stroke::default()
                    .with_color(self.success)
                    .with_width(1.5),
            );
        }
        vec![frame.into_geometry()]
    }
}

pub(in crate::app::pid_shell) fn overlay(app: &OpenCADStudio) -> Option<Element<'_, AppMessage>> {
    let i = app.active_tab;
    if !flow::standard(app, i) {
        return None;
    }
    let tab = &app.tabs[i];
    if tab.scene.current_layout != "Model" {
        return None;
    }
    let (w, h) = tab.scene.selection.borrow().view.vp_size;
    if w <= 0. || h <= 0. {
        return None;
    }
    let rect = Rectangle::with_size(iced::Size::new(w, h));
    let table = TopologyTable::load(&tab.scene.document);
    let crossings = crossings(&tab.scene, &table, rect);
    let snap = tab
        .snap_result
        .filter(|hit| {
            tab.active_cmd.as_ref().is_some_and(|c| {
                matches!(
                    c.name(),
                    "PIDPIPE" | "PIDFITTING" | "PIDINSERT" | "PIDCONNECTOR"
                )
            }) && matches!(
                hit.snap_type,
                SnapType::Node | SnapType::Nearest | SnapType::Endpoint
            ) && hit
                .source_handle()
                .is_some_and(|h| PidAuthor::load(&tab.scene.document, h).is_some())
        })
        .map(|hit| hit.screen);
    if crossings.is_empty() && snap.is_none() {
        return None;
    }
    let theme = app.pid_shell.theme;
    Some(
        canvas::Canvas::new(Marks {
            crossings,
            snap,
            ink: ColorToken::TextPrimary.color(theme),
            background: iced::Color::from(tab.scene.current_bg()),
            success: ColorToken::Success.color(theme),
        })
        .width(Fill)
        .height(Fill)
        .into(),
    )
}

fn world(xy: [f64; 2]) -> DVec3 {
    DVec3::new(xy[0], xy[1], 0.)
}

/// The cursor move and the button press use the same screen-space radius.
/// Typed points and automation coordinates never pass through this function.
pub(in crate::app) fn snap(
    app: &OpenCADStudio,
    i: usize,
    cursor: Point,
    bounds: Rectangle,
) -> Option<SnapResult> {
    let tab = &app.tabs[i];
    let command = tab.active_cmd.as_ref()?;
    if app.pid_shell.current() != Some(super::PidScreen::Editor)
        || !matches!(
            command.name(),
            "PIDPIPE" | "PIDINSERT" | "PIDFITTING" | "PIDCONNECTOR"
        )
        || !app.snapper.snap_enabled
        || app.snapper.pending_override().is_some()
        || !flow::standard(app, i)
        || tab.active_ucs.is_some()
        || tab.scene.current_layout != "Model"
    {
        return None;
    }
    let tool = command.tool_line()?;
    if tool == "PIDPIPE signal" {
        return None;
    }
    let is_valve = match command.name() {
        "PIDFITTING" => true,
        "PIDINSERT" if command.pid_author_type() == Some(TYPE_VALVE) => true,
        "PIDINSERT" => return None,
        _ => false,
    };
    let branch = tool == "PIDPIPE run" && command.resolved_anchor().is_none();
    let connector = command.name() == "PIDCONNECTOR";
    let scene = &tab.scene;
    let doc = &scene.document;
    let table = TopologyTable::load(doc);
    let cursor = Vec2::new(cursor.x, cursor.y);
    let occupied: Vec<_> = table
        .connectors
        .iter()
        .filter_map(|c| {
            let document::EntityType::Circle(m) = doc.get_entity(parse_handle(&c.handle)?)? else {
                return None;
            };
            Some(DVec3::new(m.center.x, m.center.y, 0.))
        })
        .collect();
    let mut best = None;
    let mut nearest = app.snapper.osnap_radius_px;
    let mut tie = false;
    let mut offer = |p: DVec3, h: document::Handle, kind: SnapType| {
        if occupied.iter().any(|q| q.distance_squared(p) <= 1e-12) {
            return;
        }
        let Some(at) = projected(scene, p, bounds) else {
            return;
        };
        let distance = at.distance(cursor);
        if distance > nearest + 1e-3 {
            return;
        }
        if best.is_some() && (distance - nearest).abs() <= 1e-3 {
            tie = true;
            return;
        }
        tie = false;
        nearest = distance;
        best = Some(SnapResult {
            world: p,
            screen: point(at),
            snap_type: kind,
            source: Some(crate::command::DimensionAssociationSource::inferred(h)),
            secondary_source: None,
            tangent_obj: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            model_point: None,
        })
    };
    if branch || is_valve || connector {
        let signal = tool.starts_with("PIDCONNECTOR signal");
        for entity in doc.model_space_entities() {
            let document::EntityType::Line(line) = entity else {
                continue;
            };
            let h = line.common.handle;
            if !scene.entity_pickable(h) || scene.is_layer_locked(h) {
                continue;
            }
            if signal {
                if PidAuthor::load(doc, h)
                    .is_some_and(|a| a.topology == crate::pid::topology::ROLE_SIGNAL_LINE)
                {
                    for p in [line.start, line.end] {
                        offer(DVec3::new(p.x, p.y, 0.), h, SnapType::Endpoint)
                    }
                }
                continue;
            }
            let Some(seg) = table.segment_by_handle(h) else {
                continue;
            };
            let a = world(seg.start.point);
            let b = world(seg.end.point);
            if connector {
                for end in [&seg.start, &seg.end] {
                    if end.peer.is_none() {
                        offer(world(end.point), h, SnapType::Endpoint)
                    }
                }
                continue;
            }
            let (Some(start), Some(end)) =
                (projected(scene, a, bounds), projected(scene, b, bounds))
            else {
                continue;
            };
            let delta = end - start;
            if delta.length_squared() < 1e-8 {
                continue;
            }
            let t = ((cursor - start).dot(delta) / delta.length_squared()).clamp(0., 1.);
            if t == 0. && seg.start.peer.is_some() || t == 1. && seg.end.peer.is_some() {
                continue;
            }
            let mut p = a.lerp(b, f64::from(t));
            // The admitted profiles require an exactly axial pick.
            if a.x == b.x {
                p.x = a.x
            }
            if a.y == b.y {
                p.y = a.y
            }
            offer(p, h, SnapType::Nearest);
        }
    } else {
        // Snap only to explicitly defined, unoccupied ports of an authored
        // symbol. This is a geometric pick and cannot itself confirm a link.
        for entity in doc.model_space_entities() {
            let document::EntityType::Insert(insert) = entity else {
                continue;
            };
            let h = insert.common.handle;
            let Some(def) = app.pid_symbols.symbol(&insert.block_name) else {
                continue;
            };
            if !scene.entity_pickable(h)
                || scene.is_layer_locked(h)
                || PidAuthor::load(doc, h).is_none_or(|a| a.ports != def.port_names().join(","))
            {
                continue;
            }
            let points = crate::pid::symbols::placed_ports(doc, insert);
            if def.ports.len() != points.len() {
                continue;
            }
            let fitting = table
                .fittings
                .iter()
                .find(|f| parse_handle(&f.handle) == Some(h));
            for (idx, (port, (x, y))) in def.ports.iter().zip(points).enumerate() {
                if port.port_type == crate::pid::symbols::PortKind::Blind {
                    continue;
                }
                if let Some(fit) = fitting {
                    let name = crate::pid::topology::VALVE_PORT_NAMES.get(idx);
                    if !matches!(
                        fit.ports
                            .get(&port.name)
                            .or_else(|| name.and_then(|s| fit.ports.get(*s))),
                        Some(None)
                    ) {
                        continue;
                    }
                }
                let p = DVec3::new(x, y, 0.);
                if table.pipe_segments.iter().any(|s| {
                    [&s.start, &s.end]
                        .iter()
                        .any(|e| world(e.point).distance_squared(p) < 1e-12)
                }) {
                    continue;
                }
                offer(p, h, SnapType::Node);
            }
        }
    }
    if tie {
        None
    } else {
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e01_crossings_are_interior_to_two_different_lines() {
        let along = Span {
            line: "A",
            a: Vec2::new(0., 20.),
            b: Vec2::new(100., 20.),
        };
        let across = Span {
            line: "B",
            a: Vec2::new(40., 0.),
            b: Vec2::new(40., 70.),
        };
        let mark = intersection(along, across).unwrap();
        assert_eq!(mark.center, Vec2::new(40., 20.));
        assert_eq!(mark.over, Vec2::X);
        assert_eq!(
            intersection(
                across,
                Span {
                    a: along.b,
                    b: along.a,
                    ..along
                }
            )
            .unwrap()
            .over,
            Vec2::X
        );
        assert!(intersection(
            along,
            Span {
                line: "A",
                ..across
            }
        )
        .is_none());
        assert!(intersection(
            along,
            Span {
                a: mark.center,
                ..across
            }
        )
        .is_none());
        assert!(intersection(along, Span { line: "B", ..along }).is_none());
        assert!(intersection(
            along,
            Span {
                b: across.a,
                ..across
            }
        )
        .is_none());
    }
}
