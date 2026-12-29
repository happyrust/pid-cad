//! Offline #272 test adapter. Read one synthetic CAD file, emit only local Data XML.
use std::{io::Write, path::PathBuf};
use OpenCADStudio::io::{load_file, pid_convert::promote::save_author_document_to_dual};

fn main() {
    let path = PathBuf::from(std::env::args_os().nth(1).expect("fixture path"));
    let doc = load_file(&path).expect("read fixture");
    let result = save_author_document_to_dual(&doc, "TEST272", &Default::default())
        .expect("local author conversion");
    assert!(result.pid_bytes.is_none());
    std::io::stdout()
        .write_all(&result.publish.data_xml)
        .unwrap();
}
