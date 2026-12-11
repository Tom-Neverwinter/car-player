// The app's version, for the update check: versionName in the Android manifest, the one place it is kept.
fn main() {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../android/AndroidManifest.xml");
    println!("cargo:rerun-if-changed={manifest}");
    let text = std::fs::read_to_string(manifest).expect("android/AndroidManifest.xml");
    let at = text.find("android:versionName=\"").expect("versionName in the manifest") + "android:versionName=\"".len();
    let version = &text[at..at + text[at..].find('"').expect("closing quote")];
    println!("cargo:rustc-env=SNOWBEAT_VERSION={version}");
    // AcoustID's application key, from the untracked .env (empty when absent: identifying by sound is then off)
    let env = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.env");
    println!("cargo:rerun-if-changed={env}");
    let key = std::fs::read_to_string(env)
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("ACOUSTID_API_KEY=").map(|v| v.trim().to_string()))
        .unwrap_or_default();
    println!("cargo:rustc-env=ACOUSTID_KEY={key}");
}
