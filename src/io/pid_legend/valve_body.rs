//! Identify an inline bow tie by topology. The diagonals have a common
//! midpoint and each end face joins their opposite endpoints. An independent
//! short transverse tick distinguishes a gate from the plain crossed body.
//! Stroke count, size, rotation and drawing direction are not identifiers.
use super::{Point, Prim, PrimKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Body {
    Gate,
    Cross,
    Ball,
    Other,
}

fn dist(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn mid(a: Point, b: Point) -> Point {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

pub(super) fn inspect(prims: &[Prim], idxs: &[usize]) -> Body {
    classify(prims, idxs, None)
}

/// Only discard strokes when a full marked core remains. All handles
/// of a coincident stroke stay together. A polyline which draws both
/// body and unrelated ink cannot be split into new source entities.
pub(super) fn gate_core(prims: &[Prim], idxs: &[usize]) -> Option<Vec<usize>> {
    let mut core = Vec::new();
    if classify(prims, idxs, Some(&mut core)) == Body::Gate
        && core.len() < idxs.len()
        && classify(prims, &core, None) == Body::Gate
    {
        Some(core)
    } else {
        None
    }
}
fn classify(prims: &[Prim], idxs: &[usize], core: Option<&mut Vec<usize>>) -> Body {
    if idxs.len() > 18 {
        return Body::Other;
    }
    if let Some(circle) = idxs
        .iter()
        .map(|&i| &prims[i])
        .find(|p| p.kind == PrimKind::Circle)
    {
        // The centre and size must fit the complete body. A nearby bubble,
        // a tiny solid disc or a contact at only one end is not a ball.
        let Some((x, y, u, v)) = super::group_bbox(prims, idxs) else {
            return Body::Other;
        };
        let span = (u - x).max(v - y);
        return if idxs.len() >= 3
            && (0.12..=0.29).contains(&(circle.r / span))
            && dist(mid((x, y), (u, v)), circle.pts[0]) < span * 0.08
        {
            Body::Ball
        } else {
            Body::Other
        };
    }
    let mut edges = Vec::new();
    for &i in idxs {
        let p = &prims[i];
        if !matches!(p.kind, PrimKind::Line | PrimKind::Poly) || p.pts.len() > 10 {
            return Body::Other;
        }
        for pair in p.pts.windows(2) {
            if dist(pair[0], pair[1]) > 1e-6 {
                edges.push((pair[0], pair[1]));
            }
        }
    }
    if !(4..=18).contains(&edges.len()) {
        return Body::Other;
    }
    // An end face can be drawn as two coincident segments. A diagonal
    // may be broken at the central bar. Test actual coverage of each
    // side, not the number of strokes in the component.
    for (i, &(a, b)) in edges.iter().enumerate() {
        let width = dist(a, b);
        for &(c, d) in &edges[i + 1..] {
            let (c, d) = if dist(a, c) < dist(a, d) {
                (c, d)
            } else {
                (d, c)
            };
            let length = dist(mid(a, b), mid(c, d));
            if !(0.30..=0.83).contains(&(width / length)) {
                continue;
            }
            let eps = 0.055 * length;
            if dist((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1)) > eps
                || (dist(a, d) - dist(b, c)).abs() > eps
            {
                continue;
            }
            let centre = mid(mid(a, b), mid(c, d));
            let covers = |p, q| {
                let joins = |u, v| {
                    edges.iter().any(|&(x, y)| {
                        (dist(x, u) < eps && dist(y, v) < eps)
                            || (dist(x, v) < eps && dist(y, u) < eps)
                    })
                };
                joins(p, q) || (joins(p, centre) && joins(centre, q))
            };
            if !covers(a, d) || !covers(b, c) {
                continue;
            }
            let tick = edges.iter().any(|&(p, q)| {
                dist(mid(p, q), centre) < eps
                    && (0.35..=1.08).contains(&(dist(p, q) / width))
                    && ((p.0 - q.0) * (b.1 - a.1) - (p.1 - q.1) * (b.0 - a.0)).abs() < eps * width
            });
            if !tick {
                return Body::Cross;
            }
            if let Some(core) = core {
                let axis = (mid(c, d).0 - mid(a, b).0, mid(c, d).1 - mid(a, b).1);
                let face = (b.0 - a.0, b.1 - a.1);
                let within = |p: Point| {
                    let q = (p.0 - centre.0, p.1 - centre.1);
                    (q.0 * axis.0 + q.1 * axis.1).abs() <= length * (length * 0.5 + eps)
                        && (q.0 * face.0 + q.1 * face.1).abs() <= width * (width * 0.5 + eps)
                };
                core.extend(idxs.iter().copied().filter(|&i| {
                    prims[i].pts.iter().all(|&p| within(p))
                        && prims[i].longest_segment() > eps * 0.2
                }));
            }
            return Body::Gate;
        }
    }
    Body::Other
}

pub(super) fn eligible(body: Body, named: Option<(&str, bool)>, kind: &str) -> bool {
    if let Some((class, false)) = named {
        if class != kind && matches!(class, "gate" | "ball-valve" | "globe-valve" | "ignore") {
            return false;
        }
    }
    match body {
        Body::Gate => kind == "gate",
        Body::Ball => kind == "ball-valve",
        Body::Cross => {
            kind == "globe-valve" || (kind == "gate" && named.is_some_and(|(n, _)| n == "gate"))
        }
        Body::Other => kind != "gate" || named.is_some_and(|(n, _)| n == "gate"),
    }
}
