fn main() {
    #[cfg(target_os = "windows")]
    {
        let res_path = std::path::Path::new("app.res");
        if res_path.exists() {
            if let Ok(canon) = std::fs::canonicalize(res_path) {
                // Sur Windows, canonicalize ajoute le préfixe \\?\, le linker MSVC préfère le chemin normal
                let path_str = canon.to_string_lossy().replace(r"\\?\", "");
                println!("cargo:rustc-link-arg={}", path_str);
            }
        }
    }
}
