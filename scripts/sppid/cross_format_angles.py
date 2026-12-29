"""Mirror the pinned DXF angle, page sampling and PDF lettering arithmetic."""

import math
from dataclasses import dataclass

from artifact_audit import need


def choose_degrees(rad):
    """acadrust f946e8d, dxf/writer/mod.rs. None indicates fallback."""
    need(math.isfinite(rad), "invalid angle")
    d = math.degrees(rad)
    need(math.isfinite(d), "degree overflow")
    if math.radians(d) == rad:
        return d, 0
    lower = upper = d
    for steps in range(1, 5):
        upper = math.nextafter(upper, math.inf)
        if math.radians(upper) == rad:
            return upper, steps
        lower = math.nextafter(lower, -math.inf)
        if math.radians(lower) == rad:
            return lower, -steps
    return d, None


def angle_evidence(rad, degrees):
    chosen, steps = choose_degrees(rad)
    need(chosen.hex() == float(degrees).hex(), "DXF angle does not match writer")
    read = math.radians(degrees)
    if steps is not None:
        need(read == rad, "roundtrip failed")
        return "exact" if not steps else "recovered"
    # A monotone conversion of consecutive binary64 values brackets the source.
    # Searching additional decimal digits or more neighbors cannot recover it.
    other = math.nextafter(degrees, -math.inf if read > rad else math.inf)
    lo, hi = sorted((read, math.radians(other)))
    need(lo < rad < hi and read == math.nextafter(rad, read), "unexplained angular drift")
    return "gap"


def degree_collision(rad, degrees):
    """Prove two distinct radians encode as the same pinned DXF degree value.

    angle_evidence already checks both consecutive representable degrees.
    A collision additionally rules out recovering the input by changing only
    the inverse conversion, even if a different inverse fixes one example.
    """
    if angle_evidence(rad, degrees) != "gap":
        return False
    return choose_degrees(math.radians(degrees))[0].hex() == float(degrees).hex()


def arc_points(x, y, radius, start, end):
    sweep = (end - start) % math.tau or math.tau
    steps = max(1, math.ceil(sweep / (math.tau / 48)))
    result = []
    for j in range(steps + 1):
        angle = start + sweep * j / steps
        result.append((x + abs(radius) * math.cos(angle), y + abs(radius) * math.sin(angle)))
    return result


@dataclass(frozen=True)
class Page:
    units: float
    shift: tuple

    @classmethod
    def from_frame(cls, bounds):
        # The frozen sheets all retain their frame, with the original page scale.
        left, bottom, right, top = bounds
        units = 100.0 if right - left > 5000 else 1.0
        w, h = (right - left) / units, (top - bottom) / units
        need(w >= 200 and h >= 140 and math.hypot(w, h) < 1990, "unsupported frame")
        for standard in [(420, 297), (594, 420), (841, 594), (1189, 841)]:
            if abs(w - standard[0]) <= 3 and abs(h - standard[1]) <= 3:
                w, h = standard
                break
        x, y = left / units, bottom / units
        if abs(x) <= 3 and abs(y) <= 3:
            return cls(units, (0.0, 0.0))
        return cls(units, ((w - (right / units - x)) * 0.5 - x, (h - (top / units - y)) * 0.5 - y))

    def point(self, xy):
        return tuple((p / self.units + d) * 0.001 for p, d in zip(xy, self.shift))


def transform(insert, base, rotation):
    x, y = float(insert.get(41, 1)), float(insert.get(42, 1))
    c, s = math.cos(rotation), math.sin(rotation)
    matrix = (x * c, x * s, -y * s, y * c)
    bx, by = float(base.get(10, 0)), float(base.get(20, 0))
    shift = tuple(
        float(insert[k]) - bx * matrix[j] - by * matrix[j + 2] for j, k in enumerate((10, 20))
    )
    return matrix, shift


def text_pose(text, page, rotation, placement=None):
    """Reproduce the placement, alignment and half-height lift before encoding."""
    height = abs(float(text[40]))
    pt = float(text[10]), float(text[20])
    align = (float(text[11]), float(text[21])) if 11 in text else None
    if placement:
        (a, b, c, d), (x, y) = placement

        def move(q):
            return a * q[0] + c * q[1] + x, b * q[0] + d * q[1] + y

        pt = move(pt)
        align = move(align) if align else None
        rc, rs = math.cos(rotation), math.sin(rotation)
        height *= math.hypot(-rs * a + rc * c, -rs * b + rc * d)
        rotation = math.atan2(rc * b + rs * d, rc * a + rs * c)
    hor, vert = int(text.get(72, 0)), int(text.get(73, 0))
    aligned = align and hor in (1, 2, 4) and any(abs(z - v) > 1e-9 for z, v in zip(pt, align))
    x, y = align if aligned else pt
    up = height * 0.5
    if aligned:
        if hor == 4 or vert == 2:
            up = 0.0
        elif vert == 3:
            up = -up
    c, s = math.cos(rotation), math.sin(rotation)
    return (*page.point((x - up * s, y + up * c)), c, s)


def lettered(rotation):
    """pid-plot b89a1ee, write/escapement.rs. Return mode, cosine, sine."""
    s, c = math.sin(rotation), math.cos(rotation)
    tiny = abs(s) < 2**-23
    tenth = math.degrees(rotation) * 10
    cut = (1800 if c < 0 else 0) if tiny else math.trunc(tenth)
    nearest = cut if tiny else math.copysign(math.floor(abs(tenth) + 0.5), tenth)
    if nearest % 1800 == 900 and cut % 900 and abs(rotation - math.radians(nearest / 10)) >= 1e-9:
        angle = math.radians(cut / 10)
        return "tenth", math.cos(angle), math.sin(angle)
    if cut % 900:
        return "original", c, s
    return (
        ("horizontal", 1.0, 0.0),
        ("vertical", 0.0, 1.0),
        ("horizontal", -1.0, 0.0),
        ("vertical", 0.0, -1.0),
    )[(cut // 900) % 4]


def ordered_matches(source, target):
    """Require exact multiplicity and preserve recorded order within a cohort."""
    need(len(source) == len(target) and source, "record multiplicity changed")
    positions = []
    for expected, (position, observed) in zip(source, target):
        need(
            expected == observed and (not positions or positions[-1] < position),
            "record order or geometry changed",
        )
        positions.append(position)
    return positions


def stage_controls():
    result = {}
    for name, angle in [("gap", 0.049), ("recovered", 0.1)]:
        d, _ = choose_degrees(angle)
        need(angle_evidence(angle, d) == name, "angular control failed")
        result[name] = {"input_rad": angle, "dxf_deg": d, "read_rad": math.radians(d)}
    start = 7 * (math.tau / 48)
    d, _ = choose_degrees(start)
    stop = math.radians(d)
    need(angle_evidence(start, d) == "gap", "sampling boundary not exercised")
    a, b = (arc_points(0.0, 0.0, 100.0, 0.0, end) for end in (start, stop))
    need([len(a), len(b)] == [8, 9], "expected sampling change")
    midpoint = tuple((x + y) * 0.5 for x, y in zip(a[3], a[4]))
    result["arc"] = {
        "degrees": d,
        "vertices": [len(a), len(b)],
        "deviation_mm": math.dist(midpoint, b[4]),
    }
    return result
