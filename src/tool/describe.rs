use std::fmt::{self, Display, Write};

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

const MAX_CHARS: usize = 100;

impl ArgumentsInfo {
    pub fn describe(&self, name: &str) -> String {
        let mut line = String::new();
        let mut remaining = MAX_CHARS;
        for part in [name, &self.to_string()] {
            if part.is_empty() {
                continue;
            }
            let separator = if line.is_empty() { "" } else { "  " };
            for ch in separator.chars().chain(part.chars()) {
                if remaining == 0 {
                    line.pop();
                    line.push('…');
                    return line;
                }
                line.push(if ch.is_control() { ' ' } else { ch });
                remaining -= 1;
            }
        }
        line
    }
}

fn fields(f: &mut fmt::Formatter<'_>, items: &[ArgumentField], separator: &str) -> fmt::Result {
    for (i, field) in items.iter().enumerate() {
        if i > 0 {
            f.write_str(separator)?;
        }
        write!(f, "{}: {}", field.name, field.value)?;
    }
    Ok(())
}

impl Display for ArgumentsInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fields(items) => fields(f, items, "; "),
            Self::Raw(raw) => f.write_str(raw),
        }
    }
}

impl Display for ArgumentValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("<null>"),
            Self::Boolean(value) => write!(f, "{value}"),
            Self::Integer(s) | Self::Decimal(s) | Self::String(s) => f.write_str(s),
            Self::Array(items) => {
                f.write_char('[')?;
                for (i, value) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{value}")?;
                }
                f.write_char(']')
            }
            Self::Object(items) => {
                f.write_char('{')?;
                fields(f, items, ", ")?;
                f.write_char('}')
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: ArgumentValue) -> ArgumentField {
        ArgumentField { name: name.into(), value }
    }

    #[test]
    fn preserves_field_order() {
        let args = ArgumentsInfo::Fields(vec![
            field("path", ArgumentValue::String("src/main.rs".into())),
            field("offset", ArgumentValue::Integer("20".into())),
            field("limit", ArgumentValue::Integer("50".into())),
        ]);
        assert_eq!(args.describe("read_file"), "read_file  path: src/main.rs; offset: 20; limit: 50");
        assert_eq!(ArgumentsInfo::Fields(vec![]).describe("ping"), "ping");
    }

    #[test]
    fn truncates_only_overlong_lines_without_changing_arguments() {
        let exact = "潮".repeat(MAX_CHARS - 3);
        assert_eq!(ArgumentsInfo::Raw(exact.clone()).describe("x"), format!("x  {exact}"));
        let raw = format!("{exact}見");
        let args = ArgumentsInfo::Raw(raw.clone());
        assert_eq!(args.describe("x"), format!("x  {}…", "潮".repeat(MAX_CHARS - 4)));
        assert_eq!(args.to_string(), raw);
    }

    #[test]
    fn nested_values_stay_on_one_line() {
        let args = ArgumentsInfo::Fields(vec![field(
            "items",
            ArgumentValue::Array(vec![
                ArgumentValue::Boolean(true),
                ArgumentValue::Object(vec![field("a", ArgumentValue::Null), field("b", ArgumentValue::String("x\ny".into()))]),
            ]),
        )]);
        assert_eq!(args.describe("show"), "show  items: [true, {a: <null>, b: x y}]");
    }
}
