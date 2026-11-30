fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.res");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");

    // La CI fournit le SHA compilé. Il est écrit dans le journal au démarrage
    // pour relier un binaire distribué à son commit.
    if let Ok(sha) = std::env::var("GITHUB_SHA")
        && !sha.is_empty()
    {
        println!("cargo:rustc-env=ATELIER_COMMIT={sha}");
    }

    #[cfg(target_os = "windows")]
    {
        let res_path = std::path::Path::new("app.res");
        if res_path.exists()
            && let Ok(canon) = std::fs::canonicalize(res_path)
        {
            // Sur Windows, canonicalize ajoute le préfixe \\?\, le linker MSVC préfère le chemin normal
            let path_str = canon.to_string_lossy().replace(r"\\?\", "");
            println!("cargo:rustc-link-arg={}", path_str);
        }
    }
}
