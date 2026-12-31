"""Independent audit of the platform's offline Data/Meta writer, never a release gate.

Apply only to the pinned direct-writer profile with a blank file location.
Historical or supplier XML can follow different identity and revision conventions.
"""

import hashlib
import re
from datetime import datetime
from uuid import UUID

import owner_baseline
import owner_observations
import pid_candidate

# Only the offline writer profile has this exact set of attributes. The
# general reader also accepts envelopes from other tools.
_PROFILE = {
    "DocumentVersion": {
        "IObject": {"UID", "Name"},
        "IDocumentVersion": {"DocRevision", "DocVersion", "DocVersionDate"},
        "IFileComposition": set(),
    },
    "DocumentRevision": {
        "IObject": {"UID", "Name"},
        "IDocumentRevision": {"MajorRev_ForRevise", "MinorRev_ForRevise"},
    },
    "File": {"IObject": {"UID", "Name", "Description"}, "IFile": {"FilePath"}},
    "Rel": {"IObject": {"UID"}, "IRel": {"UID1", "UID2", "DefUID"}},
}


def _check_shape(root):
    if any(
        (node.text or "").strip(" \t\r\n") or (node.tail or "").strip(" \t\r\n")
        for node in root.iter()
    ):
        raise ValueError("direct_content")
    for record in root:
        layout = _PROFILE.get(record.tag)
        if (
            record.attrib
            or not layout
            or tuple(node.tag for node in record) != tuple(layout)
        ):
            raise ValueError("direct_record")
        for node in record:
            if len(node) or node.attrib.keys() != layout[node.tag]:
                raise ValueError("direct_interface")


def _identity(plant, document, role, *, guid=False):
    payload = "\x1f".join(("ocs/pid-publish/meta-" + role, plant, document)).encode(
        "utf-8"
    )
    uid = hashlib.sha256(payload).digest()[:16]
    if guid:
        # Render in network byte order, without rewriting UUID version bits.
        return "AAAD" + str(UUID(bytes=uid)).upper()
    return uid.hex().upper()


def review_direct(data, meta, *, stem, plant, document, version_date=None):
    """Verify one direct output against independent identity and optional date pins.

    The caller must establish the version and the drawing's lineage. A blank
    FilePath is a writer property only. Receiver lookup remains unverified.
    """
    result, _, _ = _review(data, meta, stem, plant, document, version_date)
    return result


def _review(data, meta, stem, plant, document, version_date):
    # FilePath is blank. File.Name must not smuggle in a directory, drive,
    # alternate stream or a Windows device in place of the drawing's file.
    if (
        not isinstance(stem, str)
        or not stem.strip()
        or stem in (".", "..")
        or re.search(r'[<>:"/\\|?*\x00-\x1f]', stem)
        or re.fullmatch(
            r"CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:LPT|COM)[1-9\u00b9\u00b2\u00b3]",
            stem.partition(".")[0].rstrip(" "),
            re.IGNORECASE | re.ASCII,
        )
    ):
        raise ValueError("direct_stem")
    pair = pid_candidate.check_pair(data, meta, stem, plant)
    drawing = owner_baseline.xml_bytes(data)
    root = owner_baseline.xml_bytes(meta)
    owner_observations.identity(drawing, root, document, stem, plant)
    _check_shape(root)
    if pid_candidate.single(drawing, "PIDDrawing/IObject").get("Name") != stem:
        raise ValueError("direct_drawing_name")
    if any(root.get(k) != "" for k in ("Version", "Project")) or any(
        drawing.get(k) != "" for k in ("LoginUser", "LoginPWD")
    ):
        raise ValueError("direct_header")

    # The general reader already binds the three directional endpoints and
    # disallows duplicates. Also pin the UID on each relationship itself.
    expected = {
        "DocumentVersion": _identity(plant, document, "dv"),
        "DocumentRevision": _identity(plant, document, "dr"),
        "File": _identity(plant, document, "file", guid=True),
        "VersionedDoc": _identity(plant, document, "rel-vd"),
        "RevisedDocument": _identity(plant, document, "rel-rd"),
        "FileComposition": _identity(plant, document, "rel-fc", guid=True),
    }
    # Swapping complete Rel blocks preserves endpoints and the tag sequence.
    if tuple(node.get("DefUID") for node in root.findall("Rel/IRel")) != (
        "VersionedDoc",
        "RevisedDocument",
        "FileComposition",
    ):
        raise ValueError("direct_order")
    for node in root:
        role = (
            node.tag
            if node.tag != "Rel"
            else pid_candidate.single(node, "IRel").get("DefUID")
        )
        obj = pid_candidate.single(node, "IObject")
        if role not in expected or obj.get("UID") != expected[role]:
            raise ValueError("direct_uid")

    for kind, suffix in (
        ("DocumentVersion", " Version"),
        ("DocumentRevision", " Revision"),
        ("File", ".pid"),
    ):
        obj = pid_candidate.single(root, kind + "/IObject")
        if obj.get("Name") != stem + suffix:
            raise ValueError("direct_name")
    if pid_candidate.single(root, "File/IObject").get("Description") != "":
        raise ValueError("direct_description")
    if pid_candidate.single(root, "File/IFile").get("FilePath") != "":
        raise ValueError("direct_path")

    revision = pid_candidate.single(root, "DocumentRevision/IDocumentRevision")
    version = pid_candidate.single(root, "DocumentVersion/IDocumentVersion")
    if (
        revision.get("MajorRev_ForRevise") != "0"
        or revision.get("MinorRev_ForRevise") != ""
        or version.get("DocRevision") != "0"
        or version.get("DocVersion") != "1"
    ):
        raise ValueError("direct_revision")
    date = version.get("DocVersionDate", "")
    if not re.fullmatch(r"[0-9]{4}/[0-9]{2}/[0-9]{2}", date):
        raise ValueError("direct_date")
    try:
        datetime.strptime(date, "%Y/%m/%d")
    except ValueError:
        raise ValueError("direct_date") from None
    if version_date is not None and version_date != date:
        raise ValueError("direct_date")
    return (
        {
            "derived_ids": len(expected),
            "date_confirmed": version_date is not None,
            "path": "empty",
            "delivery_approved": False,
        },
        pair,
        drawing,
    )


def _check_representations(drawing, pair, stem):
    # The writer reserves the document and primary object UIDs before
    # allocating representations in their XML order. Derived point UIDs
    # have suffixes and cannot occupy a 32-character identifier.
    used = {pair.document, *pair.names}
    for node in drawing.findall("PIDRepresentation"):
        raw = pid_candidate.single(node, "IDrawingRepresentation").get("GraphicOID")
        oid = int(raw)
        actual, model = pair.links[oid]
        key = f"rep:{model}:{oid}"
        for salt in range(len(used) + 1):
            parts = (
                "ocs/pid-publish/object",
                pair.plant,
                stem,
                key if salt == 0 else f"{key}#{salt}",
            )
            expected = (
                hashlib.sha256("\x1f".join(parts).encode("utf-8"))
                .hexdigest()[:32]
                .upper()
            )
            if expected not in used:
                break
        else:
            raise ValueError("direct_representation")
        if raw != str(oid) or expected != actual:
            raise ValueError("direct_representation")
        used.add(actual)


def review_sealed(
    data, meta, *, stem, plant, document, data_sha256, meta_sha256, version_date=None
):
    """Compare exact bytes to separately archived pins, then audit direct identities.

    Callers must obtain both pins from an independent record. A matching
    envelope alone cannot identify the edition of the drawing's contents.
    PID, provenance and acceptance remain separate checks.
    """
    for raw, expected in ((data, data_sha256), (meta, meta_sha256)):
        if not isinstance(raw, bytes) or hashlib.sha256(raw).hexdigest() != expected:
            raise ValueError("direct_pin")
    result, pair, drawing = _review(data, meta, stem, plant, document, version_date)
    _check_representations(drawing, pair, stem)
    return {**result, "representations": len(pair.links), "xml_bytes_matched": True}
