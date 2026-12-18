use crate::error::Error;
use crate::program::Program;

pub enum Opened {
    Live(Program),
    ReadOnly(Program, Mismatch),
}

pub enum Mismatch {
    // 厂商 + 协议
    Combination { stored: (String, String), current: (String, String) },

    // 仅在 !MODEL_SWITCH 时
    Model { stored: String, current: String },

    // 定义不同的工具名
    Tools(Vec<String>),
}

pub fn open() -> Result<Opened, Error> {
    Err(Error::IO(std::io::Error::new(std::io::ErrorKind::Other, "oh no!")))
}
