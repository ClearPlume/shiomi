use super::{RegisteredTool, Tool};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

mod transfer;
use transfer::{CopyPath, MovePath};

pub(super) fn tools() -> [RegisteredTool; 9] {
    [
        RegisteredTool::new(ReadFile),
        RegisteredTool::new(WriteFile),
        RegisteredTool::new(EditFile),
        RegisteredTool::new(DeleteFile),
        RegisteredTool::new(ListDirectory),
        RegisteredTool::new(CreateDirectory),
        RegisteredTool::new(RemoveDirectory),
        RegisteredTool::new(MovePath),
        RegisteredTool::new(CopyPath),
    ]
}

fn resolve(cwd: &Path, path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty()
        || (!path.is_absolute() && (path.has_root() || matches!(path.components().next(), Some(std::path::Component::Prefix(_)))))
    {
        return Err(format!("需要绝对路径或相对路径：{path:?}"));
    }
    Ok(cwd.join(path))
}

fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, String> {
    result.map_err(|e| format!("{}: {e}", path.display()))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    path: PathBuf,
    /// First line, starting at 1.
    offset: Option<std::num::NonZeroUsize>,
    /// Maximum lines, default 200, capped at 1000.
    limit: Option<std::num::NonZeroUsize>,
}

#[derive(Serialize)]
struct Page {
    content: String,
    start_line: usize,
    end_line: usize,
    has_more: bool,
}

struct ReadFile;

impl Tool for ReadFile {
    const NAME: &'static str = "read_file";
    const DESCRIPTION: &'static str = "Read UTF-8 text by line (up to 64 KiB). When has_more, continue at end_line + 1.";
    type Args = ReadArgs;
    type Output = Page;

    fn describe_args(&self, args: &ReadArgs) -> Option<String> {
        Some(args.path.display().to_string())
    }

    fn describe_output(&self, page: &Page) -> Option<String> {
        if page.content.is_empty() {
            return Some("没有更多内容".into());
        }
        let more = if page.has_more { "，后续还有内容" } else { "" };
        Some(format!("读取 {}–{} 行{more}", page.start_line, page.end_line))
    }

    fn invoke(&self, cwd: &Path, args: ReadArgs) -> Result<Page, String> {
        let path = resolve(cwd, &args.path)?;
        at(
            &path,
            read_page(&path, args.offset.map_or(1, Into::into), args.limit.map_or(200, usize::from).min(1000)),
        )
    }
}

fn read_page(path: &Path, start_line: usize, limit: usize) -> io::Result<Page> {
    const MAX_BYTES: usize = 64 * 1024;
    let mut reader = BufReader::new(fs::File::open(path)?);
    for _ in 1..start_line {
        if reader.skip_until(b'\n')? == 0 {
            break;
        }
    }
    let mut page = Page {
        content: String::new(),
        start_line,
        end_line: start_line - 1,
        has_more: false,
    };
    for _ in 0..limit {
        let remaining = MAX_BYTES - page.content.len();
        let mut line = Vec::new();
        let n = reader.by_ref().take(remaining as u64 + 1).read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if n > remaining {
            if page.content.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("第 {start_line} 行超过 64 KiB")));
            }
            page.has_more = true;
            return Ok(page);
        }
        page.content.push_str(std::str::from_utf8(&line).map_err(io::Error::other)?);
        page.end_line += 1;
    }
    page.has_more = !reader.fill_buf()?.is_empty();
    Ok(page)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    path: PathBuf,
    content: String,
}

struct WriteFile;
impl Tool for WriteFile {
    const NAME: &'static str = "write_file";
    const DESCRIPTION: &'static str = "Create or fully overwrite a UTF-8 file, creating missing parent directories.";
    type Args = WriteArgs;
    type Output = String;
    fn describe_args(&self, args: &WriteArgs) -> Option<String> {
        Some(args.path.display().to_string())
    }
    fn invoke(&self, cwd: &Path, args: WriteArgs) -> Result<String, String> {
        let path = resolve(cwd, &args.path)?;
        if let Some(parent) = path.parent() {
            at(parent, fs::create_dir_all(parent))?;
        }
        let action = if at(&path, path.try_exists())? { "已覆盖" } else { "已新建" };
        at(&path, fs::write(&path, &args.content))?;
        Ok(format!("{action}，写入 {} 行", args.content.lines().count()))
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    path: PathBuf,
    old_text: String,
    new_text: String,
}

struct EditFile;
impl Tool for EditFile {
    const NAME: &'static str = "edit_file";
    const DESCRIPTION: &'static str = "Replace exactly one occurrence of non-empty old_text in a UTF-8 file. Empty new_text deletes the match.";
    type Args = EditArgs;
    type Output = String;
    fn describe_args(&self, args: &EditArgs) -> Option<String> {
        Some(args.path.display().to_string())
    }
    fn invoke(&self, cwd: &Path, args: EditArgs) -> Result<String, String> {
        let path = resolve(cwd, &args.path)?;
        let mut text = at(&path, fs::read_to_string(&path))?;
        if args.old_text.is_empty() {
            return Err("old_text 不能为空".into());
        }
        let Some(start) = text.find(&args.old_text) else {
            return Err("未匹配到原文".into());
        };
        // rfind detects overlapping matches too, e.g. "aa" in "aaa".
        if text.rfind(&args.old_text) != Some(start) {
            return Err("原文匹配多处".into());
        }
        text.replace_range(start..start + args.old_text.len(), &args.new_text);
        at(&path, fs::write(&path, text))?;
        Ok("已替换 1 处".into())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PathArgs {
    path: PathBuf,
}

struct DeleteFile;
impl Tool for DeleteFile {
    const NAME: &'static str = "delete_file";
    const DESCRIPTION: &'static str = "Delete one file, never a directory.";
    type Args = PathArgs;
    type Output = String;
    fn describe_args(&self, args: &PathArgs) -> Option<String> {
        Some(args.path.display().to_string())
    }
    fn invoke(&self, cwd: &Path, args: PathArgs) -> Result<String, String> {
        let path = resolve(cwd, &args.path)?;
        at(&path, fs::remove_file(&path))?;
        Ok("已删除文件".into())
    }
}

struct CreateDirectory;
impl Tool for CreateDirectory {
    const NAME: &'static str = "create_directory";
    const DESCRIPTION: &'static str = "Ensure a directory and all its parents exist.";
    type Args = PathArgs;
    type Output = String;
    fn describe_args(&self, args: &PathArgs) -> Option<String> {
        Some(args.path.display().to_string())
    }
    fn invoke(&self, cwd: &Path, args: PathArgs) -> Result<String, String> {
        let path = resolve(cwd, &args.path)?;
        at(&path, fs::create_dir_all(&path))?;
        Ok("目录已就绪".into())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveArgs {
    path: PathBuf,
    #[serde(default)]
    recursive: bool,
}

struct RemoveDirectory;
impl Tool for RemoveDirectory {
    const NAME: &'static str = "remove_directory";
    const DESCRIPTION: &'static str = "Remove an empty directory. Set recursive=true to delete the entire tree.";
    type Args = RemoveArgs;
    type Output = String;
    fn describe_args(&self, args: &RemoveArgs) -> Option<String> {
        Some(format!("{}{}", if args.recursive { "递归删除 " } else { "" }, args.path.display()))
    }
    fn invoke(&self, cwd: &Path, args: RemoveArgs) -> Result<String, String> {
        let path = resolve(cwd, &args.path)?;
        at(
            &path,
            if args.recursive {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_dir(&path)
            },
        )?;
        Ok("已删除目录".into())
    }
}

#[derive(Serialize)]
struct Entry {
    name: String,
    #[serde(rename = "type")]
    kind: &'static str,
}

struct ListDirectory;
impl Tool for ListDirectory {
    const NAME: &'static str = "list_directory";
    const DESCRIPTION: &'static str = "List names and types of immediate directory entries only.";
    type Args = PathArgs;
    type Output = Vec<Entry>;
    fn describe_args(&self, args: &PathArgs) -> Option<String> {
        Some(args.path.display().to_string())
    }
    fn describe_output(&self, entries: &Vec<Entry>) -> Option<String> {
        let files = entries.iter().filter(|e| e.kind == "file").count();
        let dirs = entries.iter().filter(|e| e.kind == "directory").count();
        let mut text = format!("{files} 个文件，{dirs} 个目录");
        let other = entries.len() - files - dirs;
        if other > 0 {
            text.push_str(&format!("，{other} 个其他项"));
        }
        Some(text)
    }
    fn invoke(&self, cwd: &Path, args: PathArgs) -> Result<Vec<Entry>, String> {
        let path = resolve(cwd, &args.path)?;
        let mut entries = Vec::new();
        for entry in at(&path, fs::read_dir(&path))? {
            let entry = at(&path, entry)?;
            let ty = at(&entry.path(), entry.file_type())?;
            let kind = if ty.is_file() {
                "file"
            } else if ty.is_dir() {
                "directory"
            } else if ty.is_symlink() {
                "symlink"
            } else {
                "other"
            };
            entries.push(Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }
}

#[cfg(test)]
mod tests;
