use antigravity_mobile_rs::ui::AntigravityApp;

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "Antigravity Mobile (Desktop Preview)",
        options,
        Box::new(|cc| Ok(Box::new(AntigravityApp::new(cc)))),
    )
}

#[cfg(target_os = "android")]
fn main() {}
