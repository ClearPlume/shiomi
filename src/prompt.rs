use crate::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path};

const ENTRY: &str = "AGENTS.md";
const COMMENT: &str = "<!-- shiomi: You can freely edit this file. This comment is automatically removed from the system prompt. -->";

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|e| Error::Session(format!("{}: {e}", path.display())))
}

pub(crate) fn validate(file: &str) -> Result<(), Error> {
    let path = Path::new(file);
    if file.is_empty() || path.components().any(|c| !matches!(c, Component::Normal(_))) || file.eq_ignore_ascii_case(ENTRY) {
        return Err(Error::Session(format!("无效的 system.files 条目: {file:?}")));
    }
    Ok(())
}

pub(crate) fn briefing(home: &Path, name: &str, files: &[String]) -> Result<String, Error> {
    let dir = home.join("system");
    let entry = dir.join(ENTRY);
    fs::create_dir_all(&dir)?;
    match fs::File::create_new(&entry) {
        Ok(mut file) => writeln!(file, "{COMMENT}\n\nYou are {name}.")?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(Error::Session(format!("{}: {e}", entry.display()))),
    }

    let mut parts = vec![read(&entry)?.replace(COMMENT, "")];
    for file in files {
        validate(file)?;
        parts.push(read(&dir.join(file))?);
    }
    Ok(parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Policy, Shiomi, ToolSettings};
    use crate::program::Binding;

    fn binding() -> Binding {
        Binding {
            provider: "local".into(),
            protocol: "test".into(),
            model: "test".into(),
        }
    }

    #[test]
    fn entry_is_created_once_and_only_the_template_comment_is_removed() {
        let home = std::env::temp_dir().join(format!("shiomi-entry-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let entry = home.join("system/AGENTS.md");
        let app = Shiomi::open("Sakura".into(), home.clone(), vec![]).unwrap();
        let first = app.new_program(binding()).unwrap();
        assert_eq!(first.briefing.trim(), "You are Sakura.");
        assert_eq!(read(&entry).unwrap(), format!("{COMMENT}\n\nYou are Sakura.\n"));

        let custom = "<!-- custom -->\n<!-- shiomi: edited -->\nHello";
        let text = format!("{COMMENT}\n{custom}");
        fs::write(&entry, &text).unwrap();
        assert_eq!(app.new_program(binding()).unwrap().briefing, format!("\n{custom}"));
        assert_eq!(read(&entry).unwrap(), text);
        fs::write(&entry, "").unwrap();
        let reopened = Shiomi::open("Other".into(), home.clone(), vec![]).unwrap();
        assert_eq!(reopened.new_program(binding()).unwrap().briefing, "");
        assert_eq!(read(&entry).unwrap(), "");
        assert_eq!(first.briefing.trim(), "You are Sakura.");
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn tool_saves_preserve_order_and_new_programs_require_every_enabled_file() {
        let home = std::env::temp_dir().join(format!("shiomi-files-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let dir = home.join("system");
        fs::create_dir(&dir).unwrap();
        fs::write(home.join("settings.toml"), "[system]\nfiles = ['Z.md', 'A.md']").unwrap();
        fs::write(dir.join(ENTRY), "entry").unwrap();
        fs::write(dir.join("Z.md"), COMMENT).unwrap();
        fs::write(dir.join("unused.md"), "unused").unwrap();
        let app = Shiomi::open("Test".into(), home.clone(), vec![]).unwrap();
        assert!(matches!(app.new_program(binding()), Err(e) if e.to_string().contains("A.md")));
        fs::write(dir.join("A.md"), "old").unwrap();
        let old = app.new_program(binding()).unwrap();
        app.set_settings(
            "ping",
            ToolSettings {
                enabled: true,
                policy: Policy::Allow,
            },
        )
        .unwrap();
        fs::write(dir.join("A.md"), "new").unwrap();
        let reopened = Shiomi::open("Test".into(), home.clone(), vec![]).unwrap();
        assert_eq!(reopened.settings("ping").policy, Policy::Allow);
        assert_eq!(reopened.new_program(binding()).unwrap().briefing, format!("entry\n\n{COMMENT}\n\nnew"));
        assert_eq!(old.briefing, format!("entry\n\n{COMMENT}\n\nold"));
        for invalid in ["../settings.toml", "AGENTS.md", ""] {
            assert!(briefing(&home, "Test", &[invalid.into()]).is_err());
        }
        fs::remove_dir_all(home).unwrap();
    }
}
