//! Join the uninterrupted spans of a promoted pipe without re-inferring
//! either outer connection. Open ends and edited ports stay authoritative.
use super::*;
use crate::io::pid_publish::relations::EndBinding;

type Point = (f64, f64);
type Incident = (usize, usize);

pub(super) fn join(
    doc: &Document,
    table: &TopologyTable,
    runs: &mut Vec<PipeRunInput>,
    sources: &mut Vec<Vec<Option<u64>>>,
    bindings: &mut Vec<[EndBinding; 2]>,
) -> Vec<Vec<Point>> {
    let mut paths: Vec<_> = runs.iter().map(|r| vec![r.start, r.end]).collect();
    if runs.len() < 2 || table.pipe_segments.is_empty() {
        return paths;
    }
    let key = |p: Point| ((p.0 * 1e4).round() as i64, (p.1 * 1e4).round() as i64);
    let mut incident = BTreeMap::<_, Vec<Incident>>::new();
    for (i, r) in runs.iter().enumerate() {
        for (side, p) in [r.start, r.end].into_iter().enumerate() {
            incident.entry(key(p)).or_default().push((i, side));
        }
    }
    let mut protected = BTreeSet::new();
    let mut known = BTreeSet::new();
    for seg in &table.pipe_segments {
        if let Some(h) = parse_handle(&seg.handle) {
            let [x, y] = seg.start.point;
            let [a, b] = seg.end.point;
            known.insert((h.value(), key((x, y)), key((a, b))));
        }
        for end in [&seg.start, &seg.end] {
            if end.peer.is_some() {
                protected.insert(key((end.point[0], end.point[1])));
            }
        }
    }
    let source = |idx: usize| {
        let [Some(h)] = sources[idx].as_slice() else {
            return None;
        };
        if !known.contains(&(*h, key(runs[idx].start), key(runs[idx].end))) {
            return None;
        }
        let ent = doc.get_entity(Handle::new(*h))?;
        Some((*h, ent.common().layer.as_str()))
    };
    let mut links = vec![[None; 2]; runs.len()];
    for (joint, uses) in incident {
        let &[(i, a), (j, b)] = uses.as_slice() else {
            continue;
        };
        if i == j
            || protected.contains(&joint)
            || !matches!(bindings[i][a], EndBinding::Open)
            || !matches!(bindings[j][b], EndBinding::Open)
        {
            continue;
        }
        let (Some((_, layer)), Some((_, other))) = (source(i), source(j)) else {
            continue;
        };
        if layer != other {
            continue;
        }
        let at = paths[i][a];
        let other_at = paths[j][b];
        if (at.0 - other_at.0).hypot(at.1 - other_at.1) > 1e-5 {
            continue;
        }
        let p = paths[i][1 - a];
        let q = paths[j][1 - b];
        let u = (p.0 - at.0, p.1 - at.1);
        let v = (q.0 - at.0, q.1 - at.1);
        let lens = u.0.hypot(u.1) * v.0.hypot(v.1);
        if !lens.is_finite() || lens <= 1e-10 || (u.0 * v.0 + u.1 * v.1) > 0.9999 * lens {
            continue;
        }
        links[i][a] = Some((j, b));
        links[j][b] = Some((i, a));
    }
    let mut used = vec![false; runs.len()];
    let mut removed = BTreeSet::new();
    for start in 0..runs.len() {
        if used[start] || links[start].iter().filter(|t| t.is_some()).count() != 1 {
            continue;
        }
        let first = usize::from(links[start][0].is_some());
        let mut current = start;
        let mut side = first;
        let mut route = vec![paths[start][side]];
        let mut ids = Vec::new();
        let mut members = Vec::new();
        let mut names = BTreeSet::new();
        let initial = bindings[start][side];
        loop {
            used[current] = true;
            members.push(current);
            if let Some(name) = runs[current].line_label.as_ref() {
                names.insert(name.clone());
            }
            route.push(paths[current][1 - side]);
            ids.push(sources[current][0]);
            let Some((next, entry)) = links[current][1 - side] else {
                break;
            };
            current = next;
            side = entry;
        }
        if names.len() > 1 || key(route[0]) == key(*route.last().unwrap()) {
            continue;
        }
        let terminal = bindings[current][1 - side];
        if matches!((initial,terminal),(EndBinding::Connected{symbol:a,..},EndBinding::Connected{symbol:b,..}) if a==b)
        {
            continue;
        }
        removed.extend(members.into_iter().skip(1));
        runs[start].line_label = names.into_iter().next();
        runs[start].start = route[0];
        runs[start].end = *route.last().unwrap();
        bindings[start] = [initial, terminal];
        sources[start] = ids;
        paths[start] = route;
    }
    for i in removed.into_iter().rev() {
        runs.remove(i);
        sources.remove(i);
        bindings.remove(i);
        paths.remove(i);
    }
    paths
}
