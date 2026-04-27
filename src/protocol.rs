use binrw::binrw;

#[derive(Debug)]
#[binrw]
#[brw(magic = b"DBI0", little)]
pub struct Command {
    pub kind: CommandKind,
    pub id: CommandID,
    pub len: u32,
}

#[derive(Debug)]
#[binrw]
#[brw(repr = u32, little)]
pub enum CommandKind {
    Request = 0,
    Response = 1,
    Ack = 2,
}

#[derive(Debug, Clone, Copy)]
#[binrw]
#[brw(repr = u32, little)]
pub enum CommandID {
    Exit = 0,
    ListOld = 1,
    FileRange = 2,
    List = 3,
}

#[binrw]
#[brw(little)]
pub struct FileRange {
    pub size: u32,
    pub offset: u64,
    #[bw(calc = name.len() as u32)]
    name_len: u32,
    #[br(count = name_len)]
    #[br(try_map = |v: Vec<u8>| String::from_utf8(v))]
    #[bw(map = |s: &String| s.as_bytes().to_vec())]
    pub name: String,
}
