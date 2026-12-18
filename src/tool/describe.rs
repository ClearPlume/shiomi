use std::collections::HashMap;
use std::fmt::Display;

pub enum ArgumentsInfo {
    Fields(Vec<ArgumentField>),
    Raw(String),
}

pub struct ArgumentField {
    pub name: String,
    pub value: ArgumentValue,
}

pub enum ArgumentValue {
    Null,
    Boolean(bool),
    Integer(String),
    Decimal(String),
    String(String),
    Array(Vec<ArgumentValue>),
    Object(Vec<ArgumentField>),
}

impl Display for ArgumentsInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let fields = match self {
            ArgumentsInfo::Fields(fields) => fields,
            ArgumentsInfo::Raw(raw) => return write!(f, "{}", raw),
        };

        let mut display = HashMap::new();

        for field in fields {
            let value = field.value.to_string();
            display.insert(field.name.clone(), value);
        }

        write!(f, "{}", display)
    }
}

impl Display for ArgumentValue {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let value = match self {
            ArgumentValue::Null => "<null>".to_string(),
            ArgumentValue::Boolean(boolean) => format!("{}", boolean),
            ArgumentValue::Integer(integer) => format!("{}", integer),
            ArgumentValue::Decimal(decimal) => format!("{}", decimal),
            ArgumentValue::String(text) => format!("{}", text),
            ArgumentValue::Array(array) => {
                let mut value = String::from('[');

                for a in array {
                    value.push_str(&format!("{}", a.to_string()));
                }

                value.push(']');
                value
            }
            ArgumentValue::Object(object) => {
                let mut value = String::from('{');

                for a in object {
                    value.push_str(&format!("{}: {}", a.name, a.value.to_string()));
                }

                value.push('}');
                value
            }
        };
        write!(f, "{}", value)
    }
}
