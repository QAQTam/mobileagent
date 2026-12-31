//! In-process sandbox shell.
//!
//! This is not a Bash process. HarmonyOS HAPs cannot exec a bundled ELF, and
//! Niubash/Rubash expect `fork`/`exec` plus a Windows or Termux userspace.
//! Commands here call [`SandboxFs`] directly. A later uutils port should replace
//! the `ls`/`cat` bodies with library calls, not with applet binaries.

use crate::ToolError;
use crate::sandbox::SandboxFs;

/// Runs one sandbox command. Metacharacters and extra commands are rejected.
pub fn exec_line(fs: &SandboxFs, line: &str) -> Result<String, ToolError> {
    let line = line.trim();
    if line.is_empty() {
        return Err(ToolError::Shell("empty command".to_owned()));
    }
    if line
        .chars()
        .any(|ch| matches!(ch, '|' | ';' | '&' | '<' | '>' | '`' | '\n'))
    {
        return Err(ToolError::Shell(
            "pipes, redirects, and command lists are not available in sandbox_sh".to_owned(),
        ));
    }
    let argv = split_words(line)?;
    if argv.is_empty() {
        return Err(ToolError::Shell("empty command".to_owned()));
    }
    match argv[0].as_str() {
        "pwd" => {
            if argv.len() != 1 {
                return Err(ToolError::Shell("pwd takes no arguments".to_owned()));
            }
            Ok(".\n".to_owned())
        }
        "echo" => Ok(format!("{}\n", argv[1..].join(" "))),
        "ls" => {
            let path = match argv.len() {
                1 => ".",
                2 => argv[1].as_str(),
                _ => return Err(ToolError::Shell("ls accepts at most one path".to_owned())),
            };
            let entries = fs.list_dir(path, 200)?;
            if entries.is_empty() {
                return Ok(String::new());
            }
            let mut out = String::new();
            for entry in entries {
                let kind = if entry.is_dir { "d" } else { "f" };
                out.push_str(&format!("{kind} {:>8} {}\n", entry.size_bytes, entry.path));
            }
            Ok(out)
        }
        "cat" => {
            if argv.len() != 2 {
                return Err(ToolError::Shell("cat requires exactly one path".to_owned()));
            }
            let text = fs.read_text(&argv[1])?;
            if text.ends_with('\n') {
                Ok(text)
            } else {
                Ok(format!("{text}\n"))
            }
        }
        other => Err(ToolError::Shell(format!(
            "unsupported command: {other} (available: pwd, echo, ls, cat)"
        ))),
    }
}

fn split_words(line: &str) -> Result<Vec<String>, ToolError> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if quote.is_some() {
        return Err(ToolError::Shell("unclosed quote".to_owned()));
    }
    if !current.is_empty() {
        words.push(current);
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::SandboxFs;

    fn sandbox() -> (tempfile::TempDir, SandboxFs) {
        let dir = tempfile::tempdir().unwrap();
        let fs = SandboxFs::new(dir.path()).unwrap();
        (dir, fs)
    }

    #[test]
    fn echo_ls_and_cat_stay_inside_the_sandbox() {
        let (_dir, fs) = sandbox();
        fs.write_text("notes/l3.txt", "hello-l3").unwrap();
        assert_eq!(exec_line(&fs, "echo hello shell").unwrap(), "hello shell\n");
        let listed = exec_line(&fs, "ls notes").unwrap();
        assert!(listed.contains("notes/l3.txt"));
        assert_eq!(exec_line(&fs, "cat notes/l3.txt").unwrap(), "hello-l3\n");
    }

    #[test]
    fn rejects_escape_pipes_and_unknown_commands() {
        let (_dir, fs) = sandbox();
        assert!(exec_line(&fs, "ls ../").is_err());
        assert!(exec_line(&fs, "cat ../escape.txt").is_err());
        assert!(exec_line(&fs, "ls | cat").is_err());
        assert!(
            exec_line(&fs, "rm l3.txt")
                .unwrap_err()
                .to_string()
                .contains("unsupported")
        );
    }
}
