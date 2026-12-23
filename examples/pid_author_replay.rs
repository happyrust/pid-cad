//! Reproduce a one-label edit through promotion, CAD save, cold open and PID export.
//! Uses a fresh directory and never changes the input files. For use with approved fixtures.
use std::{fs, path::PathBuf};
use OpenCADStudio::io::{load_file, pid_convert::*};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1);
    let mut args = args.peekable();
    let working = args.peek().is_some_and(|v| v == "--working-copy");
    if working {
        args.next();
    }
    let usage="pid_author_replay [--working-copy] <input.dwg|input.dxf> <blank.pid> <symbols> <new-directory> <old-tag> <new-tag> [approved-receiver]";
    let file = PathBuf::from(args.next().ok_or(usage)?);
    let seed = PathBuf::from(args.next().ok_or(usage)?);
    let symbols = PathBuf::from(args.next().ok_or(usage)?);
    let route = PathBuf::from(args.next().ok_or(usage)?);
    let old = args.next().ok_or(usage)?.into_string().map_err(|_| usage)?;
    let new = args.next().ok_or(usage)?.into_string().map_err(|_| usage)?;
    let approved = args
        .next()
        .map(|s| s.into_string().map_err(|_| usage))
        .transpose()?;
    if old.trim().is_empty() || new.trim().is_empty() || old == new || args.next().is_some() {
        return Err(usage.into());
    }
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(usage)?
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "dwg" | "dxf") || !seed.is_file() || !symbols.is_dir() {
        return Err(usage.into());
    }
    let name = file.file_stem().and_then(|s| s.to_str()).ok_or(usage)?;
    let opt = ConvertOptions {
        reviewed_new_receiver: approved,
        seed_pid_path: Some(seed.to_string_lossy().into_owned()),
        sym_library_dir: Some(symbols.to_string_lossy().into_owned()),
        verify_plot_pdf: true,
        ..Default::default()
    };
    if working {
        let receipt = export_working_copy(&file, &route, &opt, &old, &new)?;
        let review = receipt
            .report
            .working_copy
            .as_ref()
            .ok_or("missing review report")?;
        println!(
            "{ext}: changed_labels=1 source_conflicts={} strict={} plot={} files={}",
            review.source_conflicts.len(),
            receipt.strict_checked,
            receipt.plot_checked,
            receipt.files.len()
        );
        return Ok(());
    }
    let mut doc = load_file(&file)?;
    let first = promote_sheet_to_author(&mut doc, &opt)?;
    let again = promote_sheet_to_author(&mut doc, &opt)?;
    if first.pipe_segments_promoted == 0 || again.newly_promoted != 0 {
        return Err("non-idempotent or empty promotion".into());
    }
    use OpenCADStudio::pid::PidAuthor;
    let candidates: Vec<_> = doc
        .model_space_entities()
        .filter_map(|e| {
            let h = e.common().handle;
            let a = PidAuthor::load(&doc, h)?;
            (a.tag == old || a.tag == new).then_some((h, a))
        })
        .collect();
    if candidates.len() != 1 || candidates[0].1.tag != old {
        return Err("need one source tag and no target tag".into());
    }
    let (h, mut a) = candidates.into_iter().next().ok_or(usage)?;
    let props: serde_json::Value = serde_json::from_str(&a.props)?;
    let label = props["_tag_handles"]
        .as_str()
        .ok_or("missing source tag text")?;
    let expected = u64::from_str_radix(label, 16)?;
    a.tag = new;
    a.tag_source = "manual".into();
    a.store(&mut doc, h);
    let changed = sync_paired_canvas_tag_texts(&mut doc);
    if changed.len() != 1 || changed[0].value() != expected {
        return Err(format!("unexpected label changes {changed:?}").into());
    }
    let _ = sync_author_after_edit(&mut doc);
    fs::create_dir(&route)?;
    let modified = route.join(format!("saved.{ext}"));
    OpenCADStudio::io::save_as_version(&doc, &modified, doc.version)
        .map_err(|e| format!("{e:?}"))?;
    let cold = load_file(&modified)?;
    if PidAuthor::load(&cold, h).is_none_or(|b| b.tag != a.tag) {
        return Err("edited tag lost on reopen".into());
    }
    let mut replay = opt.clone();
    replay.reviewed_new_receiver = None;
    let dual = save_author_document_to_dual(&cold, name, &replay)?;
    let bytes = dual.pid_bytes.as_ref().ok_or("missing PID")?;
    let out = route.join("out");
    fs::create_dir(&out)?;
    let check = verify_dual_bundle(
        &dual.report.doc_uid,
        &dual.publish.data_xml,
        bytes,
        Some(&out),
        name,
    )?;
    if !check.is_cross_file_and_a_valid() || !check.is_b_plot_valid() {
        return Err(format!("{check:?}").into());
    }
    fs::write(out.join(format!("{name}_Data.xml")), &dual.publish.data_xml)?;
    fs::write(out.join(format!("{name}_Meta.xml")), &dual.publish.meta_xml)?;
    fs::write(
        out.join(format!("{name}_Coverage.json")),
        &dual.publish.coverage_json,
    )?;
    println!(
        "{ext}: changed_labels={} {:?} {:?} {:?}",
        changed.len(),
        first,
        dual.report.piping_synthesis,
        check
    );
    Ok(())
}
