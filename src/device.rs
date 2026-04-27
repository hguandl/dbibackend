use std::io::{Cursor, Read};
use std::time::Duration;

use anyhow::Result;
use binrw::{BinRead, BinWrite};
use rusb::{DeviceHandle, UsbContext};

use crate::protocol::{Command, CommandID, CommandKind};

const CHUNK_SIZE: usize = 0x100000;

pub struct DBIDevice<T: UsbContext>(DeviceHandle<T>);

impl<T: UsbContext> DBIDevice<T> {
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
}

impl<T: UsbContext> DBIDevice<T> {
    pub fn new(handle: DeviceHandle<T>) -> Self {
        Self(handle)
    }

    pub fn read_request(&self) -> Result<(CommandID, Vec<u8>)> {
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

    pub fn write_response<R: Read>(&self, id: CommandID, len: u32, mut data: R) -> Result<()> {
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
