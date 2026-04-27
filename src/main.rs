use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::time::Duration;

use anyhow::Result;
use binrw::{BinRead, BinWrite, binrw};
use clap::Parser;
use rusb::{DeviceHandle, UsbContext};

/// USB backend server for DBI homebrew installer on Nintendo Switch.
/// Serves NSP/XCI files from a local directory over USB.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Directory containing NSP/XCI files to serve
    #[arg(default_value = ".")]
    path: String,
}

const CHUNK_SIZE: usize = 0x100000;

#[derive(Debug)]
#[binrw]
#[brw(magic = b"DBI0", little)]
struct Command {
    kind: CommandKind,
    id: CommandID,
    len: u32,
}

#[derive(Debug)]
#[binrw]
#[brw(repr = u32, little)]
enum CommandKind {
    Request = 0,
    Response = 1,
    Ack = 2,
}

#[derive(Debug, Clone, Copy)]
#[binrw]
#[brw(repr = u32, little)]
enum CommandID {
    Exit = 0,
    ListOld = 1,
    FileRange = 2,
    List = 3,
}

#[binrw]
#[brw(little)]
struct FileRange {
    size: u32,
    offset: u64,
    #[bw(calc = name.len() as u32)]
    name_len: u32,
    #[br(count = name_len)]
    #[br(try_map = |v: Vec<u8>| String::from_utf8(v))]
    #[bw(map = |s: &String| s.as_bytes().to_vec())]
    name: String,
}

struct DBIDevice<T: UsbContext>(DeviceHandle<T>);

impl<T: UsbContext> DBIDevice<T> {
    fn new(handle: DeviceHandle<T>) -> Self {
        Self(handle)
    }

    fn read_exact(&self, len: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len];
        let mut remain = len;
        while remain > 0 {
            let slice = &mut buf[len - remain..];
            let read = self.0.read_bulk(0x81, slice, Duration::from_secs(0))?;
            remain -= read;
        }
        Ok(buf)
    }

    fn read_command(&self) -> Result<Command> {
        let mut data = Cursor::new(self.read_exact(16)?);
        let cmd = Command::read(&mut data)?;
        Ok(cmd)
    }

    fn read_request(&self) -> Result<(CommandID, Vec<u8>)> {
        let cmd = self.read_command()?;
        #[cfg(debug_assertions)]
        println!("{cmd:?}");
        if cmd.len == 0 {
            return Ok((cmd.id, Vec::new()));
        }
        self.write_command(&Command {
            kind: CommandKind::Ack,
            id: cmd.id,
            len: cmd.len,
        })?;
        let data = self.read_exact(cmd.len as usize)?;
        Ok((cmd.id, data))
    }

    fn write_all(&self, data: &[u8]) -> Result<()> {
        let mut remain = data.len();
        while remain > 0 {
            let slice = &data[data.len() - remain..];
            let written = self.0.write_bulk(0x01, slice, Duration::from_secs(0))?;
            remain -= written;
        }
        Ok(())
    }

    fn write_command(&self, cmd: &Command) -> Result<()> {
        let mut data = Cursor::new(Vec::with_capacity(16));
        cmd.write(&mut data)?;
        self.write_all(data.get_ref())?;
        Ok(())
    }

    fn write_response<R: Read>(&self, id: CommandID, len: u32, mut data: R) -> Result<()> {
        self.write_command(&Command {
            kind: CommandKind::Response,
            id,
            len,
        })?;
        if len == 0 {
            return Ok(());
        }
        let _cmd = self.read_command()?;
        #[cfg(debug_assertions)]
        {
            println!("{_cmd:?}");
            debug_assert!(matches!(_cmd.kind, CommandKind::Ack))
        }
        let mut buf = vec![0u8; CHUNK_SIZE];
        let mut remain = len as usize;
        while remain > 0 {
            let to_read = remain.min(CHUNK_SIZE);
            let slice = &mut buf[..to_read];
            data.read_exact(slice)?;
            self.write_all(slice)?;
            remain -= to_read;
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let path = args.path;

    let files = std::fs::read_dir(&path)?
        .filter_map(|r| r.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .fold(HashMap::new(), |mut acc, e| {
            acc.insert(e.file_name().to_string_lossy().to_string(), e);
            acc
        });
    println!("{:?}", files.keys());

    let start_server = || -> Result<()> {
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
                    println!("File range");
                    let mut data = Cursor::new(data);
                    let rng = FileRange::read(&mut data)?;
                    println!(
                        "Range Size: {}, Range Offset: {}, Name: {}",
                        rng.size, rng.offset, rng.name
                    );
                    let file = files.get(&rng.name).unwrap();
                    let range_size = file
                        .metadata()?
                        .len()
                        .saturating_sub(rng.offset)
                        .min(rng.size as u64) as u32;
                    let mut file = std::fs::File::open(file.path())?;
                    file.seek(SeekFrom::Start(rng.offset))?;
                    dbi.write_response(CommandID::FileRange, range_size, file)?;
                }
                (CommandID::List, _) => {
                    println!("Get list");
                    let names = files
                        .keys()
                        .fold(String::new(), |acc, name| acc + name + "\n");
                    let len = u32::try_from(names.len())?;
                    dbi.write_response(CommandID::List, len, names.as_bytes())?;
                }
                _ => unimplemented!(),
            }
        }
    };

    loop {
        match start_server() {
            Ok(_) => break,
            Err(e) => println!("Switch connection lost: {e}"),
        }
    }

    Ok(())
}
