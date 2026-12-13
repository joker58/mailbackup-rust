#[path = "event_log.rs"]
mod event_log;
#[path = "service.rs"]
mod service;

use std::path::PathBuf;

fn main() {
    event_log::init();
    let mut data_dir = std::env::var_os("MAILBACKUP_DATA_DIR").map(PathBuf::from);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--data-dir" {
            data_dir = args.next().map(PathBuf::from);
        }
    }
    let Some(data_dir) = data_dir else {
        eprintln!("mailbackup-service: --data-dir is required");
        std::process::exit(2);
    };
    if let Err(error) = service::run(data_dir) {
        eprintln!("mailbackup-service: {error:#}");
        std::process::exit(1);
    }
}
