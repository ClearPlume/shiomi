use super::Tool;
use chrono::{Local, SecondsFormat};
use schemars::JsonSchema;
use serde::Deserialize;

pub struct GetTime;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Args {}

impl Tool for GetTime {
    const NAME: &'static str = "get_time";
    const DESCRIPTION: &'static str = "Return the current local date and time with UTC offset in RFC 3339 format.";
    type Args = Args;
    type Output = String;

    fn invoke(&self, _cwd: &std::path::Path, _: Args) -> Result<String, String> {
        Ok(Local::now().to_rfc3339_opts(SecondsFormat::Secs, false))
    }
}
