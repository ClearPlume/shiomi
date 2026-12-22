use super::*;
use crate::tool::{Grant, Outcome, Verdict};
use serde_json::{Value, json};

fn workspace(label: &str, test: impl FnOnce(&Path)) {
    let path = std::env::temp_dir().join(format!("shiomi-{label}-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    test(&path);
    fs::remove_dir_all(path).unwrap();
}

fn invoke(cwd: &Path, name: &str, args: Value) -> Result<String, String> {
    let tool = tools().into_iter().find(|t| t.spec.name == name).unwrap();
    let call = tool.prepare(&args.to_string()).unwrap();
    match call.resolve(cwd, Verdict::Allow(Grant::Asked)).0 {
        Outcome::Executed { success: true, detail, .. } => Ok(detail),
        Outcome::Executed { success: false, detail, .. } => Err(detail),
        other => panic!("{other:?}"),
    }
}

#[test]
fn approval_and_paths_are_bound_to_the_launch() {
    workspace("paths", |root| {
        let home = root.join("home");
        let cwd = root.join("project");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&cwd).unwrap();
        let file = home.join("test.txt");
        fs::write(&file, "old").unwrap();
        invoke(&cwd, "write_file", json!({"path":"test.txt","content":"new"})).unwrap();
        let read = invoke(&cwd, "read_file", json!({"path":"test.txt"})).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&read).unwrap()["content"], "new");
        invoke(&cwd, "delete_file", json!({"path":"test.txt"})).unwrap();
        assert!(!cwd.join("test.txt").exists());
        let write = RegisteredTool::new(WriteFile);
        let args = json!({"path":file,"content":"updated"}).to_string();
        for allow in [false, true] {
            let call = write.prepare(&args).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), "old");
            call.resolve(&cwd, if allow { Verdict::Allow(Grant::Asked) } else { Verdict::Deny(None) });
            assert_eq!(fs::read_to_string(&file).unwrap(), if allow { "updated" } else { "old" });
        }
    })
}

#[test]
fn pages_preserve_newlines_and_edits_require_one_match() {
    workspace("pages", |cwd| {
        let file = cwd.join("sub/f");
        let content = "第一行\r\naaa\n尾";
        invoke(cwd, "write_file", json!({"path":"sub/f","content":content})).unwrap();
        let first = read_page(&file, 1, 2).unwrap();
        assert_eq!(first.content, "第一行\r\naaa\n");
        assert!(first.has_more);
        let second = read_page(&file, first.end_line + 1, 2).unwrap();
        assert_eq!(second.content, "尾");
        assert!(!second.has_more);
        for old in ["", "missing", "a", "aa"] {
            assert!(invoke(cwd, "edit_file", json!({"path":"sub/f","old_text":old,"new_text":"x"})).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), content);
        }
        invoke(cwd, "edit_file", json!({"path":"sub/f","old_text":"aaa","new_text":""})).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "第一行\r\n\n尾");
        fs::write(&file, format!("a\n{}", "x".repeat(65537))).unwrap();
        assert_eq!(read_page(&file, 1, 2).unwrap().end_line, 1);
        assert!(read_page(&file, 2, 1).is_err());
    })
}

#[test]
fn directories_require_explicit_recursive_removal() {
    workspace("directories", |cwd| {
        for _ in 0..2 {
            invoke(cwd, "create_directory", json!({"path":"a/b"})).unwrap();
        }
        let list = invoke(cwd, "list_directory", json!({"path":"."})).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&list).unwrap(), json!([{"name":"a","type":"directory"}]));
        for name in ["delete_file", "remove_directory"] {
            assert!(invoke(cwd, name, json!({"path":"a"})).is_err());
        }
        assert!(cwd.join("a/b").is_dir());
        invoke(cwd, "remove_directory", json!({"path":"a","recursive":true})).unwrap();
        assert!(!cwd.join("a").exists());
    })
}

#[test]
fn copy_and_move_merge_only_when_authorized() {
    for name in ["move_path", "copy_path"] {
        let copy = name == "copy_path";
        workspace(name, |cwd| {
            let src = cwd.join("A");
            let dst = cwd.join("B");
            fs::create_dir_all(src.join("demo")).unwrap();
            fs::create_dir(&dst).unwrap();
            fs::write(src.join("demo/same"), "new").unwrap();
            fs::write(src.join("demo/a"), "a").unwrap();
            let mut args = json!({"source":"A","destination":"B"});
            if copy {
                args["recursive"] = json!(true);
            }
            assert!(invoke(cwd, name, args.clone()).is_err());
            assert!(!dst.join("demo").exists());
            args["overwrite"] = json!(true);
            if copy {
                assert!(invoke(cwd, name, json!({"source":"A","destination":"B","overwrite":true})).is_err());
            }
            fs::create_dir(dst.join("demo")).unwrap();
            fs::write(dst.join("demo/same"), "old").unwrap();
            fs::write(dst.join("demo/b"), "b").unwrap();
            let tool = tools().into_iter().find(|t| t.spec.name == name).unwrap();
            let call = tool.prepare(&args.to_string()).unwrap();
            assert!(call.description.contains("覆盖") && call.description.contains("A → B"));
            assert_eq!(call.description.contains("递归"), copy);
            call.resolve(cwd, Verdict::Deny(None));
            assert_eq!(fs::read_to_string(dst.join("demo/same")).unwrap(), "old");
            assert!(invoke(cwd, name, json!({"source":"A/demo/same","destination":"B/demo/same"})).is_err());
            let mut nested = args.clone();
            nested["destination"] = json!("A/sub");
            assert!(invoke(cwd, name, nested).is_err());
            invoke(cwd, name, args).unwrap();
            for (file, content) in [("a", "a"), ("b", "b"), ("same", "new")] {
                assert_eq!(fs::read_to_string(dst.join("demo").join(file)).unwrap(), content);
            }
            assert_eq!(src.exists(), copy);
            if copy {
                assert_eq!(fs::read_to_string(src.join("demo/same")).unwrap(), "new");
            }
        });
    }
}

#[test]
fn partial_failure_keeps_completed_entries() {
    for name in ["move_path", "copy_path"] {
        workspace(&format!("partial-{name}"), |cwd| {
            fs::create_dir(cwd.join("src")).unwrap();
            fs::create_dir_all(cwd.join("dst/z")).unwrap();
            for item in ["a", "z"] {
                fs::write(cwd.join("src").join(item), item).unwrap();
            }
            let mut args = json!({"source":"src","destination":"dst","overwrite":true});
            if name == "copy_path" {
                args["recursive"] = json!(true);
            }
            let error = invoke(cwd, name, args).unwrap_err();
            assert!(
                error.contains("已完成") && error.contains("类型冲突") && error.contains("dst") && error.contains("z"),
                "{error}"
            );
            assert_eq!(fs::read_to_string(cwd.join("dst/a")).unwrap(), "a");
            assert!(cwd.join("src/z").is_file() && cwd.join("dst/z").is_dir());
            assert_eq!(cwd.join("src/a").exists(), name == "copy_path");
        });
    }
}
#[test]
fn overwriting_an_alias_does_not_truncate_the_source() {
    workspace("alias", |cwd| {
        let file = cwd.join("original");
        fs::write(&file, "keep").unwrap();
        fs::hard_link(&file, cwd.join("alias")).unwrap();
        for name in ["copy_path", "move_path"] {
            assert!(invoke(cwd, name, json!({"source":"original","destination":"alias","overwrite":true})).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), "keep");
        }
    });
}

#[test]
fn long_transfer_preview_keeps_both_names_and_flags() {
    let prefix = "目录/".repeat(50);
    let args = json!({"source":format!("{prefix}原文.txt"),"destination":format!("{prefix}副本.txt"),"overwrite":true,"recursive":true});
    let tool = RegisteredTool::new(CopyPath);
    let preview = tool.prepare(&args.to_string()).unwrap().description;
    for part in ["覆盖", "递归", "原文.txt", "副本.txt"] {
        assert!(preview.contains(part), "{preview}");
    }
}
