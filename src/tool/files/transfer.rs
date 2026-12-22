use super::*;
use same_file::is_same_file;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct MoveArgs {
    source: PathBuf,
    destination: PathBuf,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CopyArgs {
    source: PathBuf,
    destination: PathBuf,
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    recursive: bool,
}

fn describe(src: &Path, dst: &Path, overwrite: bool, recursive: bool) -> String {
    let flags = match (overwrite, recursive) {
        (true, true) => "覆盖、递归 ",
        (true, false) => "覆盖 ",
        (false, true) => "递归 ",
        _ => "",
    };
    // Leave room for both names in the single-line approval preview.
    fn compact(path: &Path) -> String {
        let text = path.to_string_lossy();
        let mut chars = text.char_indices().rev();
        match chars.nth(21) {
            Some((start, _)) if chars.next().is_some() => format!("…{}", &text[start..]),
            _ => text.into_owned(),
        }
    }
    let full = format!("{flags}{} → {}", src.display(), dst.display());
    if full.chars().count() <= 50 {
        full
    } else {
        format!("{flags}{} → {}", compact(src), compact(dst))
    }
}

pub(super) struct MovePath;
impl Tool for MovePath {
    const NAME: &'static str = "move_path";
    const DESCRIPTION: &'static str =
        "Move or rename to the exact destination. Set overwrite=true to replace files or merge directories, retaining unrelated entries.";
    type Args = MoveArgs;
    type Output = String;
    fn describe_args(&self, args: &MoveArgs) -> Option<String> {
        Some(describe(&args.source, &args.destination, args.overwrite, false))
    }
    fn invoke(&self, cwd: &Path, args: MoveArgs) -> Result<String, String> {
        transfer(cwd, args, Action::Move)
    }
}

pub(super) struct CopyPath;
impl Tool for CopyPath {
    const NAME: &'static str = "copy_path";
    const DESCRIPTION: &'static str = "Copy to the exact destination. Directories require recursive=true. Set overwrite=true to replace files or merge directories, retaining unrelated entries.";
    type Args = CopyArgs;
    type Output = String;
    fn describe_args(&self, args: &CopyArgs) -> Option<String> {
        Some(describe(&args.source, &args.destination, args.overwrite, args.recursive))
    }
    fn invoke(&self, cwd: &Path, args: CopyArgs) -> Result<String, String> {
        let CopyArgs {
            source,
            destination,
            overwrite,
            recursive,
        } = args;
        transfer(
            cwd,
            MoveArgs {
                source,
                destination,
                overwrite,
            },
            Action::Copy { recursive },
        )
    }
}

#[derive(Clone, Copy)]
enum Action {
    Move,
    Copy { recursive: bool },
}

fn transfer(cwd: &Path, args: MoveArgs, action: Action) -> Result<String, String> {
    let src = resolve(cwd, &args.source)?;
    let dst = resolve(cwd, &args.destination)?;
    let mut completed = Vec::new();
    let verb = match action {
        Action::Move => "移动",
        Action::Copy { .. } => "复制",
    };
    if let Err(reason) = apply(&src, &dst, action, args.overwrite, &mut completed) {
        if completed.is_empty() {
            return Err(reason);
        }
        return Err(format!("{reason}\n已完成（{verb}）：\n{}", completed.join("\n")));
    }
    Ok(format!("已{verb}"))
}

#[derive(PartialEq, Eq)]
enum Kind {
    File,
    Directory,
}

fn kind(path: &Path) -> Result<Option<Kind>, String> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => at(path, result)?,
    };
    if meta.is_file() {
        return Ok(Some(Kind::File));
    }
    if meta.is_dir() {
        return Ok(Some(Kind::Directory));
    }
    Err(format!("{}: 仅支持普通文件和目录", path.display()))
}

fn apply(src: &Path, dst: &Path, action: Action, overwrite: bool, completed: &mut Vec<String>) -> Result<(), String> {
    let source_kind = kind(src)?.ok_or_else(|| format!("{}: 源路径不存在", src.display()))?;
    let dir = source_kind == Kind::Directory;
    if dir && matches!(action, Action::Copy { recursive: false }) {
        return Err(format!("{}: 复制目录需要 recursive=true", src.display()));
    }
    let target = kind(dst)?;
    if let Some(ref target_kind) = target {
        if !overwrite {
            return Err(format!("{}: 目标已存在", dst.display()));
        }
        if *target_kind != source_kind {
            return Err(format!("{}: 文件与目录类型冲突", dst.display()));
        }
        if at(dst, is_same_file(src, dst))? {
            return Err(format!("{}: 源和目标相同", dst.display()));
        }
    }
    if dir {
        let source = at(src, src.canonicalize())?;
        let parent = dst.parent().unwrap_or(dst);
        let destination = if target.is_some() {
            at(dst, dst.canonicalize())?
        } else {
            at(parent, parent.canonicalize())?
        };
        if destination.starts_with(&source) || (target.is_some() && source.starts_with(&destination)) {
            return Err(format!("{}: 源目录和目标目录不能互相包含", dst.display()));
        }
    }
    // A new directory can be moved in one rename. Existing directories must merge entry by entry.
    if matches!(action, Action::Move) && (!dir || target.is_none()) {
        at(dst, fs::rename(src, dst))?;
    } else if !dir {
        at(dst, fs::copy(src, dst))?;
    } else {
        let mut entries = at(src, fs::read_dir(src).and_then(|it| it.collect::<io::Result<Vec<_>>>()))?;
        entries.sort_by_key(|e| e.file_name());
        if target.is_none() {
            at(dst, fs::create_dir(dst))?;
            completed.push(format!("创建目录 {}", dst.display()));
        }
        for entry in entries {
            apply(&entry.path(), &dst.join(entry.file_name()), action, overwrite, completed)?;
        }
        if matches!(action, Action::Move) {
            at(src, fs::remove_dir(src))?;
        }
    }
    completed.push(format!("{} → {}", src.display(), dst.display()));
    Ok(())
}
