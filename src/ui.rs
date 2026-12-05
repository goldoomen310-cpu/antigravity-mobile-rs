use crate::adb::{discover_wireless_adb, AdbService};
use crate::agent::{run_agent_turn, AgentEvent, ChatMessage, ExecutionPolicy};
use crate::tools::{execute_tool, run_command, ToolCall};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, TextStyle, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

// Antigravity Dark Slate Palette
const BG_BASE: Color32 = Color32::from_rgb(13, 17, 23);       // #0D1117
const BG_SURFACE: Color32 = Color32::from_rgb(22, 27, 34);    // #161B22
const BG_ELEVATED: Color32 = Color32::from_rgb(30, 36, 46);   // #1E242E
const BG_USER_BUBBLE: Color32 = Color32::from_rgb(26, 47, 82);// #1A2F52
const BORDER_SUBTLE: Color32 = Color32::from_rgb(44, 52, 64); // #2C3440
const ACCENT_BLUE: Color32 = Color32::from_rgb(59, 130, 246); // #3B82F6
const ACCENT_SOFT: Color32 = Color32::from_rgb(96, 165, 250); // #60A5FA
const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 246, 252);
const TEXT_MUTED: Color32 = Color32::from_rgb(139, 148, 158);
const STATUS_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const STATUS_AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const STATUS_RED: Color32 = Color32::from_rgb(248, 113, 113);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Tab {
    Agent,
    Files,
    Terminal,
    Settings,
}

#[derive(Serialize, Deserialize)]
struct SavedConfig {
    api_key: String,
    model: String,
    workspace: String,
    turbo: bool,
}

fn config_path() -> PathBuf {
    if cfg!(target_os = "android") {
        PathBuf::from("/data/data/com.goldoomen.antigravity/files/config.json")
    } else {
        std::env::temp_dir().join("antigravity_mobile_rs_config.json")
    }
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
    selected_file_preview: Option<(String, String)>,
    style_applied: bool,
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

        let mut api_key = std::env::var("GEMINI_API_KEY").unwrap_or_default();
        let mut model = "gemini-2.5-flash".to_string();
        let mut workspace = default_ws;
        let mut policy = ExecutionPolicy::ReviewCommands;

        if let Ok(raw) = std::fs::read_to_string(config_path()) {
            if let Ok(cfg) = serde_json::from_str::<SavedConfig>(&raw) {
                if !cfg.api_key.is_empty() {
                    api_key = cfg.api_key;
                }
                if !cfg.model.is_empty() {
                    model = cfg.model;
                }
                if !cfg.workspace.is_empty() {
                    workspace = cfg.workspace;
                }
                policy = if cfg.turbo {
                    ExecutionPolicy::Turbo
                } else {
                    ExecutionPolicy::ReviewCommands
                };
            }
        }

        Self {
            rt: Runtime::new().expect("Tokio runtime"),
            tab: Tab::Agent,
            api_key,
            model,
            workspace,
            policy,
            prompt: String::new(),
            messages: vec![ChatMessage {
                role: "assistant".into(),
                text: "Antigravity Mobile is ready. Describe a task, inspect workspace files, or switch to Settings to set your Gemini API key.".into(),
            }],
            status: "Idle".into(),
            pending_approval: None,
            rx: None,
            terminal_cmd: "ls -la".into(),
            terminal_out: String::new(),
            adb_services: Vec::new(),
            adb_status: "Tap Scan to discover Wireless Debugging endpoints".into(),
            selected_file_preview: None,
            style_applied: false,
        }
    }

    fn save_config(&self) {
        let path = config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let cfg = SavedConfig {
            api_key: self.api_key.clone(),
            model: self.model.clone(),
            workspace: self.workspace.clone(),
            turbo: self.policy == ExecutionPolicy::Turbo,
        };
        if let Ok(json) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(path, json);
        }
    }

    fn apply_mobile_theme(&mut self, ctx: &egui::Context) {
        if self.style_applied {
            return;
        }
        self.style_applied = true;

        let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
        style.text_styles = [
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Body, FontId::proportional(15.5)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
        ]
        .into();

        style.spacing.item_spacing = Vec2::new(10.0, 10.0);
        style.spacing.button_padding = Vec2::new(14.0, 10.0);
        style.spacing.interact_size = Vec2::new(44.0, 42.0);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_BASE;
        visuals.window_fill = BG_SURFACE;
        visuals.extreme_bg_color = BG_ELEVATED;
        visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);

        visuals.widgets.inactive.bg_fill = BG_ELEVATED;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(10);

        visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 50, 66);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
        visuals.widgets.active.bg_fill = ACCENT_BLUE;
        visuals.widgets.active.corner_radius = CornerRadius::same(10);
        visuals.selection.bg_fill = ACCENT_BLUE;

        style.visuals = visuals;
        ctx.set_style_of(egui::Theme::Dark, style);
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
                            text: format!("Tool `{name}`:\n{summary}"),
                        });
                    }
                    AgentEvent::ApprovalRequired(call) => {
                        self.pending_approval = Some(call);
                        self.status = "Awaiting approval".into();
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.apply_mobile_theme(ui.ctx());
        self.poll_agent();
        if self.rx.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
        }

        let top_inset = if cfg!(target_os = "android") { 38.0 } else { 8.0 };
        let bottom_inset = if cfg!(target_os = "android") { 20.0 } else { 8.0 };

        egui::Frame::new()
            .fill(BG_BASE)
            .inner_margin(Margin {
                left: 14,
                right: 14,
                top: top_inset as i8,
                bottom: bottom_inset as i8,
            })
            .show(ui, |ui| {
                // Header Bar
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Antigravity").size(19.0).strong().color(TEXT_PRIMARY));
                            ui.add_space(6.0);
                            let status_color = if self.status == "Idle" {
                                STATUS_GREEN
                            } else if self.status == "Error" {
                                STATUS_RED
                            } else {
                                STATUS_AMBER
                            };
                            ui.label(RichText::new(format!("● {}", self.status)).size(13.0).color(status_color));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mode_text = if self.policy == ExecutionPolicy::Turbo {
                                    "Turbo"
                                } else {
                                    "Review"
                                };
                                ui.label(RichText::new(mode_text).size(12.5).color(ACCENT_SOFT));
                                ui.label(RichText::new(&self.model).size(12.5).color(TEXT_MUTED));
                            });
                        });
                    });

                ui.add_space(8.0);

                // Main Content Area (leaves room for bottom nav + optional composer)
                let nav_height = 56.0;
                let composer_height = if self.tab == Tab::Agent { 64.0 } else { 0.0 };
                let content_height = (ui.available_height() - nav_height - composer_height - 12.0).max(140.0);

                ui.allocate_ui(Vec2::new(ui.available_width(), content_height), |ui| {
                    match self.tab {
                        Tab::Agent => {
                            egui::ScrollArea::vertical()
                                .stick_to_bottom(true)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for msg in &self.messages {
                                        let is_user = msg.role == "user";
                                        let bg = if is_user { BG_USER_BUBBLE } else { BG_SURFACE };
                                        let border = if is_user { ACCENT_BLUE } else { BORDER_SUBTLE };
                                        let label = if is_user { "You" } else { "Antigravity" };
                                        let label_color = if is_user { ACCENT_SOFT } else { STATUS_GREEN };

                                        egui::Frame::new()
                                            .fill(bg)
                                            .stroke(Stroke::new(1.0, border))
                                            .corner_radius(CornerRadius::same(14))
                                            .inner_margin(Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(RichText::new(label).size(12.5).strong().color(label_color));
                                                ui.add_space(3.0);
                                                ui.label(RichText::new(&msg.text).color(TEXT_PRIMARY));
                                            });
                                        ui.add_space(8.0);
                                    }

                                    if let Some(call) = self.pending_approval.clone() {
                                        egui::Frame::new()
                                            .fill(BG_ELEVATED)
                                            .stroke(Stroke::new(1.5, STATUS_AMBER))
                                            .corner_radius(CornerRadius::same(14))
                                            .inner_margin(Margin::symmetric(14, 12))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(RichText::new("Command Approval Required").strong().color(STATUS_AMBER));
                                                ui.add_space(4.0);
                                                ui.monospace(call.args["command"].as_str().unwrap_or(""));
                                                ui.add_space(8.0);
                                                ui.horizontal(|ui| {
                                                    if ui.button(RichText::new("Approve").color(STATUS_GREEN)).clicked() {
                                                        let ws = PathBuf::from(&self.workspace);
                                                        let res = self.rt.block_on(execute_tool(&ws, &call));
                                                        self.messages.push(ChatMessage {
                                                            role: "assistant".into(),
                                                            text: format!("Approved `{}`:\n{}", res.name, res.output),
                                                        });
                                                        self.pending_approval = None;
                                                        self.status = "Idle".into();
                                                    }
                                                    if ui.button(RichText::new("Deny").color(STATUS_RED)).clicked() {
                                                        self.pending_approval = None;
                                                        self.status = "Idle".into();
                                                    }
                                                });
                                            });
                                    }
                                });
                        }
                        Tab::Files => {
                            egui::Frame::new()
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::symmetric(14, 12))
                                .show(ui, |ui| {
                                    ui.set_min_size(ui.available_size());
                                    ui.label(RichText::new(format!("Workspace: {}", self.workspace)).size(13.5).color(ACCENT_SOFT));
                                    ui.separator();
                                    if let Some((name, content)) = &self.selected_file_preview {
                                        if ui.button("← Back to files").clicked() {
                                            self.selected_file_preview = None;
                                        } else {
                                            ui.label(RichText::new(name).strong());
                                            egui::ScrollArea::vertical().show(ui, |ui| {
                                                ui.monospace(content);
                                            });
                                        }
                                    } else if let Ok(entries) = std::fs::read_dir(&self.workspace) {
                                        egui::ScrollArea::vertical().show(ui, |ui| {
                                            for entry in entries.flatten().take(120) {
                                                let name = entry.file_name().to_string_lossy().to_string();
                                                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                                                let icon = if is_dir { "📁" } else { "📄" };
                                                if ui.selectable_label(false, format!("{icon} {name}")).clicked() && !is_dir {
                                                    if let Ok(text) = std::fs::read_to_string(entry.path()) {
                                                        let preview: String = text.chars().take(8000).collect();
                                                        self.selected_file_preview = Some((name, preview));
                                                    }
                                                }
                                            }
                                        });
                                    } else {
                                        ui.label(RichText::new("Cannot read workspace directory. Grant storage access or update path in Settings.").color(STATUS_AMBER));
                                    }
                                });
                        }
                        Tab::Terminal => {
                            egui::Frame::new()
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::symmetric(14, 12))
                                .show(ui, |ui| {
                                    ui.set_min_size(ui.available_size());
                                    ui.horizontal(|ui| {
                                        let w = (ui.available_width() - 88.0).max(120.0);
                                        ui.add_sized([w, 42.0], egui::TextEdit::singleline(&mut self.terminal_cmd));
                                        if ui.add_sized([78.0, 42.0], egui::Button::new("Run").fill(ACCENT_BLUE)).clicked() {
                                            let ws = PathBuf::from(&self.workspace);
                                            let cmd = self.terminal_cmd.clone();
                                            match self.rt.block_on(run_command(&ws, &cmd)) {
                                                Ok(out) => self.terminal_out = out,
                                                Err(e) => self.terminal_out = e,
                                            }
                                        }
                                    });
                                    ui.separator();
                                    egui::ScrollArea::vertical().show(ui, |ui| {
                                        ui.monospace(&self.terminal_out);
                                    });
                                });
                        }
                        Tab::Settings => {
                            egui::Frame::new()
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::symmetric(14, 12))
                                .show(ui, |ui| {
                                    ui.set_min_size(ui.available_size());
                                    egui::ScrollArea::vertical().show(ui, |ui| {
                                        ui.label(RichText::new("Gemini API Key").strong());
                                        ui.add_sized([ui.available_width(), 42.0], egui::TextEdit::singleline(&mut self.api_key).password(true));
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Model").strong());
                                        ui.add_sized([ui.available_width(), 42.0], egui::TextEdit::singleline(&mut self.model));
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Workspace Path").strong());
                                        ui.add_sized([ui.available_width(), 42.0], egui::TextEdit::singleline(&mut self.workspace));
                                        ui.add_space(10.0);
                                        ui.label(RichText::new("Execution Policy").strong());
                                        ui.horizontal(|ui| {
                                            ui.radio_value(&mut self.policy, ExecutionPolicy::ReviewCommands, "Review Commands");
                                            ui.radio_value(&mut self.policy, ExecutionPolicy::Turbo, "Turbo (Auto-run)");
                                        });
                                        ui.add_space(10.0);
                                        if ui.add_sized([ui.available_width(), 44.0], egui::Button::new("Save Settings").fill(ACCENT_BLUE)).clicked() {
                                            self.save_config();
                                            self.status = "Saved".into();
                                        }
                                        ui.add_space(12.0);
                                        ui.separator();
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Wireless Debugging (mDNS)").strong());
                                        if ui.add_sized([ui.available_width(), 44.0], egui::Button::new("Scan Wireless ADB")).clicked() {
                                            match discover_wireless_adb(1500) {
                                                Ok(list) => {
                                                    self.adb_status = format!("Found {} service(s)", list.len());
                                                    self.adb_services = list;
                                                }
                                                Err(e) => self.adb_status = e,
                                            }
                                        }
                                        ui.label(RichText::new(&self.adb_status).color(TEXT_MUTED));
                                        for svc in &self.adb_services {
                                            ui.monospace(format!("{} -> {}:{}", svc.service_type, svc.host, svc.port));
                                        }
                                    });
                                });
                        }
                    }
                });

                // Docked Bottom Composer (Agent tab only)
                if self.tab == Tab::Agent {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 88.0).max(120.0);
                                let resp = ui.add_sized(
                                    [w, 44.0],
                                    egui::TextEdit::singleline(&mut self.prompt)
                                        .hint_text("Ask Antigravity to build, edit, or debug..."),
                                );
                                let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let send_clicked = ui.add_sized(
                                    [78.0, 44.0],
                                    egui::Button::new(RichText::new("Send").strong().color(TEXT_PRIMARY)).fill(ACCENT_BLUE),
                                ).clicked();
                                if enter_pressed || send_clicked {
                                    self.send_prompt();
                                }
                            });
                        });
                }

                ui.add_space(6.0);

                // Bottom Navigation Bar
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let tab_w = ((ui.available_width() - 24.0) / 4.0).max(60.0);
                        ui.horizontal(|ui| {
                            for (t, label) in [
                                (Tab::Agent, "Agent"),
                                (Tab::Files, "Files"),
                                (Tab::Terminal, "Terminal"),
                                (Tab::Settings, "Settings"),
                            ] {
                                let selected = self.tab == t;
                                let fill = if selected { ACCENT_BLUE } else { Color32::TRANSPARENT };
                                let txt = RichText::new(label).size(14.0).color(if selected { TEXT_PRIMARY } else { TEXT_MUTED });
                                if ui.add_sized([tab_w, 40.0], egui::Button::new(txt).fill(fill)).clicked() {
                                    self.tab = t;
                                }
                            }
                        });
                    });
            });
    }
}
