// Append to an isolated COPY of tests/pid_legend.rs. Run only layer_table_ab.
#[test]
fn layer_table_ab() {
    use document::tables::Layer;
    let base=std::path::PathBuf::from(std::env::var_os("QA_DIR").unwrap());
    std::fs::create_dir(&base).unwrap();
    for (nam,make) in [("symbols",synthetic_sheet as fn() -> Document), ("piped",piped_block_sheet as fn() -> Document),("exploded",exploded_sheet as fn() -> Document),("framed",framed_sheet as fn() -> Document),("loading",loading_island_pipe_sheet as fn() -> Document),("vent",vented_block_sheet as fn() -> Document)] {
        for explicit in [false,true] {
            let mut doc=make();
            let known:std::collections::BTreeSet<String>=doc.layers.iter().map(|l|l.name.clone()).collect();
            let want:std::collections::BTreeSet<String>=doc.entities().map(|e|e.common().layer.clone()).collect();
            if explicit { for l in want.difference(&known) {doc.layers.add(Layer::new(l.clone())).unwrap();} }
            println!("{nam} explicit={explicit} known={known:?} want={want:?}");
            for ext in ["dwg","dxf"] {
                let path=base.join(format!("{nam}_{explicit}.{ext}"));
                let data=io::save_to_bytes(&doc,ext,doc.version).unwrap();
                std::fs::write(&path,data).unwrap();
                let read=io::load_file(&path).unwrap();
                let rec=pid_legend::recognise(&read,&Rules::builtin());
                let ins:Vec<_>=read.model_space_entities().filter_map(|e|if let EntityType::Insert(i)=e {Some(format!("{}@{}",i.block_name,i.common.layer))}else{None}).collect();
                let tab:Vec<_>=read.layers.iter().map(|l|l.name.clone()).collect();
                println!("{nam} {ext} explicit={explicit} INSERT={ins:?} layers={tab:?} ports={}/{} classes={:?}",rec.pipes.connected_ports,rec.pipes.ports,rec.symbols.iter().map(|s|s.class.clone()).collect::<Vec<_>>());
            }
        }
    }
}
