fn main() {
    #[cfg(target_os = "macos")]
    {
        // Embed Info.plist into the dev/CLI binary's __TEXT,__info_plist section
        // so macOS TCC finds NSMicrophoneUsageDescription & NSSpeechRecognitionUsageDescription
        // during `tauri dev` instead of terminating the process with SIGABRT when
        // WebKit accesses the microphone.
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let plist_path = std::path::Path::new(&manifest_dir).join("Info.plist");
        if plist_path.exists() {
            println!("cargo:rerun-if-changed=Info.plist");
            println!(
                "cargo:rustc-link-arg-bin=clifpad=-Wl,-sectcreate,__TEXT,__info_plist,{}",
                plist_path.display()
            );
        }
    }

    tauri_build::build()
}
