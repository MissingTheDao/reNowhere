//! "Own tools" (0.2.5: folders the player sets instead of the downloads, so setup still
//! works when a download fails or the launcher is out of date): the player's own Ghidra / Java / Rust (Windows also
//! Python, llvm-mingw, CMake) folders, kept in launcher.cfg (`tool.<key>` = folder, `tool.<key>.use` = yes|no), passed
//! to tools/build_game.py as `--tool <key>=<folder>`, and checked with its `--check-tools` (TOOL lines).
//! Drafted by the local model from a spec; review fixes: the config's own Cfg (a copy was drafted), the key names, a
//! TOOL line without text, ERROR read from stdout, a tool turned on without a folder.
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::setup::Cfg;

pub struct ToolDef {
    pub key: &'static str,
    pub label: &'static str,
    pub pinned: &'static str,
}

const LINUX_TOOLS: &[ToolDef] = &[
    ToolDef {
        key: "ghidra",
        label: "Ghidra",
        pinned: "12.2",
    },
    ToolDef {
        key: "java",
        label: "Java (JDK)",
        pinned: "25.0.5.1",
    },
    ToolDef {
        key: "rust",
        label: "Rust toolchain",
        pinned: "1.100.0",
    },
    ToolDef {
        key: "linker",
        label: "Linker (Zig or cc)",
        pinned: "0.17.1",
    },
];

const WINDOWS_TOOLS: &[ToolDef] = &[
    ToolDef {
        key: "python",
        label: "Python",
        pinned: "3.13.17",
    },
    ToolDef {
        key: "ghidra",
        label: "Ghidra",
        pinned: "12.2",
    },
    ToolDef {
        key: "java",
        label: "Java (JDK)",
        pinned: "25.0.5.1",
    },
    ToolDef {
        key: "rust",
        label: "Rust toolchain",
        pinned: "1.100.0",
    },
    ToolDef {
        key: "llvm-mingw",
        label: "llvm-mingw",
        pinned: "20261117",
    },
    ToolDef {
        key: "cmake",
        label: "CMake",
        pinned: "4.5.1",
    },
];

pub fn tools() -> &'static [ToolDef] {
    if cfg!(windows) {
        WINDOWS_TOOLS
    } else {
        LINUX_TOOLS
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub key: &'static str,
    pub path: String,
    pub on: bool,
}

pub fn load(cfg: &Cfg) -> Vec<Own> {
    tools()
        .iter()
        .map(|tool| {
            let key = tool.key;
            let path_key = format!("tool.{key}");
            let use_key = format!("tool.{key}.use");
            let path = cfg.get(&path_key).unwrap_or("").to_string();
            let use_val = cfg.get(&use_key).unwrap_or("no");
            let on = use_val == "yes" && !path.is_empty();
            Own {
                key,
                path,
                on,
            }
        })
        .collect()
}

pub fn set_path(cfg: &mut Cfg, key: &str, path: &str) {
    let path_key = format!("tool.{key}");
    let use_key = format!("tool.{key}.use");
    cfg.set(&path_key, path);
    cfg.set(&use_key, "yes");
}

pub fn toggle(cfg: &mut Cfg, key: &str) -> bool {
    let use_key = format!("tool.{key}.use");
    let use_val = cfg.get(&use_key).unwrap_or("no");
    let has_path = cfg.get(&format!("tool.{key}")).is_some_and(|p| !p.is_empty());
    let new_val = if use_val == "yes" || !has_path { "no" } else { "yes" };
    cfg.set(&use_key, new_val);
    new_val == "yes"
}

pub fn args(cfg: &Cfg) -> Vec<String> {
    let mut result = Vec::new();
    for tool in tools() {
        let key = tool.key;
        let path_key = format!("tool.{key}");
        let use_key = format!("tool.{key}.use");
        let path = cfg.get(&path_key).unwrap_or("");
        let use_val = cfg.get(&use_key).unwrap_or("no");
        if use_val == "yes" && !path.is_empty() {
            result.push("--tool".to_string());
            result.push(format!("{}={}", key, path));
        }
    }
    result
}

pub fn python_override(cfg: &Cfg) -> Option<PathBuf> {
    if cfg!(windows) {
        let path_key = "tool.python";
        let use_key = "tool.python.use";
        let path = cfg.get(path_key)?;
        let use_val = cfg.get(use_key).unwrap_or("no");
        if use_val == "yes" && !path.is_empty() {
            let mut path_buf = PathBuf::from(path);
            path_buf.push("python.exe");
            return Some(path_buf);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub key: String,
    pub status: String,
    pub version: String,
    pub text: String,
}

pub fn parse_tool_line(line: &str) -> Option<Status> {
    let parts: Vec<&str> = line.trim_end_matches(['\r', '\n']).splitn(5, ' ').collect();
    if parts.len() < 4 || parts[0] != "TOOL" {
        return None;
    }
    let key = parts[1].to_string();
    let status = parts[2].to_string();
    let version = parts[3].to_string();
    let text = parts.get(4).unwrap_or(&"").trim().to_string();
    Some(Status {
        key,
        status,
        version,
        text,
    })
}

pub fn check(py: &Path, tree: &Path, args: &[String]) -> Result<Vec<Status>, String> {
    let mut cmd = Command::new(py);
    cmd.arg(tree.join("tools").join("build_game.py"))
        .arg("--check-tools")
        .args(args)
        .env("PYTHONUTF8", "1")
        .current_dir(tree);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let output = cmd.output().map_err(|e| {
        format!("The tool check did not start ({}: {}).", py.display(), e)
    })?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    if let Some(e) = stdout.lines().find_map(|l| l.strip_prefix("ERROR ")) {
        return Err(e.trim().to_string());
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "The tool check failed: {}",
            stderr.lines().rev().find(|s| !s.trim().is_empty()).unwrap_or("unknown error")
        ));
    }

    let mut statuses = Vec::new();
    for line in stdout.lines() {
        if let Some(status) = parse_tool_line(line) {
            statuses.push(status);
        }
    }

    Ok(statuses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;

    #[test]
    fn test_load_empty() {
        let cfg = Cfg { map: BTreeMap::new() };
        let result = load(&cfg);
        let expected: Vec<Own> = tools()
            .iter()
            .map(|tool| Own {
                key: tool.key,
                path: String::new(),
                on: false,
            })
            .collect();
        assert_eq!(result, expected);
    }

    #[test]
    fn test_set_path_and_load() {
        let mut cfg = Cfg { map: BTreeMap::new() };
        set_path(&mut cfg, "ghidra", "/x/g");
        let result = load(&cfg);
        assert_eq!(result.iter().find(|o| o.key == "ghidra"), Some(&Own { key: "ghidra", path: "/x/g".to_string(), on: true }));
        assert!(result.iter().filter(|o| o.key != "ghidra").all(|o| !o.on));
        assert_eq!(args(&cfg), vec!["--tool".to_string(), "ghidra=/x/g".to_string()]);
    }

    #[test]
    fn test_toggle() {
        let mut cfg = Cfg { map: BTreeMap::new() };
        assert!(!toggle(&mut cfg, "ghidra"), "no folder: stays off");
        assert!(args(&cfg).is_empty());
        set_path(&mut cfg, "ghidra", "/g");
        assert!(!toggle(&mut cfg, "ghidra"));
        assert!(args(&cfg).is_empty());
        assert!(toggle(&mut cfg, "ghidra"));
        assert_eq!(load(&cfg).iter().find(|o| o.key == "ghidra").map(|o| o.path.as_str()), Some("/g"), "the folder is kept");
    }

    #[test]
    fn test_args_order() {
        let mut cfg = Cfg { map: BTreeMap::new() };
        set_path(&mut cfg, "java", "/java/path");
        set_path(&mut cfg, "ghidra", "/ghidra/path");
        let result = args(&cfg);
        assert_eq!(
            result,
            vec![
                "--tool".to_string(),
                "ghidra=/ghidra/path".to_string(),
                "--tool".to_string(),
                "java=/java/path".to_string(),
            ]
        );
    }

    #[test]
    fn test_parse_tool_line() {
        let line = "TOOL java warn 21.0.1 Java 21.0.1 instead of the pinned 25.0.5.1: allowed";
        let result = parse_tool_line(line);
        assert_eq!(
            result,
            Some(Status {
                key: "java".to_string(),
                status: "warn".to_string(),
                version: "21.0.1".to_string(),
                text: "Java 21.0.1 instead of the pinned 25.0.5.1: allowed".to_string(),
            })
        );

        let line = "TOOL rust ok 1.100.0";
        let result = parse_tool_line(line);
        assert_eq!(
            result,
            Some(Status {
                key: "rust".to_string(),
                status: "ok".to_string(),
                version: "1.100.0".to_string(),
                text: "".to_string(),
            })
        );

        let line = "STAGE x start";
        let result = parse_tool_line(line);
        assert_eq!(result, None);
    }

    #[cfg(unix)]
    #[test]
    fn test_check() {
        use std::fs::File;
        use std::io::Write;
        let temp_dir = std::env::temp_dir();
        let pid = std::process::id();
        let test_dir = temp_dir.join(format!("owntools_test_{}", pid));
        let _ = fs::remove_dir_all(&test_dir);
        fs::create_dir_all(&test_dir).unwrap();
        let py_script_path = test_dir.join("tools").join("build_game.py");
        fs::create_dir_all(py_script_path.parent().unwrap()).unwrap();
        let mut file = File::create(&py_script_path).unwrap();
        writeln!(file, "#!/usr/bin/env python3").unwrap();
        writeln!(file, "print('TOOL ghidra ok 12.2 ')").unwrap();
        writeln!(file, "print('TOOL java error ? folder not found: /nope')").unwrap();
        let output = check(&PathBuf::from("python3"), &test_dir, &[]);
        assert!(output.is_ok());
        let statuses = output.unwrap();
        assert_eq!(statuses.len(), 2);
        assert_eq!(statuses[0].key, "ghidra");
        assert_eq!(statuses[0].status, "ok");
        assert_eq!(statuses[0].version, "12.2");
        assert_eq!(statuses[0].text, "");
        assert_eq!(statuses[1].key, "java");
        assert_eq!(statuses[1].status, "error");
        assert_eq!(statuses[1].version, "?");
        assert_eq!(statuses[1].text, "folder not found: /nope");

        // Test error case
        let mut file = File::create(&py_script_path).unwrap();
        writeln!(file, "#!/usr/bin/env python3").unwrap();
        writeln!(file, "import sys; print('ERROR bad --tool'); sys.exit(1)").unwrap();
        let output = check(&PathBuf::from("python3"), &test_dir, &[]);
        assert!(output.is_err());
        assert_eq!(output.unwrap_err(), "bad --tool");
        // a driver that fails without an ERROR line: its last stderr line
        let mut file = File::create(&py_script_path).unwrap();
        writeln!(file, "import sys; sys.stderr.write('Traceback\\nboom\\n'); sys.exit(2)").unwrap();
        assert_eq!(check(&PathBuf::from("python3"), &test_dir, &[]).unwrap_err(), "The tool check failed: boom");

        fs::remove_dir_all(&test_dir).unwrap();
    }
}
