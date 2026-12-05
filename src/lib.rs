pub mod adb;
pub mod agent;
pub mod tools;
pub mod ui;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: eframe::winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_min_level(log::Level::Info),
    );
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    eframe::run_native(
        "Antigravity Mobile",
        options,
        Box::new(|cc| Ok(Box::new(ui::AntigravityApp::new(cc)))),
    )
    .expect("Failed to start Antigravity Mobile");
}
