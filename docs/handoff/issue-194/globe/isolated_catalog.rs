//! Run on a clean, disposable PID-CAD test tree only.
//! Public library API + explicitly synthetic geometry; no native symbol assets.
use document::{types::Vector3, EntityType};
use serde_json::{json, Value};
use OpenCADStudio::{
    pid::symbols::{block_name, insert_symbol, placed_ports, SymbolLibrary},
    scene::Scene,
};

fn library_wire() -> Value {
    // Deliberately asymmetric test points on a single helper stroke. NOT valve geometry.
    let d = |id: &str, span: i32| {
        json!({
            "id": id, "label": format!("SYNTHETIC-{id}"),
            "geometry":[{"kind":"line","from":[-1,0],"to":[span,0]}],
            "ports":[{"name":"p1","at":[-1,0],"type":"equal","direction":"bidir"},
                     {"name":"p2","at":[span,0],"type":"equal","direction":"bidir"}]
        })
    };
    json!({
        "standard":"OFFLINE_SYNTHETIC_194",
        "categories":[{"id":"test194","label":"synthetic only",
          "symbols":[d("fixture_a",2),d("fixture_b",4)]}],
        "symbol_type_map":[{"symbol":"PID_SYM_test194_fixture_a","types":["TEST194"]},
                           {"symbol":"PID_SYM_test194_fixture_b","types":["TEST194"]}]
    })
}

#[test]
fn separate_presets_keep_builtin_unchanged() {
    let original = SymbolLibrary::builtin();
    let before = original.block_names();
    let news = SymbolLibrary::load(&library_wire().to_string()).unwrap();
    assert_eq!(news.block_names().len(), 2);
    assert!(news.block_names().iter().all(|name| !before.contains(name)));
    assert_eq!(SymbolLibrary::builtin().block_names(), before);
}

#[test]
fn metadata_and_geometry_on_isolated_insert() {
    let lib = SymbolLibrary::load(&library_wire().to_string()).unwrap();
    let mut scene = Scene::new();
    let cases: [(&str, f64, f64); 5] = [
        ("fixture_a", 0., 2.),
        ("fixture_a", 180., 2.),
        ("fixture_a", 270., 2.),
        ("fixture_b", 0., 4.),
        ("fixture_b", 270., 4.),
    ];
    for (i, (id, deg, j)) in cases.iter().copied().enumerate() {
        let block = block_name("test194", id);
        let x = 23. + i as f64 * 12.;
        let y = 17.;
        let handle = insert_symbol(
            &mut scene,
            &lib,
            &block,
            Vector3::new(x, y, 0.),
            1.,
            deg.to_radians(),
            "TEST194",
        )
        .unwrap();
        let Some(EntityType::Insert(inst)) = scene.document.get_entity(handle) else {
            panic!("missing INSERT")
        };
        let world = placed_ports(&scene.document, inst);
        let expected = match deg as i32 {
            0 => [(x - 1., y), (x + j, y)],
            180 => [(x + 1., y), (x - j, y)],
            270 => [(x, y + 1.), (x, y - j)],
            _ => unreachable!(),
        };
        assert_eq!(world.len(), 2);
        for (p, q) in world.iter().zip(expected) {
            assert!((p.0 - q.0).abs() < 1e-9 && (p.1 - q.1).abs() < 1e-9);
        }
        assert_eq!(lib.symbol_ports(&block), vec!["p1", "p2"]);
        assert_eq!(lib.symbol_instance_count(&scene.document), i + 1);
    }
}

#[test]
fn reject_bad_library_and_bad_insertion_without_changes() {
    for field in ["duplicate", "empty", "wrong_mapping"] {
        let mut bad = library_wire();
        let a = &mut bad["categories"][0]["symbols"][0];
        if field == "duplicate" {
            a["ports"][1]["name"] = json!("p1");
        }
        if field == "empty" {
            a["geometry"] = json!([]);
        }
        if field == "wrong_mapping" {
            bad["symbol_type_map"][0]["symbol"] = json!("unknown");
        }
        assert!(SymbolLibrary::load(&bad.to_string()).is_err());
    }
    let lib = SymbolLibrary::load(&library_wire().to_string()).unwrap();
    let mut scene = Scene::new();
    let before = scene.document.entities().count();
    for (name, ty) in [
        ("PID_SYM_test194_fixture_a", "OTHER"),
        ("PID_SYM_test194_absent", "TEST194"),
    ] {
        assert!(insert_symbol(&mut scene, &lib, name, Vector3::ZERO, 1., 0., ty).is_err());
        assert_eq!(scene.document.entities().count(), before);
    }
}
