use crate::tools::{execute_tool, gemini_tool_declarations, ToolCall};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use tokio::sync::mpsc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionPolicy {
    ReviewCommands,
    Turbo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum AgentEvent {
    Status(String),
    AssistantText(String),
    ToolExecuted { name: String, summary: String },
    ApprovalRequired(ToolCall),
    Error(String),
    Done,
}

pub async fn run_agent_turn(
    api_key: String,
    model: String,
    workspace: PathBuf,
    history: Vec<ChatMessage>,
    policy: ExecutionPolicy,
    tx: mpsc::UnboundedSender<AgentEvent>,
) {
    if api_key.trim().is_empty() {
        let _ = tx.send(AgentEvent::Error("Set your Gemini API key in Settings first.".into()));
        let _ = tx.send(AgentEvent::Done);
        return;
    }

    let client = reqwest::Client::new();
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
    );

    let mut contents: Vec<Value> = history
        .iter()
        .map(|m| {
            json!({
                "role": if m.role == "assistant" { "model" } else { "user" },
                "parts": [{ "text": m.text }]
            })
        })
        .collect();

    for step in 0..8 {
        let _ = tx.send(AgentEvent::Status(format!("Thinking (step {})...", step + 1)));
        let body = json!({
            "contents": contents,
            "tools": gemini_tool_declarations(),
            "systemInstruction": {
                "parts": [{
                    "text": "You are Antigravity Mobile, an autonomous coding agent running natively on Android in Rust. Inspect files before editing, keep edits minimal, and summarize changes clearly."
                }]
            }
        });

        let resp = match client.post(&url).json(&body).send().await {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(AgentEvent::Error(format!("Network error: {e}")));
                break;
            }
        };

        let status = resp.status();
        let json_val: Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(AgentEvent::Error(format!("Invalid JSON ({status}): {e}")));
                break;
            }
        };

        let parts = json_val["candidates"][0]["content"]["parts"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        if parts.is_empty() {
            let err_msg = json_val["error"]["message"]
                .as_str()
                .unwrap_or("Empty model response");
            let _ = tx.send(AgentEvent::Error(err_msg.to_string()));
            break;
        }

        contents.push(json!({ "role": "model", "parts": parts }));

        let mut tool_responses = Vec::new();
        for part in &parts {
            if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                if !text.trim().is_empty() {
                    let _ = tx.send(AgentEvent::AssistantText(text.to_string()));
                }
            }
            if let Some(fc) = part.get("functionCall") {
                let name = fc["name"].as_str().unwrap_or("").to_string();
                let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                let call = ToolCall {
                    id: format!("call_{step}_{name}"),
                    name: name.clone(),
                    args,
                };

                if name == "run_command" && policy == ExecutionPolicy::ReviewCommands {
                    let _ = tx.send(AgentEvent::ApprovalRequired(call));
                    let _ = tx.send(AgentEvent::Done);
                    return;
                }

                let _ = tx.send(AgentEvent::Status(format!("Running {name}...")));
                let result = execute_tool(&workspace, &call).await;
                let preview: String = result.output.chars().take(180).collect();
                let _ = tx.send(AgentEvent::ToolExecuted {
                    name: name.clone(),
                    summary: preview,
                });

                tool_responses.push(json!({
                    "functionResponse": {
                        "name": name,
                        "response": { "output": result.output, "is_error": result.is_error }
                    }
                }));
            }
        }

        if tool_responses.is_empty() {
            break;
        }
        contents.push(json!({ "role": "user", "parts": tool_responses }));
    }

    let _ = tx.send(AgentEvent::Done);
}
