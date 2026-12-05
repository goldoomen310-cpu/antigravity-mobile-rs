use crate::adb::{discover_wireless_adb, AdbService};
use crate::agent::{run_agent_turn, AgentEvent, ChatMessage, ExecutionPolicy};
use crate::tools::{execute_tool, run_command, ToolCall};
use eframe::egui;
use std::path::PathBuf;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

#[derive(Debug, PartialEq, Eq)]
enum Tab {
    Agent,
    Files,
    Terminal,
    Settings,
}

pub struct AntigravityApp {
    rt: Runtime,
    tab: Tab,
    api_key: String,
    model: String,
    workspace: String,
    policy: ExecutionPolicy,
    prompt: String,
    messages: Vec<ChatMessage>,
    status: String,
    pending_approval: Option<ToolCall>,
    rx: Option<mpsc::UnboundedReceiver<AgentEvent>>,
    terminal_cmd: String,
    terminal_out: String,
    adb_services: Vec<AdbService>,
    adb_status: String,
}

impl AntigravityApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let default_ws = if cfg!(target_os = "android") {
            "/sdcard/Documents".to_string()
        } else {
            std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| ".".to_string())
        };
        Self {
            rt: Runtime::new().expect("Tokio runtime"),
            tab: Tab::Agent,
            api_key: std::env::var("GEMINI_API_KEY").unwrap_or_default(),
            model: "gemini-2.5-flash".to_string(),
            workspace: default_ws,
            policy: ExecutionPolicy::ReviewCommands,
            prompt: String::new(),
            messages: vec![ChatMessage {
                role: "assistant".into(),
                text: "Antigravity Mobile (100% Rust) ready. Set your API key in Settings and send a task.".into(),
            }],
            status: "Idle".into(),
            pending_approval: None,
            rx: None,
            terminal_cmd: "ls -la".into(),
            terminal_out: String::new(),
            adb_services: Vec::new(),
            adb_status: "Not scanned yet".into(),
        }
    }

    fn poll_agent(&mut self) {
        let mut finished = false;
        if let Some(rx) = &mut self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    AgentEvent::Status(s) => self.status = s,
                    AgentEvent::AssistantText(t) => {
                        self.messages.push(ChatMessage { role: "assistant".into(), text: t });
                    }
                    AgentEvent::ToolExecuted { name, summary } => {
                        self.messages.push(ChatMessage {
                            role: "assistant".into(),
                            text: format!("[tool: {name}]\n{summary}"),
                        });
                    }
                    AgentEvent::ApprovalRequired(call) => {
                        self.pending_approval = Some(call);
                        self.status = "Awaiting command approval".into();
                    }
                    AgentEvent::Error(e) => {
                        self.messages.push(ChatMessage {
                            role: "assistant".into(),
                            text: format!("Error: {e}"),
                        });
                        self.status = "Error".into();
                    }
                    AgentEvent::Done => {
                        self.status = "Idle".into();
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.rx = None;
        }
    }

    fn send_prompt(&mut self) {
        let text = self.prompt.trim().to_string();
        if text.is_empty() || self.rx.is_some() {
            return;
        }
        self.prompt.clear();
        self.messages.push(ChatMessage { role: "user".into(), text });
        let (tx, rx) = mpsc::unbounded_channel();
        self.rx = Some(rx);
        let api_key = self.api_key.clone();
        let model = self.model.clone();
        let workspace = PathBuf::from(&self.workspace);
        let history = self.messages.clone();
        let policy = self.policy.clone();
        self.rt.spawn(async move {
            run_agent_turn(api_key, model, workspace, history, policy, tx).await;
        });
    }
}

impl eframe::App for AntigravityApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_agent();
        if self.rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        egui::TopBottomPanel::top("nav").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Agent, "Agent");
                ui.selectable_value(&mut self.tab, Tab::Files, "Files");
                ui.selectable_value(&mut self.tab, Tab::Terminal, "Terminal");
                ui.selectable_value(&mut self.tab, Tab::Settings, "ADB & Settings");
                ui.label(format!("| {}", self.status));
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Agent => {
                egui::ScrollArea::vertical().max_height(ui.available_height() - 90.0).show(ui, |ui| {
                    for msg in &self.messages {
                        let prefix = if msg.role == "user" { "You" } else { "Antigravity" };
                        ui.group(|ui| {
                            ui.strong(prefix);
                            ui.label(&msg.text);
                        });
                    }
                    if let Some(call) = self.pending_approval.clone() {
                        ui.group(|ui| {
                            ui.strong("Approve command?");
                            ui.monospace(call.args["command"].as_str().unwrap_or(""));
                            ui.horizontal(|ui| {
                                if ui.button("Approve").clicked() {
                                    let ws = PathBuf::from(&self.workspace);
                                    let res = self.rt.block_on(execute_tool(&ws, &call));
                                    self.messages.push(ChatMessage {
                                        role: "assistant".into(),
                                        text: format!("[approved {}]\n{}", res.name, res.output),
                                    });
                                    self.pending_approval = None;
                                }
                                if ui.button("Deny").clicked() {
                                    self.pending_approval = None;
                                }
                            });
                        });
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.prompt);
                    if ui.button("Send").clicked() {
                        self.send_prompt();
                    }
                });
            }
            Tab::Files => {
                ui.label(format!("Workspace: {}", self.workspace));
                if let Ok(entries) = std::fs::read_dir(&self.workspace) {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for entry in entries.flatten().take(100) {
                            ui.label(entry.file_name().to_string_lossy().to_string());
                        }
                    });
                } else {
                    ui.label("Cannot read workspace directory.");
                }
            }
            Tab::Terminal => {
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.terminal_cmd);
                    if ui.button("Run").clicked() {
                        let ws = PathBuf::from(&self.workspace);
                        let cmd = self.terminal_cmd.clone();
                        match self.rt.block_on(run_command(&ws, &cmd)) {
                            Ok(out) => self.terminal_out = out,
                            Err(e) => self.terminal_out = e,
                        }
                    }
                });
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.monospace(&self.terminal_out);
                });
            }
            Tab::Settings => {
                ui.label("Gemini API Key:");
                ui.add(egui::TextEdit::singleline(&mut self.api_key).password(true));
                ui.label("Model:");
                ui.text_edit_singleline(&mut self.model);
                ui.label("Workspace Path:");
                ui.text_edit_singleline(&mut self.workspace);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.policy, ExecutionPolicy::ReviewCommands, "Review Commands");
                    ui.radio_value(&mut self.policy, ExecutionPolicy::Turbo, "Turbo (Auto-run)");
                });
                ui.separator();
                if ui.button("Scan Wireless ADB (mDNS)").clicked() {
                    match discover_wireless_adb(1500) {
                        Ok(list) => {
                            self.adb_status = format!("Found {} service(s)", list.len());
                            self.adb_services = list;
                        }
                        Err(e) => self.adb_status = e,
                    }
                }
                ui.label(&self.adb_status);
                for svc in &self.adb_services {
                    ui.monospace(format!("{} -> {}:{}", svc.service_type, svc.host, svc.port));
                }
            }
        });
    }
}
