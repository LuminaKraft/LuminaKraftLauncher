pub mod curseforge;
pub mod modrinth;
pub mod extraction;
pub mod integrity;
 
pub use extraction::extract_zip;

/// Player settings the modpack may ship as a default. They are copied on the first
/// install only: an update must not reset the player's keybinds, video settings or
/// server list.
pub fn is_player_settings_file(relative: &std::path::Path) -> bool {
    const FILES: &[&str] = &["options.txt", "optionsof.txt", "optionsshaders.txt", "servers.dat"];
    relative.components().count() == 1
        && relative
            .to_str()
            .map(|name| FILES.contains(&name.to_lowercase().as_str()))
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::is_player_settings_file;
    use std::path::Path;

    #[test]
    fn only_top_level_player_settings_are_kept() {
        assert!(is_player_settings_file(Path::new("options.txt")));
        assert!(is_player_settings_file(Path::new("servers.dat")));
        assert!(!is_player_settings_file(Path::new("config/options.txt")));
        assert!(!is_player_settings_file(Path::new("mods/a.jar")));
    }
}
