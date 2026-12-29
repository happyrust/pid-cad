//! #241 read-only, private pilot trace. Never exports or modifies the input CAD.
//! For "open", read the stored table without running recognition or promotion.
//! stdout contains private identities and coordinates. Keep it in isolated evidence.
use document::{Document, EntityType};
use serde_json::{json, Value};
use std::path::Path;
use OpenCADStudio::io::{load_file, pid_convert as convert};
use OpenCADStudio::pid::{topology::TopologyTable, PidAuthor};

fn snapshot(doc: &Document) -> Value {
    let mut lines = Vec::new();
    let mut authors = Vec::new();
    for entity in doc.model_space_entities() {
        let h = entity.common().handle;
        let id = format!("{:X}", h.value());
        if let Some(a) = PidAuthor::load(doc, h) {
            authors.push(json!({
                "handle":id, "type":a.type_code, "tag":a.tag, "source":a.tag_source,
                "role":a.topology, "owner":a.owner, "ports":a.ports,
            }));
        }
        if let EntityType::Line(line) = entity {
            lines.push(json!({
                "handle":id, "start":[line.start.x,line.start.y], "end":[line.end.x,line.end.y]
            }));
        }
    }
    json!({"lines":lines,"authors":authors,"table":TopologyTable::load(doc)})
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let usage = "pid_first_stage open <saved> | promote <cad> [<seed> <symbols> <receiver>] | pair <synthetic>";
    if !matches!(args.len(), 2 | 5) {
        return Err(usage.into());
    }
    let file = Path::new(&args[1]);
    let mut doc = load_file(file)?;
    if args[0] == "open" && args.len() == 2 {
        println!("{}", snapshot(&doc));
        return Ok(());
    }
    if args[0] == "pair" && args.len() == 2 {
        // Synthetic files only. Compare XML publication in memory, without a PID seed or CAD save.
        let options = convert::ConvertOptions::default();
        let raw = convert::recognise_sppid_sheet(
            &doc,
            convert::default_legend_class_map(),
            options.thresholds,
        );
        let (direct, report) = convert::convert_document_to_publish(&doc, "Synthetic", &options)?;
        convert::promote_sheet_to_author(&mut doc, &options)?;
        let promoted = snapshot(&doc);
        let author = convert::save_author_document_to_dual(&doc, "Synthetic", &options)?;
        println!(
            "{}",
            json!({
                "units_per_mm": raw.units_per_mm, "recognized": raw.pipe_segments, "symbols": raw.symbols,
                "direct":report.piping_synthesis, "author":author.report.piping_synthesis,
                "topology": promoted["table"], "direct_xml":std::str::from_utf8(&direct.data_xml)?,
                "author_xml":std::str::from_utf8(&author.publish.data_xml)?
            })
        );
        return Ok(());
    }
    if args[0] != "promote" {
        return Err(usage.into());
    }
    let mut options = convert::ConvertOptions::default();
    if args.len() == 5 {
        options.seed_pid_path = Some(args[2].to_str().ok_or(usage)?.into());
        options.sym_library_dir = Some(args[3].to_str().ok_or(usage)?.into());
        options.reviewed_new_receiver = Some(args[4].to_str().ok_or(usage)?.into());
    }
    let prior = snapshot(&doc);
    let rec = convert::recognise_sppid_sheet(
        &doc,
        convert::default_legend_class_map(),
        options.thresholds,
    );
    let first = convert::promote_sheet_to_author(&mut doc, &options)?;
    let fresh = snapshot(&doc);
    let again = convert::promote_sheet_to_author(&mut doc, &options)?;
    let repeat = snapshot(&doc);
    println!(
        "{}",
        json!({
            "before":prior, "recognized":rec.pipe_segments, "symbols":rec.symbols,
            "units_per_mm":rec.units_per_mm, "pipe_layers":options.pipe_layers,
            "reported":first.pipe_segments_promoted, "after":fresh, "repeat":repeat,
            "added_on_repeat":again.newly_promoted
        })
    );
    Ok(())
}
