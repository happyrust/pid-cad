//! Reproduce a one-label edit through promotion, CAD save, cold open and PID export.
//! Uses a fresh directory and never changes the input files. For use with approved fixtures.
use std::path::PathBuf;
use OpenCADStudio::io::pid_convert::{export_author_copy, export_working_copy, ConvertOptions};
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
    let opt = ConvertOptions {
        reviewed_new_receiver: approved,
        seed_pid_path: Some(seed.to_string_lossy().into_owned()),
        sym_library_dir: Some(symbols.to_string_lossy().into_owned()),
        verify_plot_pdf: true,
        ..Default::default()
    };
    let receipt = if working {
        export_working_copy(&file, &route, &opt, &old, &new)?
    } else {
        export_author_copy(&file, &route, &opt, &old, &new)?
    };
    let conflicts = match (working, receipt.report.working_copy.as_ref()) {
        (true, Some(review)) => review.source_conflicts.len(),
        (false, None) => 0,
        _ => return Err("unexpected review report".into()),
    };
    println!(
        "{ext}: changed_labels=1 source_conflicts={conflicts} strict={} plot={} files={}",
        receipt.strict_checked,
        receipt.plot_checked,
        receipt.files.len()
    );
    Ok(())
}
