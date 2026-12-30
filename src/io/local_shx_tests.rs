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

#[test]
fn local_shx_reopen() {
    // Isolate the process-wide folder settings and caches from parallel app tests.
    if std::env::var_os("AUTOPID_SHX_CHILD").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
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
    let out = std::env::var_os("AUTOPID_SHX_TEST_OUTPUT");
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

    let probe = |tag: &str, drawing: &Path, expected: Option<(&Path, u8)>| {
        use crate::scene::{
            pipeline::text_gpu::push_glyph_vertices,
            text::{glyph_quads::layout_glyph_quads, sdf_atlas},
            WireModel,
        };
        let doc = super::load_file(drawing).unwrap();
        let style = doc.text_styles.get("SHOP").unwrap();
        assert_eq!(style.big_font_file, file);
        let missing = missing_shx_fonts(&doc);
        let face = resolve_text_style("SHOP", &doc).font_name;
        let t = doc
            .entities()
            .find_map(|e| match e {
                document::EntityType::Text(t) => Some(t),
                _ => None,
            })
            .unwrap();
        let placement = crate::entities::text::text_run_placement_at_scale(t, &doc, 1.);
        assert_eq!(placement.value, "A中A");
        assert_eq!(placement.height, 10.);
        assert_eq!(placement.font, face);
        let bounds = text_local_bounds(&face, "A中A", 10., 1., 0.).unwrap();
        let path = font_file_path(file, drawing.parent());
        let found = path.as_deref().map(Path::new);
        println!(
            "{tag} missing={missing:?} found={found:?} face={face:?} ink={:?}..{:?} advance={}",
            bounds.ink_min, bounds.ink_max, bounds.advance
        );
        assert_eq!(missing.iter().any(|f| f == file), expected.is_none());
        let mut atlas = sdf_atlas::text_atlas().lock().unwrap();
        let (quads, _) = layout_glyph_quads(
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
        drop(atlas);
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
        if let Some((dir, width)) = expected {
            let target = dir.join(file);
            let Some(actual) = found else { return false };
            let Some(glyph) = shx::bigfont_glyph(actual.to_str().unwrap(), '中') else {
                return false;
            };
            println!("glyph advance={} quads={}", glyph.advance, quads.len());
            actual == target
                && face.contains(target.to_str().unwrap())
                && (glyph.advance - (width as f32 + 4.) * 9. / 48.).abs() < 0.001
                && quads.len() == 3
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
