//! #264 F2 synthetic-only stage probe. No plant, symbol library, edits or PID seed.
//! Read and write only new test destinations. Use another process for the cold read.
use document::{Document, EntityType};
use serde_json::{json, Value};
use std::path::Path;
use std::{env, fs};
use OpenCADStudio::io::{load_file, pid_convert as convert, save_as_version};
use OpenCADStudio::pid::{graph_data, topology::TopologyTable, PidAuthor};

fn snapshot(doc: &Document) -> Result<Value, String> {
    let mut authors = Vec::new();
    let mut lines = Vec::new();
    for entity in doc.model_space_entities() {
        let handle = entity.common().handle;
        let key = format!("{:X}", handle.value());
        if let Some(a) = PidAuthor::load(doc, handle) {
            authors.push(json!({
                "handle":key, "type":a.type_code, "role":a.topology, "owner":a.owner,
                "ports":a.ports, "source":a.tag_source, "tag":a.tag, "props":a.props,
            }));
        }
        if let EntityType::Line(line) = entity {
            lines.push(json!({
                "handle":key, "start":[line.start.x,line.start.y], "end":[line.end.x,line.end.y]
            }));
        }
    }
    let table = TopologyTable::load(doc);
    let stored = graph_data::load_reporting(doc, graph_data::PID_AUTHOR_TOPOLOGY);
    if let Some(record) = &stored {
        if !record.unreadable.is_empty()
            || record.items.len() != 1
            || record.items[0] != serde_json::to_value(&table).map_err(|e| e.to_string())?
        {
            return Err("invalid or lossy author graph".into());
        }
    }
    Ok(json!({"table":table, "authors":authors, "lines":lines, "stored":stored.is_some()}))
}

fn publication(doc: &Document, opts: &convert::ConvertOptions) -> Result<Value, String> {
    let out = convert::save_author_document_to_dual(doc, "Synthetic", opts)?;
    let xml = std::str::from_utf8(&out.publish.data_xml).map_err(|e| e.to_string())?;
    Ok(json!({"xml":xml,"counts":out.report.piping_synthesis}))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "pid264_stages capture <case.dxf> <new-directory> | open <saved.dxf|saved.dwg>";
    let capture = args.len() == 3 && args[0] == "capture";
    if !(capture || args.len() == 2 && args[0] == "open") {
        return Err(usage.into());
    }
    let input = Path::new(&args[1]);
    let name = input.file_name().and_then(|v| v.to_str()).ok_or(usage)?;
    if !input.is_absolute()
        || !input.is_file()
        || input.symlink_metadata()?.file_type().is_symlink()
        || input.metadata()?.len() > 1024 * 1024
        || if capture {
            name != "case.dxf"
        } else {
            !matches!(name, "saved.dxf" | "saved.dwg")
        }
    {
        return Err(usage.into());
    }
    let mut doc = load_file(input)?;
    let opts = convert::ConvertOptions::default();
    let before = snapshot(&doc)?;
    let pid = std::process::id();
    if !capture {
        if before["stored"] != true {
            return Err("missing stored topology on reopen".into());
        }
        let output = publication(&doc, &opts)?;
        println!("{}", json!({"pid":pid,"opened":before,"output":output}));
        return Ok(());
    }
    let dest = Path::new(&args[2]);
    if !dest.is_absolute()
        || dest.try_exists()?
        || before["stored"] != false
        || before["authors"] != json!([])
    {
        return Err(usage.into());
    }
    let recognition =
        convert::recognise_sppid_sheet(&doc, convert::default_legend_class_map(), opts.thresholds);
    let (direct, report) = convert::convert_document_to_publish(&doc, "Synthetic", &opts)?;
    let first = convert::promote_sheet_to_author(&mut doc, &opts)?;
    let promoted = snapshot(&doc)?;
    let mut repeated = doc.clone();
    let again = convert::promote_sheet_to_author(&mut repeated, &opts)?;
    let repeat = snapshot(&repeated)?;
    let published = publication(&doc, &opts)?;
    let presave = snapshot(&doc)?;
    if presave["stored"] != true || presave != promoted {
        return Err("no topology or publication changed in-memory author records".into());
    }
    fs::create_dir(dest)?;
    for extension in ["dxf", "dwg"] {
        let path = dest.join(format!("saved.{extension}"));
        save_as_version(&doc, &path, doc.version).map_err(|e| format!("{e:?}"))?;
        if snapshot(&doc)? != presave {
            return Err("save changed the original document".into());
        }
    }
    println!(
        "{}",
        json!({
            "pid":pid,"before":before,"recognized":recognition.pipe_segments,
            "symbols":recognition.symbols,"units_per_mm":recognition.units_per_mm,
            "pipe_layers":opts.pipe_layers,"reported":first.pipe_segments_promoted,
            "after":promoted,"repeat":repeat,"added_on_repeat":again.newly_promoted,
            "direct":{"xml":std::str::from_utf8(&direct.data_xml)?,"counts":report.piping_synthesis},
            "published":published,"presave":presave,
        })
    );
    Ok(())
}
