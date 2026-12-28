//! #242 offline pilot probe. Exercise the unedited author path independently of a tag replay.
//! Only run on approved, isolated inputs. The output contains private drawing data.
use std::path::{Path, PathBuf};
use std::{env, fs};
use OpenCADStudio::io::pid_convert::{
    export_author_document_to_dir, promote_sheet_to_author, ConvertOptions,
};
use OpenCADStudio::io::{load_file, save_as_version};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if !matches!(args.len(), 4 | 5) {
        return Err(
            "usage: pid_first_promotion <cad> <blank.pid> <symbols> <new-dir> [reviewed-receiver]"
                .into(),
        );
    }
    let input = Path::new(&args[0]);
    let dest = PathBuf::from(&args[3]);
    let suffix = input
        .extension()
        .and_then(|s| s.to_str())
        .ok_or("CAD extension")?;
    let name = input
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("CAD name")?;
    if !matches!(suffix.to_ascii_lowercase().as_str(), "dxf" | "dwg")
        || !input.is_file()
        || !Path::new(&args[1]).is_file()
        || !Path::new(&args[2]).is_dir()
        || !dest.is_absolute()
        || dest.exists()
    {
        return Err("expected isolated CAD, blank seed, symbols and a fresh destination".into());
    }
    let mut opts = ConvertOptions {
        seed_pid_path: Some(args[1].to_str().ok_or("seed path")?.into()),
        sym_library_dir: Some(args[2].to_str().ok_or("symbols path")?.into()),
        reviewed_new_receiver: args.get(4).map(|v| v.to_string_lossy().into_owned()),
        verify_plot_pdf: true,
        ..Default::default()
    };
    let mut doc = load_file(input)?;
    let first = promote_sheet_to_author(&mut doc, &opts)?;
    if first.pipe_segments_promoted == 0 {
        return Err("no pipe segments promoted".into());
    }
    fs::create_dir(&dest)?;
    // The stored review must stand on its own on both saves.
    opts.reviewed_new_receiver = None;
    let emit = |document: &_, stage: &str| -> Result<(), Box<dyn std::error::Error>> {
        let out = dest.join(stage);
        fs::create_dir(&out)?;
        let report = export_author_document_to_dir(document, name, &out, &opts, true)?;
        fs::write(
            dest.join(format!("{stage}.json")),
            serde_json::to_vec(&report)?,
        )?;
        Ok(())
    };
    emit(&doc, "promoted")?;
    let mut repeat = doc.clone();
    let mut same = opts.clone();
    same.reviewed_new_receiver = args.get(4).map(|v| v.to_string_lossy().into_owned());
    let again = promote_sheet_to_author(&mut repeat, &same)?;
    if again.newly_promoted != 0 {
        return Err("repeat promotion changed the object count".into());
    }
    let saved = dest.join(format!("saved.{suffix}"));
    save_as_version(&doc, &saved, doc.version).map_err(|e| format!("{e:?}"))?;
    let cold = load_file(&saved)?;
    emit(&cold, "reopened")?;
    println!("two unedited author stages completed, repeat added zero objects");
    Ok(())
}
