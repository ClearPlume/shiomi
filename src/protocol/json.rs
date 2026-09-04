use crate::error::Error;
use serde::{Deserialize, Serialize};

pub fn parse<'de, T: Deserialize<'de>>(s: &'de str) -> Result<T, Error> {
    let mut de = serde_json::Deserializer::from_str(s);
    Ok(serde_path_to_error::deserialize(&mut de)?)
}

pub fn to_string<T: Serialize>(value: &T) -> Result<String, Error> {
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::new(&mut buf);
    serde_path_to_error::serialize(value, &mut ser)?;
    Ok(String::from_utf8(buf).expect(r"¯\_(ツ)_/¯"))
}
