//! Identité de la compilation, écrite dans le journal au démarrage.

/// Version applicative déclarée dans `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// SHA du commit compilé par la CI (`GITHUB_SHA`), ou `local` hors CI.
pub const COMMIT: &str = match option_env!("ATELIER_COMMIT") {
    Some(commit) => commit,
    None => "local",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_commit_are_not_empty() {
        assert!(!VERSION.is_empty());
        assert!(!COMMIT.is_empty());
    }
}
