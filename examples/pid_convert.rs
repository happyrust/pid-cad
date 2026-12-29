//! Headless single-sheet and batch DWG/DXF-to-SmartPlant publish XML + `.pid`
//! dual converter (`L4-6` / `L5-6` / `L5-8` / `L6-1` / `#127` / `#130`).
//!
//! ```text
//! cargo run --example pid_convert -- <input.dxf|input.dwg|dir> --out <dir>
//!     [--plant NAME]              Plant name in Container header (default: P01)
//!     [--seed-pid PATH_OR_ZIP]    Blank .pid seed, RefData~*.zip, or zip::entry for dual output
//!     [--sym-dir DIR]             Optional Ref/Symbols root for cloning real .sym JSite bodies
//!     [--class-map FILE]          Optional external SPPID class-map JSON override (#117 / #137)
//!     [--external-props FILE]     Optional external Equipment/Line schedule (.xlsx/.csv/.tsv/.json, #145)
//!     [--reviewed-new-receiver TAG]   Explicit single-drawing decision for a new pig receiver
//!     [--verify-plot]             Also run b-level CAD reload + pid-plot PDF export (<stem>.pidplot.pdf)
//!     [--summary-json FILE]       Technical receipt only, never a handover approval
//!     [--export-package DIR]      Requires authenticated cross-revision ownership
//!     [--strict-gate]             Apply engineering gates to --export-package
//! ```

use std::path::PathBuf;

use OpenCADStudio::io::pid_convert::{
    convert_path_to_dir, diff_pid_files, export_handover_package_from_path,
    extract_bom_from_receipt, extract_cause_effect_from_path, extract_drawing_index_from_path,
    extract_equipment_from_path, extract_hazop_from_path, extract_insulation_from_path,
    extract_io_list_from_path, extract_lines_from_path, extract_loops_from_receipt,
    extract_nozzles_from_path, extract_relief_from_path, extract_specialties_from_path,
    extract_tie_ins_from_path, extract_utilities_from_path, extract_valves_from_path,
    preflight_conversion_files, save_cad_file_as_binary_dwg, verify_batch_dir_strict,
    write_bom_schedule_file, write_new_output, write_pid_cause_effect_file, write_pid_diff_file,
    write_pid_drawing_index_file, write_pid_equipment_file, write_pid_hazop_file,
    write_pid_insulation_file, write_pid_io_list_file, write_pid_line_list_file,
    write_pid_loops_file, write_pid_nozzle_file, write_pid_relief_file, write_pid_specialty_file,
    write_pid_tie_in_file, write_pid_utility_file, write_pid_valve_file, ConvertOptions,
    PackageOptions,
};

struct CliArgs {
    sheet_workspace: Option<PathBuf>,
    process_only: bool,
    prepare_only: bool,
    derived_dxf: bool,
    input: PathBuf,
    out_dir: Option<PathBuf>,
    diff_with: Option<PathBuf>,
    diff_out: Option<PathBuf>,
    plant: String,
    seed_pid: Option<String>,
    sym_dir: Option<String>,
    class_map: Option<String>,
    external_props: Option<String>,
    reviewed_new_receiver: Option<String>,
    export_schedule: Option<PathBuf>,
    export_loops: Option<PathBuf>,
    export_hazop: Option<PathBuf>,
    export_utilities: Option<PathBuf>,
    export_valves: Option<PathBuf>,
    export_nozzles: Option<PathBuf>,
    export_index: Option<PathBuf>,
    export_specialties: Option<PathBuf>,
    export_lines: Option<PathBuf>,
    export_equipment: Option<PathBuf>,
    export_relief: Option<PathBuf>,
    export_cause_effect: Option<PathBuf>,
    export_io: Option<PathBuf>,
    export_tieins: Option<PathBuf>,
    export_insulation: Option<PathBuf>,
    export_package: Option<PathBuf>,
    strict_gate: bool,
    save_dwg: Option<PathBuf>,
    verify_plot: bool,
    summary_json: Option<PathBuf>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut split_sheets = false;
    let mut sheet_workspace = None;
    let mut process_only = false;
    let mut prepare_only = false;
    let mut derived_dxf = false;
    let mut input: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut plant = "P01".to_string();
    let mut seed_pid: Option<String> = None;
    let mut sym_dir: Option<String> = None;
    let mut class_map: Option<String> = None;
    let mut external_props: Option<String> = None;
    let mut reviewed_new_receiver = None;
    let mut export_schedule: Option<PathBuf> = None;
    let mut export_loops: Option<PathBuf> = None;
    let mut export_hazop: Option<PathBuf> = None;
    let mut export_utilities: Option<PathBuf> = None;
    let mut export_valves: Option<PathBuf> = None;
    let mut export_nozzles: Option<PathBuf> = None;
    let mut export_index: Option<PathBuf> = None;
    let mut export_specialties: Option<PathBuf> = None;
    let mut export_lines: Option<PathBuf> = None;
    let mut export_equipment: Option<PathBuf> = None;
    let mut export_relief: Option<PathBuf> = None;
    let mut export_cause_effect: Option<PathBuf> = None;
    let mut export_io: Option<PathBuf> = None;
    let mut export_tieins: Option<PathBuf> = None;
    let mut export_insulation: Option<PathBuf> = None;
    let mut export_package: Option<PathBuf> = None;
    let mut strict_gate = false;
    let mut save_dwg: Option<PathBuf> = None;
    let mut verify_plot = false;
    let mut summary_json: Option<PathBuf> = None;
    let mut diff_with: Option<PathBuf> = None;
    let mut diff_out: Option<PathBuf> = None;

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        if arg == "--split-sheets" {
            if split_sheets {
                return Err("duplicate --split-sheets".into());
            }
            split_sheets = true;
            continue;
        }
        if arg == "--process-only" {
            process_only = true;
            continue;
        }
        if arg == "--prepare-only" {
            prepare_only = true;
            continue;
        }
        if arg == "--derived-dxf" {
            derived_dxf = true;
            continue;
        }
        if arg == "--sheet-workspace" {
            if sheet_workspace.is_some() {
                return Err("duplicate --sheet-workspace".into());
            }
            sheet_workspace = Some(PathBuf::from(
                it.next()
                    .ok_or("--sheet-workspace requires a new directory")?,
            ));
            continue;
        }
        match arg.as_str() {
            "--out" => {
                out_dir = Some(PathBuf::from(
                    it.next().ok_or("--out requires a directory")?,
                ));
            }
            "--plant" => {
                plant = it.next().ok_or("--plant requires a value")?;
            }
            "--seed-pid" => {
                seed_pid = Some(it.next().ok_or("--seed-pid requires a path or zip spec")?);
            }
            "--sym-dir" => {
                sym_dir = Some(it.next().ok_or("--sym-dir requires a directory")?);
            }
            "--class-map" => {
                class_map = Some(it.next().ok_or("--class-map requires a JSON file path")?);
            }
            "--reviewed-new-receiver" => {
                let value = it.next().ok_or("--reviewed-new-receiver requires a tag")?;
                if value.starts_with('-')
                    || value.trim().is_empty()
                    || reviewed_new_receiver.replace(value).is_some()
                {
                    return Err("expected one reviewed receiver tag".into());
                }
            }
            "--external-props" => {
                external_props = Some(it.next().ok_or(
                    "--external-props requires a schedule file path (.xlsx/.csv/.tsv/.json)",
                )?);
            }
            "--export-schedule" => {
                export_schedule = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-schedule requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-loops" => {
                export_loops = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-loops requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-hazop" => {
                export_hazop = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-hazop requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-utilities" => {
                export_utilities = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-utilities requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-valves" => {
                export_valves = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-valves requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-nozzles" => {
                export_nozzles = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-nozzles requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-index" => {
                export_index = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-index requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-specialties" => {
                export_specialties = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-specialties requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-lines" => {
                export_lines = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-lines requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-equipment" => {
                export_equipment = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-equipment requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-relief" => {
                export_relief = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-relief requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-cause-effect" => {
                export_cause_effect = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-cause-effect requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-io" => {
                export_io = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-io requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-tieins" => {
                export_tieins = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-tieins requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-insulation" => {
                export_insulation = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-insulation requires an output path (.csv/.tsv/.json)")?,
                ));
            }
            "--export-package" => {
                export_package = Some(PathBuf::from(
                    it.next()
                        .ok_or("--export-package requires an output directory")?,
                ));
            }
            "--strict-gate" => {
                strict_gate = true;
            }
            "--save-dwg" => {
                save_dwg = Some(PathBuf::from(
                    it.next().ok_or("--save-dwg requires an output .dwg path")?,
                ));
            }
            "--verify-plot" => {
                verify_plot = true;
            }
            "--summary-json" => {
                summary_json = Some(PathBuf::from(
                    it.next().ok_or("--summary-json requires a file path")?,
                ));
            }
            "--diff-with" => {
                diff_with = Some(PathBuf::from(
                    it.next()
                        .ok_or("--diff-with requires a baseline CAD/PID file path")?,
                ));
            }
            "--diff-out" => {
                diff_out = Some(PathBuf::from(
                    it.next()
                        .ok_or("--diff-out requires an output .json/.csv/.tsv path")?,
                ));
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option '{other}'"));
            }
            other => {
                if input.is_some() {
                    return Err(format!("unexpected positional argument '{other}'"));
                }
                input = Some(PathBuf::from(other));
            }
        }
    }

    let input = input.ok_or(
        "usage: pid_convert <input.dxf|input.dwg|dir> --out <dir> [--plant NAME] [--seed-pid PATH_OR_ZIP] [--sym-dir DIR] [--verify-plot] [--summary-json FILE]",
    )?;
    if out_dir.is_none()
        && diff_with.is_none()
        && export_package.is_none()
        && export_hazop.is_none()
        && export_utilities.is_none()
        && export_valves.is_none()
        && export_nozzles.is_none()
        && export_index.is_none()
        && export_specialties.is_none()
        && export_lines.is_none()
        && export_equipment.is_none()
        && export_relief.is_none()
        && export_cause_effect.is_none()
        && export_io.is_none()
        && export_tieins.is_none()
        && export_insulation.is_none()
    {
        return Err(
            "--out <dir> (or --diff-with <baseline> or --export-package <dir>) is required"
                .to_string(),
        );
    }
    if strict_gate && export_package.is_none() {
        return Err("--strict-gate requires --export-package".into());
    }
    if reviewed_new_receiver.is_some()
        && (!input.is_file()
            || external_props.is_some()
            || seed_pid.is_none()
            || sym_dir.is_none()
            || save_dwg.is_some()
            || diff_with.is_some()
            || export_package.is_some()
            || out_dir.is_none())
    {
        return Err("reviewed receiver requires one CAD file, --out, --sym-dir and --seed-pid without auxiliary inputs".into());
    }
    if split_sheets != sheet_workspace.is_some()
        || (!split_sheets && (process_only || prepare_only || derived_dxf))
    {
        return Err("use --split-sheets --sheet-workspace NEW_DIR [--process-only] [--derived-dxf] [--prepare-only]".into());
    }
    if split_sheets
        && (out_dir.is_none()
            || reviewed_new_receiver.is_some()
            || save_dwg.is_some()
            || diff_with.is_some()
            || export_package.is_some())
    {
        return Err("sheet splitting requires --out and does not support reviewed receiver, save or diff modes".into());
    }
    Ok(CliArgs {
        sheet_workspace,
        process_only,
        prepare_only,
        derived_dxf,
        input,
        out_dir,
        diff_with,
        diff_out,
        plant,
        seed_pid,
        sym_dir,
        class_map,
        external_props,
        reviewed_new_receiver,
        export_schedule,
        export_loops,
        export_hazop,
        export_utilities,
        export_valves,
        export_nozzles,
        export_index,
        export_specialties,
        export_lines,
        export_equipment,
        export_relief,
        export_cause_effect,
        export_io,
        export_tieins,
        export_insulation,
        export_package,
        strict_gate,
        save_dwg,
        verify_plot,
        summary_json,
    })
}

fn main() {
    let mut args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(2);
        }
    };

    let opts = ConvertOptions {
        plant: args.plant,
        seed_pid_path: args.seed_pid,
        sym_library_dir: args.sym_dir,
        class_map_path: args.class_map,
        external_props_path: args.external_props,
        reviewed_new_receiver: args.reviewed_new_receiver,
        verify_plot_pdf: args.verify_plot,
        ..Default::default()
    };

    let auxiliary: Vec<_> = [
        &args.summary_json,
        &args.export_index,
        &args.diff_out,
        &args.export_schedule,
        &args.export_loops,
        &args.export_hazop,
        &args.export_utilities,
        &args.export_valves,
        &args.export_nozzles,
        &args.export_specialties,
        &args.export_lines,
        &args.export_equipment,
        &args.export_relief,
        &args.export_cause_effect,
        &args.export_io,
        &args.export_tieins,
        &args.export_insulation,
    ]
    .into_iter()
    .filter_map(|x| x.as_deref())
    .collect();
    if opts.reviewed_new_receiver.is_some()
        && auxiliary.len() > usize::from(args.summary_json.is_some())
    {
        eprintln!("error: reviewed receiver only supports a single paired output and its summary");
        std::process::exit(2);
    }
    if (args.summary_json.is_some()
        || args.export_schedule.is_some()
        || args.export_loops.is_some())
        && args.out_dir.is_none()
    {
        eprintln!("error: summary, schedule and loops require --out");
        std::process::exit(2);
    }
    if args.diff_out.is_some() && args.diff_with.is_none() {
        eprintln!("error: --diff-out requires --diff-with");
        std::process::exit(2);
    }
    if let Some(work) = args.sheet_workspace.as_ref() {
        if auxiliary.len() > usize::from(args.summary_json.is_some())
            || (args.prepare_only && args.summary_json.is_some())
        {
            eprintln!("error: auxiliary exports must be run on prepared drawings");
            std::process::exit(2);
        }
        let result = (|| -> Result<PathBuf, String> {
            use OpenCADStudio::io::pid_convert::sheet_split;
            let files = sheet_split::inputs(&args.input)?;
            let abs = std::path::absolute(work).map_err(|e| e.to_string())?;
            if args.input.is_dir()
                && abs.starts_with(std::path::absolute(&args.input).map_err(|e| e.to_string())?)
            {
                return Err("workspace must be outside the input directory".into());
            }
            let set =
                sheet_split::prepare(&files, work, args.process_only, args.derived_dxf, || Ok(()))?;
            println!(
                "sheets={} excluded={} warnings={} manifest={}",
                set.paths.len(),
                set.excluded,
                set.warnings,
                set.manifest.display()
            );
            Ok(work.join("drawings"))
        })();
        match result {
            Ok(path) => args.input = path,
            Err(err) => {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
        }
        if args.prepare_only {
            return;
        }
    }
    if let Err(err) = preflight_conversion_files(
        &args.input,
        args.save_dwg.as_deref(),
        args.out_dir.as_deref(),
        &opts,
        &auxiliary,
        args.export_package.as_deref(),
    ) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
    let effective_input = if let Some(ref dwg_out) = args.save_dwg {
        if let Err(err) = write_new_output(dwg_out, |p| save_cad_file_as_binary_dwg(&args.input, p))
        {
            eprintln!("error: save-dwg failed: {err}");
            std::process::exit(1);
        }
        dwg_out.clone()
    } else {
        args.input.clone()
    };

    if let Some(ref ins_out) = args.export_insulation {
        match extract_insulation_from_path(&effective_input).and_then(|rep| {
            write_new_output(ins_out, |p| write_pid_insulation_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_insulation: sheets={} scanned_lines={} insulated={} traced={} hot={} cold={} personal={} valve_boxes={} mto_groups={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_pipelines_scanned,
                    rep.summary.insulated_pipelines_count,
                    rep.summary.heat_traced_pipelines_count,
                    rep.summary.hot_insulation_count,
                    rep.summary.cold_insulation_count,
                    rep.summary.personnel_protection_count,
                    rep.summary.total_insulated_valve_boxes,
                    rep.summary.mto_groups_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                    && args.export_lines.is_none()
                    && args.export_equipment.is_none()
                    && args.export_relief.is_none()
                    && args.export_cause_effect.is_none()
                    && args.export_io.is_none()
                    && args.export_tieins.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-insulation failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref ti_out) = args.export_tieins {
        match extract_tie_ins_from_path(&effective_input).and_then(|rep| {
            write_new_output(ti_out, |p| write_pid_tie_in_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_tiein: sheets={} total={} explicit={} bl_opc={} dbb_ready={} single_valve={} hazards={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_tie_ins,
                    rep.summary.explicit_callouts_count,
                    rep.summary.battery_limit_opc_count,
                    rep.summary.dbb_or_blind_ready_count,
                    rep.summary.single_valve_count,
                    rep.summary.unisolated_hazard_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                    && args.export_lines.is_none()
                    && args.export_equipment.is_none()
                    && args.export_relief.is_none()
                    && args.export_cause_effect.is_none()
                    && args.export_io.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-tieins failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref io_out) = args.export_io {
        match extract_io_list_from_path(&effective_input).and_then(|rep| {
            write_new_output(io_out, |p| write_pid_io_list_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_io: sheets={} items={} dcs_hw={} dcs_spare={} sis_hw={} sis_spare={} local={} soft={} unconnected={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_items,
                    rep.summary.dcs_total_hw,
                    rep.summary.dcs_with_20pct_spare,
                    rep.summary.sis_total_hw,
                    rep.summary.sis_with_20pct_spare,
                    rep.summary.local_gauges_count,
                    rep.summary.soft_functions_count,
                    rep.summary.unconnected_field_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                    && args.export_lines.is_none()
                    && args.export_equipment.is_none()
                    && args.export_relief.is_none()
                    && args.export_cause_effect.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-io failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref ce_out) = args.export_cause_effect {
        match extract_cause_effect_from_path(&effective_input).and_then(|rep| {
            write_new_output(ce_out, |p| write_pid_cause_effect_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_cause_effect: sheets={} interlocks={} multi_sheet={} complete={} missing_actuator={} orphan_actuator={} causes={} actuators={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_interlocks,
                    rep.summary.multi_sheet_interlocks,
                    rep.summary.complete_count,
                    rep.summary.missing_actuator_count,
                    rep.summary.orphan_actuator_count,
                    rep.summary.total_cause_sensors,
                    rep.summary.total_trip_actuators,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                    && args.export_lines.is_none()
                    && args.export_equipment.is_none()
                    && args.export_relief.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-cause-effect failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref rl_out) = args.export_relief {
        match extract_relief_from_path(&effective_input).and_then(|rep| {
            write_new_output(rl_out, |p| write_pid_relief_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_relief: sheets={} total={} psv={} pse={} breather={} bdv={} flare={} atm={} compliant={} unsealed_violations={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_devices,
                    rep.summary.safety_valves_count,
                    rep.summary.rupture_discs_count,
                    rep.summary.breather_valves_count,
                    rep.summary.blowdown_valves_count,
                    rep.summary.flare_discharges,
                    rep.summary.atmosphere_discharges,
                    rep.summary.compliant_count,
                    rep.summary.unsealed_valve_violations,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                    && args.export_lines.is_none()
                    && args.export_equipment.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-relief failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref eq_out) = args.export_equipment {
        match extract_equipment_from_path(&effective_input).and_then(|rep| {
            write_new_output(eq_out, |p| write_pid_equipment_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_equipment: sheets={} total={} vessels={} rotating={} exchangers={} tanks={} misc={} untagged={} duplicates={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_equipment,
                    rep.summary.vessels_count,
                    rep.summary.rotating_count,
                    rep.summary.heat_transfer_count,
                    rep.summary.tanks_count,
                    rep.summary.package_misc_count,
                    rep.summary.untagged_count,
                    rep.summary.duplicate_tag_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                    && args.export_lines.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-equipment failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref ll_out) = args.export_lines {
        match extract_lines_from_path(&effective_input).and_then(|rep| {
            write_new_output(ll_out, |p| write_pid_line_list_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_lines: sheets={} total_pipelines={} multi_sheet={} both_term={} single_end={} unterminated={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_pipelines,
                    rep.summary.multi_sheet_pipelines,
                    rep.summary.both_terminated_count,
                    rep.summary.single_ended_count,
                    rep.summary.unterminated_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                    && args.export_specialties.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-lines failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref sp_out) = args.export_specialties {
        match extract_specialties_from_path(&effective_input).and_then(|rep| {
            write_new_output(sp_out, |p| write_pid_specialty_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_specialty: sheets={} total_items={} specialties={} reducers={} flanges={} rollup_groups={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_items,
                    rep.summary.specialty_items_count,
                    rep.summary.reducers_count,
                    rep.summary.flanges_or_caps_count,
                    rep.summary.rollup_groups_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                    && args.export_index.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-specialties failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref idx_out) = args.export_index {
        match extract_drawing_index_from_path(&effective_input).and_then(|rep| {
            write_new_output(idx_out, |p| write_pid_drawing_index_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_index: sheets={} ok={} missing_num={} dup_num={} equip={} valves={} inst={} lines={}",
                    rep.summary.total_sheets,
                    rep.summary.ok_sheets,
                    rep.summary.missing_number_sheets,
                    rep.summary.duplicate_number_sheets,
                    rep.summary.total_equipment,
                    rep.summary.total_valves,
                    rep.summary.total_instruments,
                    rep.summary.total_pipelines,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                    && args.export_nozzles.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-index failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref nz_out) = args.export_nozzles {
        match extract_nozzles_from_path(&effective_input).and_then(|rep| {
            write_new_output(nz_out, |p| write_pid_nozzle_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_nozzle: sheets={} equipment={} total_nozzles={} connected={} spare={} orphan={}",
                    rep.summary.sheets_scanned,
                    rep.summary.equipment_with_nozzles,
                    rep.summary.total_nozzles,
                    rep.summary.connected_nozzles,
                    rep.summary.spare_nozzles,
                    rep.summary.orphan_nozzles,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                    && args.export_valves.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-nozzles failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref vm_out) = args.export_valves {
        match extract_valves_from_path(&effective_input).and_then(|rep| {
            write_new_output(vm_out, |p| write_pid_valve_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_valve: sheets={} total_valves={} resolved={} unresolved={} mto_groups={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_valves,
                    rep.summary.spec_resolved_valves,
                    rep.summary.unresolved_valves,
                    rep.summary.mto_groups_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                    && args.export_utilities.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-valves failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref ut_out) = args.export_utilities {
        match extract_utilities_from_path(&effective_input).and_then(|rep| {
            write_new_output(ut_out, |p| write_pid_utility_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_utility: sheets={} services={} utility_services={} pipelines={} battery_limits={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_services,
                    rep.summary.utility_services_count,
                    rep.summary.labeled_pipelines_count,
                    rep.summary.battery_limit_count,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                    && args.export_hazop.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-utilities failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref hz_out) = args.export_hazop {
        match extract_hazop_from_path(&effective_input).and_then(|rep| {
            write_new_output(hz_out, |p| write_pid_hazop_file(&rep, p)).map(|()| rep)
        }) {
            Ok(rep) => {
                println!(
                    "pid_hazop: sheets={} nodes={} multi_sheet={} protected={} unprotected={} pipelines={} safeguards={}",
                    rep.summary.sheets_scanned,
                    rep.summary.total_nodes,
                    rep.summary.multi_sheet_nodes,
                    rep.summary.protected_nodes,
                    rep.summary.unprotected_nodes,
                    rep.summary.total_linked_pipelines,
                    rep.summary.total_linked_safeguards,
                );
                if args.out_dir.is_none()
                    && args.diff_with.is_none()
                    && args.export_package.is_none()
                {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-hazop failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref pkg_dir) = args.export_package {
        let pkg_opts = PackageOptions {
            convert: opts.clone(),
            verify_strict: true,
            strict_gate: args.strict_gate,
        };
        match export_handover_package_from_path(&effective_input, pkg_dir, &pkg_opts) {
            Ok(man) => {
                println!(
                    "pid_package: schema=v{} handover_ready={} sheets={} pid={} pdf={} equip={} lines={} nozzles={} valves={} relief={} sis={} io_hw={} sp={} bl={} hazop={} files={} manifest_sha256={}",
                    man.schema_version,
                    man.handover_ready,
                    man.sheets_exported,
                    man.pid_files_written,
                    man.pdf_files_plotted,
                    man.master_equipment_count,
                    man.master_pipelines_count,
                    man.equipment_nozzles_count,
                    man.total_valves,
                    man.relief_devices_count,
                    man.sis_interlocks_count,
                    man.dcs_total_hw_io + man.sis_total_hw_io,
                    man.piping_specialties_count,
                    man.battery_limit_interfaces,
                    man.hazop_nodes_count,
                    man.files.len(),
                    man.manifest_sha256,
                );
                if args.out_dir.is_none() && args.diff_with.is_none() {
                    return;
                }
            }
            Err(err) => {
                eprintln!("error: export-package failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(ref base_p) = args.diff_with {
        let rep = match diff_pid_files(base_p, &effective_input, &opts) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("error: diff-with failed: {err}");
                std::process::exit(1);
            }
        };
        if let Some(ref do_p) = args.diff_out {
            if let Err(err) = write_new_output(do_p, |p| write_pid_diff_file(&rep, p)) {
                eprintln!("error: diff-out failed: {err}");
                std::process::exit(1);
            }
        }
        println!(
            "pid_diff: total_changes={} added={} modified={} removed={} unchanged={}",
            rep.summary.total_changes,
            rep.summary.added_count,
            rep.summary.modified_count,
            rep.summary.removed_count,
            rep.summary.unchanged_count,
        );
        if args.out_dir.is_none() {
            return;
        }
    }

    let Some(ref out_dir) = args.out_dir else {
        return;
    };

    match convert_path_to_dir(&effective_input, out_dir, &opts) {
        Ok(summary) => {
            // A technical verification report is not a project handover.
            let complete = summary.files_converted > 0 && summary.files_failed == 0;
            if complete {
                if let Err(err) = verify_batch_dir_strict(out_dir, &opts.plant, &summary) {
                    eprintln!("pid_convert: {err}");
                    std::process::exit(1);
                }
            }
            if let Some(ref sjson) = args.summary_json {
                if let Err(err) = write_new_output(sjson, |p| {
                    #[derive(serde::Serialize)]
                    struct TechnicalReceipt<'a> {
                        #[serde(flatten)]
                        summary: &'a OpenCADStudio::io::pid_convert::BatchConvertSummary,
                        handover_ready: bool,
                    }
                    let txt = serde_json::to_string_pretty(&TechnicalReceipt {
                        summary: &summary,
                        handover_ready: false,
                    })
                    .map_err(|e| e.to_string())?;
                    std::fs::write(p, format!("{txt}\n")).map_err(|e| e.to_string())
                }) {
                    eprintln!("error: summary-json failed: {err}");
                    std::process::exit(1);
                }
            }
            // Preserve the failure summary and diagnostics without publishing
            // whole-batch tables from only the successful sheets.
            if let Some(sched_p) = args.export_schedule.as_ref().filter(|_| complete) {
                match extract_bom_from_receipt(out_dir, &summary)
                    .and_then(|bom| write_new_output(sched_p, |p| write_bom_schedule_file(&bom, p)))
                {
                    Ok(()) => {}
                    Err(err) => {
                        eprintln!("error: export-schedule failed: {err}");
                        std::process::exit(1);
                    }
                }
            }
            if let Some(loops_p) = args.export_loops.as_ref().filter(|_| complete) {
                match extract_loops_from_receipt(out_dir, &summary)
                    .and_then(|lp| write_new_output(loops_p, |p| write_pid_loops_file(&lp, p)))
                {
                    Ok(()) => {}
                    Err(err) => {
                        eprintln!("error: export-loops failed: {err}");
                        std::process::exit(1);
                    }
                }
            }
            for err in &summary.errors {
                eprintln!("convert error: {err}");
            }
            println!(
                "pid_convert: converted={} failed={} pid_written={} pdf_plotted={} items={} relations={} variant_exact={} variant_fallback={} handover_ready=false",
                summary.files_converted,
                summary.files_failed,
                summary.pid_files_written,
                summary.pdf_files_plotted,
                summary.total_items_written,
                summary.total_relations_written,
                summary.variant_resolution.exact_variant_id + summary.variant_resolution.symbol_path_match,
                summary.variant_resolution.class_default_fallback + summary.variant_resolution.unmapped_class_variant,
            );
            if !complete {
                std::process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
