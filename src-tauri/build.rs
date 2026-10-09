fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env");
    println!("cargo:rerun-if-changed={}", path.display());
    if let Ok(vars) = dotenvy::from_path_iter(path) {
        for (key, value) in vars.flatten() {
            if [
                "SPOTIFY_CLIENT_ID",
                "SPOTIFY_REDIRECT_URI",
                "LASTFM_API_KEY",
            ]
            .contains(&key.as_str())
            {
                println!("cargo:rustc-env={key}={value}");
            }
        }
    }
}
