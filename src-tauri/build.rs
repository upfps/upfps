fn main() {
    // Права администратора программа добывает сама при запуске (`autostart::startup`):
    // через задачу Планировщика, которую создал установщик, — без окна UAC при каждом
    // запуске с ярлыка; если задачи нет — обычным окном UAC. Поэтому в манифесте обычные права.
    let level = "asInvoker";

    let manifest = include_str!("app.manifest").replace("{{LEVEL}}", level);
    println!("cargo:rerun-if-changed=app.manifest");

    let windows = tauri_build::WindowsAttributes::new().app_manifest(manifest);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
}
