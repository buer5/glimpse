/// Glimpse's own registrations with Google and Microsoft, for signing in with one click. From the environment,
/// or from `.env.local` beside package.json; without them the settings ask for one of yours.
const SIGN_IN: [&str; 3] = ["GLIMPSE_GOOGLE_CLIENT_ID", "GLIMPSE_GOOGLE_CLIENT_SECRET", "GLIMPSE_MICROSOFT_CLIENT_ID"];

fn main() {
    let file = std::path::Path::new("../.env.local");
    if file.exists() {
        println!("cargo:rerun-if-changed=../.env.local");
    }
    let local = std::fs::read_to_string(file).unwrap_or_default();
    for name in SIGN_IN {
        println!("cargo:rerun-if-env-changed={name}");
        let kept = local.lines().find_map(|line| line.trim().strip_prefix(name)?.trim_start().strip_prefix('='));
        if let Some(value) = std::env::var(name).ok().or(kept.map(str::to_string)) {
            println!("cargo:rustc-env={name}={}", value.split(" #").next().unwrap_or_default().trim().trim_matches('"'));
        }
    }
    tauri_build::build()
}
