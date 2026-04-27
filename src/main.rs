mod device;
mod protocol;
mod server;

use std::collections::HashMap;

use anyhow::Result;
use clap::Parser;

use server::run_server;

/// USB backend server for DBI homebrew installer on Nintendo Switch.
/// Serves NSP/XCI files from a local directory over USB.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Directory containing NSP/XCI files to serve
    #[arg(default_value = ".")]
    path: String,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let files = std::fs::read_dir(&args.path)?
        .filter_map(|r| r.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e))
        .collect::<HashMap<_, _>>();
    println!("{:?}", files.keys());

    loop {
        match run_server(&files) {
            Ok(_) => break,
            Err(e) => eprintln!("Error: {e}"),
        }
    }

    Ok(())
}
