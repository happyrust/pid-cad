"""Local #298 evidence checks. Never installs, builds, uploads or approves."""
import collections
import datetime
import hashlib
import io
import json
import re
import stat
import subprocess
import sys
import tarfile
import tomllib
import xml.etree.ElementTree as ET
import zipfile
import zlib
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
BASE = "54797529ef6d83a124477365921fb6c7d210457b"
ISSUE = "075d2f77181a685d80a967e5969c9843daff4ca9"
KERNEL = "vendor/opencadkernel/"
CONSTRAINTS = KERNEL + "crates/opencadkernel-constraints/"
SSI = KERNEL + "crates/opencadkernel-ssi/"
FONTS = "assets/pid-fonts/"
NOTICES = (
    "LICENSE", "packaging/windows/License.rtf",
    FONTS + "Inter-LICENSE.txt", FONTS + "JetBrainsMono-OFL.txt",
    FONTS + "JetBrainsMono-AUTHORS.txt", "assets/icons/ui/LICENSE-phosphor.txt",
    "web/fonts/OFL.txt", KERNEL + "LICENSE", CONSTRAINTS + "LICENSE",
    SSI + "LICENSE-MIT", SSI + "LICENSE-APACHE",
)


def git(*args, data=None):
    return subprocess.run(
        ["git", "--no-replace-objects", "--no-lazy-fetch", *args], cwd=ROOT,
        input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True,
    ).stdout


def blobs(commit, paths):
    requests = "".join(f"{commit}:{p}\n" for p in paths)
    stream = io.BytesIO(git("cat-file", "--batch", data=requests.encode()))
    result = {}
    for path in paths:
        _, kind, size = stream.readline().split()
        if kind != b"blob":
            raise ValueError("missing-blob")
        result[path] = stream.read(int(size))
        if stream.read(1) != b"\n":
            raise ValueError("short-read")
    return result


def sha(data):
    return hashlib.sha256(data).hexdigest()


META = "packaging/io.github.HakanSeven12.OpenCadStudio.metainfo.xml"
RAL = "assets/color_books/ral-classic.acb"
INPUTS = (
    "README.md", "CHANGELOG.md", "changelogs/unreleased.md", META,
    "Cargo.lock", ".cargo/config.toml", "build.rs", "scripts/build-autopid.ps1",
    "scripts/release.py", ".github/workflows/release.yml", "packaging/windows/main.wxs",
    "packaging/windows/ui.wxs", "packaging/windows/strings.en-US.wxl",
    "src/scene/text/lff.rs", "src/ui/style/pid_fonts.rs", FONTS + "README.md",
    "src/ui/color_select/book.rs", RAL, "docs/wgpu-30-fork.md",
    ".github/actions/checkout-fork-deps/action.yml", ".github/ci/iced-wgpu-30.patch",
    ".github/ci/cryoglyph-wgpu-30.patch", "packaging/Info.plist",
    "crates/ocs_plugin_api/build.rs", ".github/workflows/pid-release.yml",
    "scripts/pid-platform/gen_pid_tokens.py", "plugins/opencad-python/tools/stage-bundled.sh",
    "plugins/opencad-python/Cargo.lock", "plugins/opencad-python/plugin.toml",
)


def font_evidence(files, lff, fonts):
    headers = {}
    for path in lff:
        if path.encode() not in files["src/scene/text/lff.rs"]:
            raise ValueError("lff-embedding-changed")
        match = re.search(rb"(?mi)^# License:[ \t]*(.+)$", files[path])
        headers[Path(path).name] = match[1].decode().strip() if match else None
    table = files[FONTS + "README.md"].decode()
    for path in fonts:
        name = Path(path).name
        row = next(line for line in table.splitlines() if line.startswith(f"| `{name}`"))
        if sha(files[path]) not in row or f"| {len(files[path])} |" not in row:
            raise ValueError("font-table-mismatch")
        if path.endswith(".ttf") and name.encode() not in files["src/ui/style/pid_fonts.rs"]:
            raise ValueError("font-embedding-changed")
    return {
        "embedded_lff": headers,
        "lff_unresolved": sorted(k for k, v in headers.items() if not v or "unknown" in v.lower()),
        "font_table_matches": len(fonts),
        "ui_font_sha256": {p: sha(files[p]) for p in fonts if p.endswith(".ttf")},
    }


def lock_counts(data):
    packages = tomllib.loads(data.decode())["package"]
    return collections.Counter(p.get("source", "path").split("+")[0] for p in packages)


def repository(commit):
    if commit not in (BASE, ISSUE):
        raise ValueError("unreviewed-revision")
    members = tomllib.loads(git("show", commit + ":Cargo.toml").decode())["workspace"]["members"]
    manifests = [p + "Cargo.toml" for p in ("", KERNEL, CONSTRAINTS, SSI, "plugins/opencad-python/")]
    manifests.extend(p + "/Cargo.toml" for p in members)
    manifests.extend(["docs/plugin-template/Cargo.toml", "docs/plugin-template-v2/Cargo.toml"])
    paths = git("ls-tree", "-r", "--name-only", "-z", commit, "--", "assets").decode().split("\0")
    lff = sorted(p for p in paths if p.endswith(".lff"))
    fonts = sorted(p for p in paths if p.startswith(FONTS) and p.endswith((".ttf", ".txt")))
    files = blobs(commit, dict.fromkeys([*NOTICES, *manifests, *lff, *fonts, *INPUTS]))
    packages = [tomllib.loads(files[p].decode())["package"] for p in manifests]
    action = files[".github/actions/checkout-fork-deps/action.yml"].decode()
    pins = re.findall(r"repository: [^/\n]+/([\w-]+)\s+ref: ([0-9a-f]{40})", action)
    desktop = tomllib.loads(files["Cargo.toml"].decode())["package"]["default-run"]
    rtf = files["packaging/windows/License.rtf"]
    words = rtf[rtf.index(b"GNU GENERAL"):].replace(b"\\par", b" ").rstrip(b"}\n").split()
    wix = ET.fromstring(files["packaging/windows/main.wxs"])
    wix_files = sorted(node.attrib["Name"] for node in wix.iterfind(".//{*}File"))
    ui = ET.fromstring(files["packaging/windows/ui.wxs"])
    desktop_script = files["scripts/build-autopid.ps1"]
    workflows = (".github/workflows/pid-release.yml", ".github/workflows/release.yml")
    return {
        "commit": commit,
        "tree": git("rev-parse", commit + "^{tree}").decode().strip(),
        "desktop_bin": desktop, "version": packages[0]["version"],
        "legacy_exe_references": [p for p in workflows if b"OpenCADStudio.exe" in files[p]],
        "desktop_script": {
            "copy_exe": b"autopid.exe" in desktop_script and b"Copy-Item" in desktop_script,
            "writes_local_paths": b"SourcePath:" in desktop_script and b"FullName" in desktop_script,
            "explicit_locked": b"--locked" in desktop_script,
        },
        "wix_license_dialog": any(
            node.get("Id") == "WixUILicenseRtf" and node.get("Value") == "$(var.License)"
            for node in ui.iterfind(".//{*}WixVariable")
        ),
        "windows_installed_notice_files": [
            n for n in wix_files if re.search(r"(?i)licen[cs]e|notice|copying|authors", n)
        ],
        "open_items": ["distribution", "source-access", "rebuild", "third-party-review",
                       "embedded-fonts", "package-provenance"],
        "windows_name_mismatch": desktop + ".exe" not in wix_files,
        "sibling_pins": dict(pins),
        "appstream_project_license": ET.fromstring(files[META]).findtext("project_license"),
        "wix_files": wix_files,
        "gpl_rtf_words_match": words == files["LICENSE"].split(),
        "color_book": "CC BY-SA 4.0" if b"CC BY-SA 4.0" in files[RAL] else None,
        "lock_counts": lock_counts(files["Cargo.lock"]),
        "plugin_lock_counts": lock_counts(files["plugins/opencad-python/Cargo.lock"]),
        "inputs": {p: sha(files[p]) for p in [*manifests, *INPUTS]},
        **font_evidence(files, lff, fonts),
        "licenses": {p["name"]: p.get("license") for p in packages},
        "notices": {p: sha(files[p]) for p in NOTICES},
        "package": "unexamined",
        "distribution": "unverified",
    }


# A review scope for the Windows desktop build. No export or staging is performed.
PROJECT = (
    "Cargo.toml", "Cargo.lock", "build.rs", ".cargo/config.toml", ".gitattributes",
    "i18n.toml", "LICENSE", "README.md", "src", "assets", "crates", "vendor", "locales",
    "web/discussions.json", "docs/wiki/commands", "docs/wiki/sysvars",
    "docs/automation/guides", "docs/automation/batch-bindings.md", "scripts/build-autopid.ps1",
    "scripts/issue194/search_terms.tsv", "packaging/windows", "scripts/release.py",
    ".github/actions/checkout-fork-deps", ".github/ci/iced-wgpu-30.patch",
    ".github/ci/cryoglyph-wgpu-30.patch",
    ".github/workflows/release.yml", ".github/workflows/pid-release.yml",
    "scripts/pid-platform/gen_pid_tokens.py",
)


def source_index(commit):
    if commit not in (BASE, ISSUE):
        raise ValueError("unreviewed-revision")
    names = git("ls-tree", "-r", "-z", commit, "--", *PROJECT)
    objects = {}
    for line in names.decode().split("\0")[:-1]:
        meta, path = line.split("\t", 1)
        mode, kind, oid = meta.split()
        if kind != "blob" or mode not in ("100644", "100755"):
            raise ValueError("unsupported-entry")
        objects[path] = oid
    stream = io.BytesIO(git("cat-file", "--batch", data="\n".join(objects.values()).encode() + b"\n"))
    project = {}
    for path, oid in objects.items():
        actual, kind, size = stream.readline().split()
        if actual.decode() != oid or kind != b"blob":
            raise ValueError("missing-blob")
        project[path] = sha(stream.read(int(size)))
        if stream.read(1) != b"\n":
            raise ValueError("short-read")
    packages = tomllib.loads(git("show", commit + ":Cargo.lock").decode())["package"]
    registry, revisions, local = {}, {}, []
    for p in packages:
        key = p["name"] + "@" + p["version"]
        source = p.get("source", "")
        if source.startswith("git+"):
            revisions[key] = source.rsplit("#", 1)[-1]
        elif source.startswith("registry+"):
            registry[key] = p["checksum"]
        elif not source:
            local.append(key)
    if len(registry) + len(revisions) + len(local) != len(packages):
        raise ValueError("ambiguous-lock")
    index = {
        "commit": commit, "tree": git("rev-parse", commit + "^{tree}").decode().strip(),
        "project": project, "git_packages": revisions, "path_packages": sorted(local),
        "registry_packages": registry, "distribution": "unverified",
    }
    index["index_sha256"] = sha(json.dumps(index, sort_keys=True, separators=(",", ":")).encode())
    return index


def local_input(path):
    if ".." in path.parts or str(path).startswith(("//", "\\\\")):
        raise ValueError("nonlocal-input")
    for component in reversed(path.parents):
        require_plain(component)
    require_plain(path)


def require_plain(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return
    reparse = getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    if stat.S_ISLNK(info.st_mode) or reparse:
        raise ValueError("link")


def extra_inputs(root, expected):
    # Check additions under the reviewed directories, without walking an
    # arbitrary source drop or reading any non-indexed files. A new directory
    # counts as one difference. Unrelated paths elsewhere stay out of scope.
    count = 0
    directories = {p for name in expected for p in Path(name).parents}
    for folder in directories:
        if folder == Path(".") or folder.as_posix() not in PROJECT:
            continue
        local_input(root / folder)
        pending = [folder]
        while pending:
            current = pending.pop()
            if not (root / current).is_dir():
                continue
            for entry in (root / current).iterdir():
                require_plain(entry)
                relative = entry.relative_to(root)
                if relative in directories and entry.is_dir():
                    pending.append(relative)
                elif relative.as_posix() not in expected:
                    count += 1
    return count


def compare_source(commit, root):
    local_input(root)
    if not root.is_dir():
        raise ValueError("source-directory")
    index = source_index(commit)
    missing = changed = 0
    seen = set()
    for name, expected in index["project"].items():
        path = root / name
        parent = path.parent
        while parent not in seen and parent != root:
            require_plain(parent)
            seen.add(parent)
            parent = parent.parent
        require_plain(path)
        if not path.is_file():
            missing += 1
        else:
            with path.open("rb") as f:
                if hashlib.file_digest(f, "sha256").hexdigest() != expected:
                    changed += 1
    return {
        "commit": commit, "index_sha256": index["index_sha256"],
        "checked": len(index["project"]), "missing": missing, "changed": changed,
        "extra_inputs": extra_inputs(root, index["project"]),
        "distribution": "unverified", "scope": "indexed-files-and-selected-directories",
    }


def digest_file(path):
    local_input(path)
    if not path.is_file() or not path.stat().st_size:
        raise ValueError("file")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def artifact(commit, name, expected, comparison=None):
    if commit != BASE or not re.fullmatch("[0-9A-Fa-f]{64}", expected):
        raise ValueError("artifact-pin")
    path = Path(name)
    actual = digest_file(path)
    rebuild = "not-provided"
    if comparison is not None:
        other = Path(comparison)
        local_input(other)
        if path.samefile(other):
            raise ValueError("same-file")
        rebuild = "equal" if digest_file(other) == actual else "different"
    return {
        "claimed_commit": commit, "artifact": "match" if expected.lower() == actual else "mismatch",
        "rebuild_bytes": rebuild, "provenance": "unverified",
        "distribution": "unverified", "package": "unexamined",
    }


def registry(commit, folder):
    """Read only pinned crates.io archives. Never unpack, invoke Cargo or infer linkage."""
    local_input(folder)
    if commit not in (BASE, ISSUE) or not folder.is_dir():
        raise ValueError("registry-directory")
    packages = tomllib.loads(git("show", commit + ":Cargo.lock").decode())["package"]
    records = {}
    counts = dict(locked=0, matched=0, changed=0, missing=0, undeclared=0,
                  notice_files=0, no_notice_name=0)
    notice = re.compile(
        r"(?:licen[cs]e|notice|copying|copyright|authors|unlicense|patents)(?:[._-].+)?",
        re.IGNORECASE,
    )
    for package in packages:
        if package.get("source") != "registry+https://github.com/rust-lang/crates.io-index":
            continue
        counts["locked"] += 1
        name, version = package["name"], package["version"]
        stem = f"{name}-{version}"
        path = folder / (stem + ".crate")
        require_plain(path)
        key = f"{name}@{version}"
        if not path.is_file():
            counts["missing"] += 1
            records[key] = {"state": "missing"}
            continue
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != package["checksum"]:
                counts["changed"] += 1
                records[key] = {"state": "changed"}
                continue
            f.seek(0)
            data, notices = None, []
            with tarfile.open(fileobj=f, mode="r|gz") as archive:
                for member in archive:
                    if not member.isfile():
                        continue
                    if member.name == stem + "/Cargo.toml":
                        data = tomllib.loads(archive.extractfile(member).read().decode())["package"]
                    elif notice.fullmatch(member.name.rsplit("/", 1)[-1]):
                        notices.append(sha(archive.extractfile(member).read()))
            if data is None:
                raise ValueError("missing-manifest")
        counts["notice_files"] += len(notices)
        counts["no_notice_name"] += int(not notices)
        if (data["name"], data["version"]) != (name, version):
            raise ValueError("crate-identity")
        counts["matched"] += 1
        license_file = bool(data.get("license-file"))
        if not data.get("license") and not license_file:
            counts["undeclared"] += 1
        records[key] = {"state": "matched", "license": data.get("license"),
                        "notice_sha256": sorted(notices),
                        "license_file_declared": license_file}
    return {
        "commit": commit, "counts": counts, "records": records,
        "missing": counts["missing"], "changed": counts["changed"],
        "distribution": "unverified", "scope": "locked-crates.io-manifests-only",
    }


def git_dependencies(commit, folder):
    """Read immutable manifests from Cargo's bare git/db, never sibling checkouts."""
    local_input(folder)
    if commit not in (BASE, ISSUE) or not folder.is_dir():
        raise ValueError("git-directory")
    packages = tomllib.loads(git("show", commit + ":Cargo.lock").decode())["package"]
    groups = collections.defaultdict(dict)
    for package in packages:
        source = package.get("source", "")
        if source.startswith("git+"):
            groups[source][package["name"]] = package["version"]
    records = {}
    for source, wanted in groups.items():
        revision = source.rsplit("#", 1)[1]
        repo = source.split("?")[0].split("#")[0].split("/")[-1].removesuffix(".git")
        matches = []
        for candidate in folder.glob(repo + "-*"):
            require_plain(candidate)
            if not re.fullmatch(re.escape(repo) + "-[a-f0-9]{16}", candidate.name):
                continue
            try:
                kind = git("--git-dir", str(candidate.absolute()), "cat-file", "-t", revision)
                if kind.strip() == b"commit":
                    matches.append(candidate)
            except subprocess.CalledProcessError:
                continue
        if len(matches) == 1:
            resolved = manifests_at(matches[0], revision, wanted)
        else:
            resolved = {}
        for name, version in wanted.items():
            records[f"{name}@{version}"] = resolved.get(name, {"state": "missing"})
    missing = sum(v["state"] == "missing" for v in records.values())
    return {
        "commit": commit, "records": records, "missing": missing, "distribution": "unverified",
        "counts": {"locked": len(records), "matched": len(records) - missing, "missing": missing},
        "scope": "locked-git-manifests-only",
    }


def manifests_at(database, revision, wanted):
    args = ("--git-dir", str(database.absolute()))
    paths = git(*args, "ls-tree", "-rz", "--name-only", revision).decode().split("\0")
    names = [n for n in paths if n == "Cargo.toml" or n.endswith("/Cargo.toml")]
    cache = {}

    def manifest(name):
        if name not in cache:
            data = git(*args, "show", revision + ":" + name)
            text = data.decode("utf-8-sig")
            digest = sha(data)
            # Only this reviewed pid-parse manifest uses TOML 1.1 syntax
            # incompatible with Python 3.11–3.13. Read its literal package table,
            # never silently repair or parse a prefix of arbitrary TOML.
            if digest == "3ad450648a0a9281284d5d7103a57d9d925b55930ea7e89f1d33de2e6b8515ed":
                start = text.index("\n[package]\n") + 1
                text = text[start:text.index("\n[", start)]
            cache[name] = tomllib.loads(text), digest
        return cache[name]

    result = {}
    for name in sorted(names, key=lambda p: (p.count("/"), len(p))):
        doc, digest = manifest(name)
        package = doc.get("package", {})
        key = package.get("name")
        if key not in wanted:
            continue
        fields = {}
        for field in ("version", "license", "license-file"):
            value = package.get(field)
            if isinstance(value, dict) and value.get("workspace"):
                value = None
                for parent in PurePosixPath(name).parents:
                    path = str(parent / "Cargo.toml")
                    if path in names:
                        ws = manifest(path)[0].get("workspace", {}).get("package", {})
                        if field in ws:
                            value = ws[field]
                            break
            fields[field] = value
        if fields["version"] == wanted[key]:
            if key in result:
                raise ValueError("ambiguous-manifest")
            result[key] = {
                "state": "matched", "revision": revision, "manifest_sha256": digest,
                "license": fields["license"], "license_file_declared": bool(fields["license-file"]),
            }
    return result


NOTICE_FILES = {
    "gpl": "LICENSE", "inter": FONTS + "Inter-LICENSE.txt",
    "jetbrains": FONTS + "JetBrainsMono-OFL.txt", "authors": FONTS + "JetBrainsMono-AUTHORS.txt",
    "phosphor": "assets/icons/ui/LICENSE-phosphor.txt", "mpl": KERNEL + "LICENSE",
    "lgpl": CONSTRAINTS + "LICENSE", "ssi-mit": SSI + "LICENSE-MIT",
    "ssi-apache": SSI + "LICENSE-APACHE",
}
TEXT = {"third-party", "changes", "build", "install", "source-access"}
REQUIRED = {"program", *NOTICE_FILES, *TEXT}


# Frozen against the reviewed Git tree. Regenerate using index and check the
# input list before adding a new candidate. Never trust a pin inside the ZIP.
PIN = {
    "commit": BASE, "tree": "f83d00ab672337b979f628f66d236abefafa8959",
    "index_sha256": "aa6cc30438c5480029a409fc20f99906cd112a5ab2a864d11bbfc59f6e643d07",
}


def template():
    """Return an *incomplete* external receipt. No ZIP or source is copied."""
    notices = repository(BASE)["notices"]
    files = {}
    for role in sorted(REQUIRED):
        path = NOTICE_FILES.get(role)
        if role == "program":
            name = "autopid.exe"
        elif role == "gpl":
            name = "LICENSE"
        else:
            name = f"notices/{role}.txt"
        files[name] = {"role": role, "sha256": notices.get(path), "review": "pending"}
    return {**PIN, "files": files, "package_sha256": None}


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate-key")
    return result


def validate_record(record):
    if not isinstance(record, dict) or set(record) != {*PIN, "package_sha256", "files"}:
        raise ValueError("receipt")
    for k, width in (("commit", 40), ("tree", 40), ("index_sha256", 64), ("package_sha256", 64)):
        if not isinstance(record[k], str) or not re.fullmatch("[a-f0-9]{%d}" % width, record[k]):
            raise ValueError("hash")
    files = record["files"]
    if not isinstance(files, dict):
        raise ValueError("manifest")
    for item in files.values():
        if not isinstance(item, dict) or set(item) != {"role", "sha256", "review"}:
            raise ValueError("file-schema")
        if not isinstance(item["role"], str) or item["role"] not in REQUIRED | {"resource"}:
            raise ValueError("role")
        if not isinstance(item["sha256"], str) or not re.fullmatch("[a-f0-9]{64}", item["sha256"]):
            raise ValueError("hash")
        if item["review"] not in ("pending", "reviewed", "rejected"):
            raise ValueError("review")


def check_names(names):
    seen = set()
    for name in names:
        if len(name) > 1024:
            raise ValueError("member-length")
        parts = name.split("/")
        if name.casefold() in seen or any(
            not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_. -]*", part)
            or part.endswith((".", " "))
            or re.fullmatch(r"(?i)(?:nul|aux|con|prn|com\d|lpt\d)", part.split(".")[0].rstrip())
            for part in parts
        ):
            raise ValueError("unsafe-or-duplicate")
        seen.add(name.casefold())
    for name in seen:
        parts = name.split("/")
        if any("/".join(parts[:i]) in seen for i in range(1, len(parts))):
            raise ValueError("file-as-directory")


def check_archive(archive):
    # This is a bounded, flat list of regular files with optional subpaths.
    members = archive.infolist()
    if len(members) > 4096 or sum(i.file_size for i in members) > 2**31:
        raise ValueError("large-archive")
    check_names(i.orig_filename for i in members)
    for member in members:
        if (member.filename != member.orig_filename or member.flag_bits & 1
                or member.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                or stat.S_IFMT(member.external_attr >> 16) not in (0, stat.S_IFREG)
                or member.external_attr & 0x410):
            raise ValueError("unsupported-member")


def has_date(text):
    for date in re.findall(r"(?<!\d)[0-9]{4}-[0-9]{2}-[0-9]{2}(?!\d)", text):
        try:
            if datetime.date.fromisoformat(date) >= datetime.date(2026, 12, 31):
                return True
        except ValueError:
            continue
    return False


def check_member(archive, name, item, issues):
    role = item["role"]
    if role == "program":
        if not name.lower().endswith((".exe", ".msi")):
            issues.add("unsupported-file")
    elif not name.lower().endswith((".md", ".txt")) and name.split("/")[-1] != "LICENSE":
        # No extra fonts, DLLs, plugins or drawings in this reference profile.
        issues.add("unsupported-file")
    size = archive.getinfo(name).file_size
    if not size:
        issues.add("empty-file")
    with archive.open(name) as f:
        if role == "program":
            actual = hashlib.file_digest(f, "sha256").hexdigest()
        else:
            if size > 2**22:
                raise ValueError("text-size")
            content = f.read()
            actual = sha(content)
            text = content.decode("utf-8-sig")
            # Pinned license texts contain original form-feed page breaks.
            # Their bytes must match exactly. Only inspect new free-form text.
            if role not in NOTICE_FILES and (
                not text.strip() or re.search(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]", text)
            ):
                issues.add("missing-text")
            hashes = set(re.findall(r"(?<!\w)[a-f0-9]{40,64}(?!\w)", text))
            if role == "changes" and (BASE not in hashes or not has_date(text)):
                issues.add("change-reference")
            if role == "third-party" and "CC BY-SA 4.0" not in text:
                issues.add("attribution-reference")
            if role == "source-access" and not {BASE, PIN["index_sha256"]} <= hashes:
                issues.add("access-reference")
    if actual != item["sha256"]:
        issues.add("file-mismatch")


def verify(receipt, package, source=None):
    local_input(receipt)
    local_input(package)
    if not receipt.is_file() or receipt.stat().st_size > 2**21 or not package.is_file():
        raise ValueError("receipt-size")
    record = json.loads(receipt.read_text(encoding="utf-8-sig"), object_pairs_hook=unique)
    validate_record(record)
    issues = set()
    for field in ("commit", "tree", "index_sha256"):
        if record[field] != PIN[field]:
            issues.add("source-mismatch")
    manifest = record["files"]
    check_names(manifest)
    roles = collections.Counter(item["role"] for item in manifest.values())
    if any(roles[role] > 1 for role in REQUIRED):
        issues.add("ambiguous-role")
    if not REQUIRED.issubset(roles):
        issues.add("incomplete-roles")
    if any(item["review"] != "reviewed" for item in manifest.values()):
        issues.add("unreviewed-file")
    repo = repository(BASE)
    for item in manifest.values():
        path = NOTICE_FILES.get(item["role"])
        if path and repo["notices"][path] != item["sha256"]:
            issues.add("notice-mismatch")
    if package.stat().st_size > 2**31:
        raise ValueError("package-size")
    with package.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != record["package_sha256"]:
            issues.add("package-mismatch")
        with zipfile.ZipFile(stream) as archive:
            check_archive(archive)
            if set(archive.namelist()) != set(manifest):
                issues.add("file-list-mismatch")
            for name in set(archive.namelist()) & set(manifest):
                check_member(archive, name, manifest[name], issues)
    status = "mismatch" if issues else "matched-evidence-only"
    comparison = "not-provided"
    if source is not None:
        comparison = compare_source(BASE, source)
        if (comparison["missing"] or comparison["changed"] or comparison["extra_inputs"]
                or comparison["index_sha256"] != PIN["index_sha256"]):
            issues.add("source-files-mismatch")
    return {
        "distribution": "unverified", "issues": sorted(issues), "package": status,
        "source": comparison, "rebuild": "unverified", "owner_review": "unverified",
        "provenance": "unverified", "lff_unresolved_count": len(repo["lff_unresolved"]),
    }


def main(args):
    try:
        if args == ["--help"]:
            report = {"usage": [
                "repo COMMIT", "index COMMIT", "source COMMIT DIRECTORY",
                "registry COMMIT CRATE_CACHE", "git-deps COMMIT GIT_DB",
                "artifact BASE FILE EXPECTED_SHA256 [REBUILT_FILE]",
                "template BASE", "verify RECEIPT ZIP [SOURCE_DIRECTORY]",
            ], "base": BASE, "issue": ISSUE, "distribution": "unverified"}
        elif len(args) == 2 and args[0] == "repo":
            report = repository(args[1])
        elif args == ["template", BASE]:
            report = template()
        elif len(args) == 2 and args[0] == "index":
            report = source_index(args[1])
        elif len(args) == 3 and args[0] == "git-deps":
            report = git_dependencies(args[1], Path(args[2]))
        elif len(args) == 3 and args[0] == "registry":
            report = registry(args[1], Path(args[2]))
        elif len(args) == 3 and args[0] == "source":
            report = compare_source(args[1], Path(args[2]))
        elif len(args) in (4, 5) and args[0] == "artifact":
            report = artifact(*args[1:])
        elif len(args) in (3, 4) and args[0] == "verify":
            report = verify(*map(Path, args[1:]))
        else:
            raise ValueError("usage")
    except (OSError, ValueError, KeyError, StopIteration, subprocess.CalledProcessError,
            RecursionError, EOFError, tarfile.TarError, ET.ParseError, zipfile.BadZipFile,
            zlib.error, NotImplementedError):
        print(json.dumps({"distribution": "unverified", "error": "invalid-input"}))
        return 2
    print(json.dumps(report, sort_keys=True))
    mismatch = (report.get("missing") or report.get("changed") or report.get("issues")
                or report.get("extra_inputs")
                or report.get("artifact") == "mismatch"
                or report.get("rebuild_bytes") == "different")
    return int(bool(mismatch))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
