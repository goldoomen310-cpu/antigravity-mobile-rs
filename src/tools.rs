use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub name: String,
    pub output: String,
    pub is_error: bool,
}

fn resolve_safe_path(workspace: &Path, raw: &str) -> Result<PathBuf, String> {
    let candidate = Path::new(raw);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace.join(candidate)
    };
    Ok(joined)
}

pub async fn execute_tool(workspace: &Path, call: &ToolCall) -> ToolResult {
    let res = match call.name.as_str() {
        "read_file" => {
            let path = call.args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            read_file(workspace, path).await
        }
        "write_file" => {
            let path = call.args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let content = call.args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            write_file(workspace, path, content).await
        }
        "list_dir" => {
            let path = call.args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            list_dir(workspace, path)
        }
        "search_files" => {
            let query = call.args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            search_files(workspace, query)
        }
        "run_command" => {
            let cmd = call.args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            run_command(workspace, cmd).await
        }
        other => Err(format!("Unknown tool: {other}")),
    };

    match res {
        Ok(output) => ToolResult {
            name: call.name.clone(),
            output,
            is_error: false,
        },
        Err(err) => ToolResult {
            name: call.name.clone(),
            output: err,
            is_error: true,
        },
    }
}

async fn read_file(workspace: &Path, raw_path: &str) -> Result<String, String> {
    let path = resolve_safe_path(workspace, raw_path)?;
    tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))
}

async fn write_file(workspace: &Path, raw_path: &str, content: &str) -> Result<String, String> {
    let path = resolve_safe_path(workspace, raw_path)?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create parent dirs: {e}"))?;
    }
    tokio::fs::write(&path, content)
        .await
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(format!("Wrote {} bytes to {}", content.len(), path.display()))
}

fn list_dir(workspace: &Path, raw_path: &str) -> Result<String, String> {
    let path = resolve_safe_path(workspace, raw_path)?;
    let mut entries = Vec::new();
    for entry in WalkDir::new(&path).max_depth(3).into_iter().flatten() {
        let rel = entry.path().strip_prefix(workspace).unwrap_or(entry.path());
        let kind = if entry.file_type().is_dir() { "dir" } else { "file" };
        entries.push(format!("[{kind}] {}", rel.display()));
        if entries.len() >= 200 {
            entries.push("... (truncated)".to_string());
            break;
        }
    }
    Ok(entries.join("\n"))
}

fn search_files(workspace: &Path, query: &str) -> Result<String, String> {
    if query.is_empty() {
        return Err("Query cannot be empty".into());
    }
    let mut hits = Vec::new();
    for entry in WalkDir::new(workspace).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.to_string_lossy().contains("/target/") || path.to_string_lossy().contains("/.git/") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            for (idx, line) in text.lines().enumerate() {
                if line.contains(query) {
                    let rel = path.strip_prefix(workspace).unwrap_or(path);
                    hits.push(format!("{}:{}: {}", rel.display(), idx + 1, line.trim()));
                    if hits.len() >= 60 {
                        return Ok(hits.join("\n"));
                    }
                }
            }
        }
    }
    if hits.is_empty() {
        Ok("No matches found.".into())
    } else {
        Ok(hits.join("\n"))
    }
}

pub async fn run_command(workspace: &Path, command: &str) -> Result<String, String> {
    let shell = if cfg!(target_os = "android") {
        "/system/bin/sh"
    } else {
        "sh"
    };
    let output = Command::new(shell)
        .arg("-c")
        .arg(command)
        .current_dir(workspace)
        .env("TMPDIR", std::env::temp_dir())
        .output()
        .await
        .map_err(|e| format!("Failed to spawn command: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(format!(
        "exit: {}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status.code().unwrap_or(-1),
        stdout.trim(),
        stderr.trim()
    ))
}

pub fn gemini_tool_declarations() -> Value {
    json!([{
        "functionDeclarations": [
            {
                "name": "read_file",
                "description": "Read a UTF-8 file from the workspace.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": { "path": { "type": "STRING" } },
                    "required": ["path"]
                }
            },
            {
                "name": "write_file",
                "description": "Create or overwrite a file in the workspace.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "path": { "type": "STRING" },
                        "content": { "type": "STRING" }
                    },
                    "required": ["path", "content"]
                }
            },
            {
                "name": "list_dir",
                "description": "List files and directories up to 3 levels deep.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": { "path": { "type": "STRING" } }
                }
            },
            {
                "name": "search_files",
                "description": "Search for a text substring across workspace files.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": { "query": { "type": "STRING" } },
                    "required": ["query"]
                }
            },
            {
                "name": "run_command",
                "description": "Run a shell command inside the workspace.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": { "command": { "type": "STRING" } },
                    "required": ["command"]
                }
            }
        ]
    }])
}
