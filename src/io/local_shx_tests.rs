use super::{font_repo::*, pdf_export::*};
use crate::entities::text_support::{resolve_text_style, text_local_bounds};
use crate::scene::text::shx;
use std::{fs, path::Path};

fn sample(width: u8) -> Vec<u8> {
    // One GB2312 glyph, U+4E2D, drawn in a 48-unit em.
    let mut b = shx::tests::bigfont_with(&[0xd6d0]);
    let slot = b"AutoCAD-86 bigfont 1.0\r\n\x1a".len() + 10 + 16;
    let off = u32::from_le_bytes(b[slot + 4..slot + 8].try_into().unwrap()) as usize;
    let half = width / 2;
    #[rustfmt::skip]
    let glyph = [
        0, 2, 8, 0, 12, 1, // move to bottom-left, pen down
        8, width, 0, 8, 0, 24, 8, width.wrapping_neg(), 0, 8, 0, 232,
        2, 8, half, 244, 1, 8, 0, 48, // centre stroke
        2, 8, half + 4, 208, 0,
    ];
    b.truncate(off);
    b[slot + 2..slot + 4].copy_from_slice(&(glyph.len() as u16).to_le_bytes());
    b.extend(glyph);
    b
}

fn primary(width: u8) -> Vec<u8> {
    let mut b = shx::tests::synthetic_shapes(&[0x41]);
    let length_offset = b"AutoCAD-86 shapes 1.0\r\n\x1a".len() + 6 + 4 + 2;
    let half = width / 2;
    #[rustfmt::skip]
    let glyph = [
        0, 8, half, 6, 8, half, 250, // two legs of A
        2, 8, (width * 3 / 4).wrapping_neg(), 3,
        1, 8, half, 0, 2, 8, width / 4 + 2, 253, 0,
    ];
    b.truncate(length_offset + 2 + 6);
    b[length_offset..length_offset + 2].copy_from_slice(&(glyph.len() as u16).to_le_bytes());
    b.extend(glyph);
    b
}

#[test]
fn local_shx_reopen() {
    // Isolate the process-wide folder settings and caches from parallel app tests.
    let out = std::env::var_os("AUTOPID_SHX_TEST_OUTPUT").filter(|s| !s.is_empty());
    if std::env::var("AUTOPID_SHX_CHILD").as_deref() != Ok("1") {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        if out.is_none() {
            command.env_remove("AUTOPID_SHX_TEST_OUTPUT");
        }
        let result = command
            .env("AUTOPID_SHX_CHILD", "1")
            .args([
                "--exact",
                "io::local_shx_tests::local_shx_reopen",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let root = out
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("ocs-shx-local-{}", std::process::id()))
        });
    fs::create_dir(&root).unwrap();
    let fonts = root.join("甲方");
    let support = root.join("support");
    for dir in [&fonts, &support] {
        fs::create_dir(dir).unwrap();
    }
    set_fonts_folder(Some(fonts.clone()));
    set_support_folder(Some(support.clone()));
    let file = "ocs296gb.shx";
    let data = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n0\nENDSEC\n\
                0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n70\n1\n\
                0\nSTYLE\n5\n45\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n2\nSHOP\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n10\n3\ntxt.shx\n4\nocs296gb.shx\n0\nENDTAB\n0\nENDSEC\n\
                0\nSECTION\n2\nENTITIES\n\
                0\nTEXT\n5\n46\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n10\n5\n20\n5\n30\n0\n40\n10\n1\nA中A\n7\nSHOP\n0\nENDSEC\n0\nEOF\n";

    let render = |tag: &str, doc: &document::Document| {
        use crate::scene::{
            pipeline::text_gpu::push_glyph_vertices,
            text::{glyph_quads::layout_glyph_quads, sdf_atlas},
            WireModel,
        };

        let style = doc.text_styles.get("SHOP").unwrap();
        assert_eq!(style.big_font_file, file);
        let missing = missing_shx_fonts(doc);
        let face = resolve_text_style("SHOP", doc).font_name;
        let t = doc
            .entities()
            .find_map(|e| match e {
                document::EntityType::Text(t) => Some(t),
                _ => None,
            })
            .unwrap();
        let placement = crate::entities::text::text_run_placement_at_scale(t, doc, 1.);
        assert_eq!(placement.value, "A中A");
        assert_eq!(placement.height, 10.);
        assert_eq!(placement.font, face);
        let bounds = text_local_bounds(&face, "A中A", 10., 1., 0.).unwrap();
        let path = font_file_path(
            file,
            doc.source_path
                .as_deref()
                .and_then(|p| Path::new(p).parent()),
        );
        println!(
            "{tag} missing={missing:?} ink={:?}..{:?} advance={}",
            bounds.ink_min, bounds.ink_max, bounds.advance
        );

        let mut atlas = sdf_atlas::text_atlas().lock().unwrap();
        let (quads, pen) = layout_glyph_quads(
            &mut atlas,
            placement.height,
            placement.rotation,
            placement.width_factor,
            placement.oblique_angle,
            1.,
            &face,
            false,
            &placement.value,
        );
        // Inspect the baked centre glyph too. The exporter reconstructs its
        // outline independently, so layout advance alone would miss a stale tile.
        if quads.len() == 3 {
            let tile = &quads[1];
            let tile_width =
                ((tile.uv_max[0] - tile.uv_min[0]) * atlas.width() as f32).round() as u32 + 1;
            println!("{tag} middle_tile_px={tile_width}");
        }
        drop(atlas);
        assert!(
            (pen - bounds.advance).abs() < 0.001,
            "{tag}: atlas {pen} vs layout {}",
            bounds.advance
        );
        let mut verts = Vec::new();
        push_glyph_vertices(
            &mut verts,
            &quads,
            [placement.origin[0], placement.origin[1], 0.],
            1.,
            [0., 0., 0., 1.],
            0.,
        );
        let wire = WireModel {
            text_verts: verts,
            ..WireModel::solid("t".into(), Vec::new(), WireModel::WHITE, false)
        };
        let page = PdfPageInput {
            content: PlotContent {
                wires: std::sync::Arc::new(vec![PlotWire {
                    wire,
                    draw_depth: 0.,
                }]),
                ..Default::default()
            },
            paper_w: 50.,
            paper_h: 20.,
            offset_x: 0.,
            offset_y: 0.,
            rotation_deg: 0,
            scale: 1.,
            clip: None,
            options: Default::default(),
            plot_style: None,
            geopdf: None,
        };
        export_pdf(&page, &root.join(format!("{tag}.pdf"))).unwrap();
        (page, path, missing, face, bounds.advance, quads.len())
    };
    let probe = |tag: &str, drawing: &Path, expected: Option<(&Path, u8)>| {
        let doc = super::load_file(drawing).unwrap();
        let (_, path, missing, face, _, count) = render(tag, &doc);
        let found = path.as_deref().map(Path::new);
        assert_eq!(missing.iter().any(|f| f == file), expected.is_none());
        if let Some((dir, width)) = expected {
            let target = dir.join(file);
            let Some(actual) = found else { return false };
            let Some((_, big)) = face.split_once(crate::scene::text::font_face::BIG_FONT_SEP)
            else {
                return false;
            };
            let Some(glyph) = shx::bigfont_glyph(big, '中') else {
                return false;
            };
            actual == target
                && face.contains(target.to_str().unwrap())
                && (glyph.advance - (width as f32 + 4.) * 9. / 48.).abs() < 0.001
                && count == 3
        } else {
            found.is_none()
        }
    };
    let sheet = |tag: &str| {
        let base = root.join(tag);
        fs::create_dir(&base).unwrap();
        let path = base.join("test.dxf");
        fs::write(&path, data).unwrap();
        path
    };
    let reopen = sheet("reopen");
    let mut results = vec![probe("missing", &reopen, None)];
    // Keep the old pages live: exporting one must not pick up a different
    // glyph through an atlas tile recycled for a reopened neighbour.
    let source = super::load_bytes("source.dxf", data.as_bytes().to_vec()).unwrap();
    let dwg = super::save_to_bytes(&source, "dwg", document::DxfVersion::AC1027).unwrap();
    for mode in ["file", "bytes", "dwg-file", "dwg-bytes"] {
        let folder = root.join(mode);
        fs::create_dir(&folder).unwrap();
        let (ext, input) = if mode.starts_with("dwg") {
            ("dwg", dwg.as_slice())
        } else {
            ("dxf", data.as_bytes())
        };
        let a = folder.join(format!("first.{ext}"));
        let b = folder.join(format!("second.{ext}"));
        fs::write(&a, input).unwrap();
        fs::write(&b, input).unwrap();
        let load = |path: &Path| {
            if mode.ends_with("bytes") {
                super::load_bytes_finalized(path, input.to_vec()).unwrap()
            } else {
                super::load_file(path).unwrap()
            }
        };
        let check = |tag: &str, doc: &document::Document, width: Option<u8>| {
            let (page, _, missing, face, advance, count) = render(&format!("{mode}-{tag}"), doc);
            assert_eq!(
                missing.iter().any(|f| f == file),
                width.is_none(),
                "{mode}-{tag}"
            );
            if let Some(w) = width {
                assert_eq!(count, 3, "{mode}-{tag}");
                // The wide glyph and the fallback have the same advance.
                // Require an actual GB glyph in addition to the width check.
                let (_, big) = face
                    .split_once(crate::scene::text::font_face::BIG_FONT_SEP)
                    .expect("expected the paired SHX face");
                assert!(shx::bigfont_glyph(big, '中').is_some(), "{mode}-{tag}");
                let expected = 20.0 + (f32::from(w) + 4.0) * 10.0 / 48.0;
                assert!(
                    (advance - expected).abs() < 0.001,
                    "{mode}-{tag}: {advance} vs {expected}"
                );
            }
            page
        };
        let absent = load(&a);
        let fallback_page = check("missing", &absent, None);
        let path = a.with_file_name(file);
        fs::write(&path, sample(20)).unwrap();
        let mut first = load(&a);
        let before = check("supplied", &first, Some(20));
        let mut second = load(&b);
        check("peer", &second, Some(20));
        // A miss is not a loaded revision. A later layout may now find it.
        check("supplied-redraw", &absent, Some(20));
        export_pdf(&fallback_page, &root.join(format!("{mode}-fallback.pdf"))).unwrap();
        // Ordinary opens can also materialize block markers. Drop all
        // entities from this snapshot to exercise an empty style preview.
        let mut empty = first.clone();
        let handles: Vec<_> = empty.entities().map(|e| e.common().handle).collect();
        for handle in handles {
            empty.remove_entity(handle).unwrap();
        }
        assert!(empty.entities().next().is_none());
        let original_face = resolve_text_style("SHOP", &empty).font_name;
        let replacement = sample(44);
        assert_eq!(replacement.len(), sample(20).len());
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, replacement).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        let reopened = load(&a);
        check("replaced", &reopened, Some(44));
        export_pdf(&before, &root.join(format!("{mode}-retained.pdf"))).unwrap();
        check("peer-redraw", &second, Some(20));
        check("first-redraw", &first, Some(20));
        // Copy-on-write access to an entity cannot change the drawing's font.
        let handle = second.entities().next().unwrap().common().handle;
        second.get_entity_mut(handle).unwrap();
        check("peer-edit", &second, Some(20));
        // Retain a snapshot so editing detaches the first entity, then open
        // another drawing before either edited document is laid out again.
        let snapshot = first.clone();
        let first_handle = first.entities().next().unwrap().common().handle;
        first.get_entity_mut(first_handle).unwrap();
        second.get_entity_mut(handle).unwrap();
        let another = load(&a);
        check("another", &another, Some(44));
        check("peer-after-open", &second, Some(20));
        check("first-edit", &first, Some(20));
        assert_eq!(resolve_text_style("SHOP", &empty).font_name, original_face);
        assert_eq!(resolve_text_style("SHOP", &first).font_name, original_face);
        assert_eq!(
            resolve_text_style("SHOP", &snapshot).font_name,
            original_face
        );
        check("edited-clone", &first.clone(), Some(20));
        check("peer-reopened", &load(&b), Some(44));
        fs::write(&path, sample(20)).unwrap();
        check("restored", &load(&a), Some(20));
        check("replaced-redraw", &reopened, Some(44));
    }
    // Same-path change of the Latin primary with the GB font untouched.
    let main = sheet("primary");
    fs::write(&main, data.replace("txt.shx", "ocs296latin.shx")).unwrap();
    let latin = main.with_file_name("ocs296latin.shx");
    fs::write(main.with_file_name(file), sample(20)).unwrap();
    fs::write(&latin, primary(4)).unwrap();
    let old = super::load_file(&main).unwrap();
    let (old_page, _, _, old_face, narrow, n) = render("latin-old", &old);
    assert_eq!(n, 3);
    fs::write(&latin, primary(8)).unwrap();
    let new = super::load_bytes_finalized(&main, fs::read(&main).unwrap()).unwrap();
    let (_, _, _, new_face, wide, n) = render("latin-new", &new);
    let (_, _, _, stable_face, stable_advance, _) =
        render("latin-unchanged", &super::load_file(&main).unwrap());
    assert_eq!((&new_face, wide), (&stable_face, stable_advance));
    assert_eq!(n, 3);
    assert_ne!(old_face, new_face);
    let saved = super::save_to_bytes(&new, "dxf", document::DxfVersion::AC1027).unwrap();
    let persisted = super::load_bytes("saved.dxf", saved).unwrap();
    let style = persisted.text_styles.get("SHOP").unwrap();
    assert_eq!(style.font_file, "ocs296latin.shx");
    assert_eq!(style.big_font_file, file);
    assert!((wide - narrow - 2. * 4. * 10. / 6.).abs() < 0.001);
    let (_, _, _, clone_face, again, _) = render("latin-clone", &old.clone());
    assert_eq!((old_face, narrow), (clone_face, again));
    export_pdf(&old_page, &root.join("latin-retained.pdf")).unwrap();
    // Corrupt and then repair the same file. A negative parse is not a
    // lasting answer for the replacement.
    let damaged = sheet("damaged");
    let damaged_shx = damaged.with_file_name(file);
    fs::write(&damaged_shx, b"not an SHX").unwrap();
    let (_, _, _, bad, _, _) = render("invalid", &super::load_file(&damaged).unwrap());
    assert!(!matches!(
        crate::scene::text::font_face::Face::resolve(&bad),
        crate::scene::text::font_face::Face::WithBig { .. }
    ));
    fs::write(&damaged_shx, sample(20)).unwrap();
    results.push(probe(
        "repaired",
        &damaged,
        Some((damaged.parent().unwrap(), 20)),
    ));
    fs::write(support.join(file), sample(20)).unwrap();
    results.push(probe(
        "support",
        &sheet("support_only"),
        Some((&support, 20)),
    ));
    fs::write(fonts.join(file), sample(28)).unwrap();
    let conflict = sheet("conflict");
    results.push(probe("configured", &conflict, Some((&fonts, 28))));
    let transmittal = sheet("transmittal");
    let package = transmittal.parent().unwrap().join("Fonts");
    fs::create_dir(&package).unwrap();
    fs::write(package.join(file), sample(36)).unwrap();
    results.push(probe("package", &transmittal, Some((&package, 36))));
    let local = sheet("local");
    for path in [&local, &conflict, &reopen] {
        fs::write(path.with_file_name(file), sample(44)).unwrap();
    }
    for (tag, path) in [
        ("drawing", &local),
        ("shadow", &conflict),
        ("reopened", &reopen),
    ] {
        results.push(probe(tag, path, Some((path.parent().unwrap(), 44))));
    }
    if out.is_none() {
        fs::remove_dir_all(root).unwrap();
    }
    assert!(results.iter().all(|v| *v), "{results:?}");
}
