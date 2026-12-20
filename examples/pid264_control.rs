//! Private diagnostic for #264. Compare automatic synchronization against an unedited control.
//! A baseline that changes unrelated labels remains a failed single-edit test.
use std::{fs, path::PathBuf};
use OpenCADStudio::io::{load_file, pid_convert::*};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage="pid264_control <input.dwg|input.dxf> <blank.pid> <symbols> <new-directory> <old-tag> <new-tag> [approved-receiver]";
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
    let mut control = doc.clone();
    let baseline = sync_paired_canvas_tag_texts(&mut control);
    let props: serde_json::Value = serde_json::from_str(&a.props)?;
    let label = props["_tag_handles"]
        .as_str()
        .ok_or("missing source tag text")?;
    let expected = u64::from_str_radix(label, 16)?;
    a.tag = new;
    a.tag_source = "manual".into();
    a.store(&mut doc, h);
    let changed = sync_paired_canvas_tag_texts(&mut doc);
    let mut extra: Vec<_> = changed
        .iter()
        .copied()
        .filter(|p| p.value() != expected)
        .map(|p| p.value())
        .collect();
    let mut prior: Vec<_> = baseline.iter().map(|p| p.value()).collect();
    prior.sort_unstable();
    extra.sort_unstable();
    if prior != extra || changed.len() != prior.len() + 1 {
        return Err("unexplained label changes".into());
    }
    if !sync_paired_canvas_tag_texts(&mut doc).is_empty()
        || !sync_paired_canvas_tag_texts(&mut control).is_empty()
    {
        return Err("label synchronization was not idempotent".into());
    }
    println!("CONTROL unexpected_labels={} delta=1 repeat=0", prior.len());
    let _ = sync_author_after_edit(&mut doc);
    fs::create_dir(&route)?;
    let modified = route.join(format!("saved.{ext}"));
    OpenCADStudio::io::save_as_version(&doc, &modified, document::DxfVersion::AC1032)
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
