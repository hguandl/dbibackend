use std::collections::HashMap;
use std::fs::DirEntry;
use std::io::{Cursor, Seek, SeekFrom};
use std::time::Duration;

use anyhow::{Result, bail};
use binrw::BinRead;

use crate::device::DBIDevice;
use crate::protocol::{CommandID, FileRange};

pub fn run_server(files: &HashMap<String, DirEntry>) -> Result<()> {
    let dbi = loop {
        match rusb::open_device_with_vid_pid(0x057E, 0x3000) {
            Some(handle) => {
                handle.claim_interface(0)?;
                break DBIDevice::new(handle);
            }
            None => {
                println!("Waiting for switch...");
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    };
    println!("Entering command loop");
    loop {
        match dbi.read_request()? {
            (CommandID::Exit, _) => {
                println!("Exit");
                dbi.write_response(CommandID::Exit, 0, std::io::empty())?;
                return Ok(());
            }
            (CommandID::FileRange, data) => {
                let mut cursor = Cursor::new(data);
                let rng = FileRange::read(&mut cursor)?;
                println!(
                    "Range Size: {}, Offset: {}, Name: {}",
                    rng.size, rng.offset, rng.name
                );
                let entry = files
                    .get(&rng.name)
                    .ok_or_else(|| anyhow::anyhow!("unknown file: {}", rng.name))?;
                let range_size = entry
                    .metadata()?
                    .len()
                    .saturating_sub(rng.offset)
                    .min(rng.size as u64) as u32;
                let mut file = std::fs::File::open(entry.path())?;
                file.seek(SeekFrom::Start(rng.offset))?;
                dbi.write_response(CommandID::FileRange, range_size, file)?;
            }
            (CommandID::List, _) => {
                let names: String = files
                    .keys()
                    .map(|n| n.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                let len = u32::try_from(names.len())?;
                dbi.write_response(CommandID::List, len, names.as_bytes())?;
            }
            _ => bail!("unsupported command"),
        }
    }
}
