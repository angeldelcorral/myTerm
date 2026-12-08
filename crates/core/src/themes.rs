//! Themes the user can pick for oh-my-zsh, oh-my-bash and oh-my-posh.
//!
//! Each finder lists what is installed under a directory, so the settings
//! screen only offers themes that exist. The directory is a parameter so the
//! finders can be tested; the `*_dir` helpers say where to look by default.

use std::path::{Path, PathBuf};

/// A theme the user can choose: the name shown and the value saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub value: String,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Where oh-my-zsh keeps its themes: `$ZSH/themes`, else `~/.oh-my-zsh/themes`.
pub fn zsh_dir() -> Option<PathBuf> {
    let base = std::env::var_os("ZSH")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".oh-my-zsh")))?;
    Some(base.join("themes"))
}

/// Where oh-my-bash keeps its themes: `$OSH/themes`, else `~/.oh-my-bash/themes`.
pub fn bash_dir() -> Option<PathBuf> {
    let base = std::env::var_os("OSH")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".oh-my-bash")))?;
    Some(base.join("themes"))
}

/// Where oh-my-posh keeps its themes: `$POSH_THEMES_PATH`, else the cache
/// folder the installer fills.
pub fn posh_dir() -> Option<PathBuf> {
    std::env::var_os("POSH_THEMES_PATH")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".cache").join("oh-my-posh").join("themes")))
}

fn entries(dir: &Path) -> Vec<std::fs::DirEntry> {
    std::fs::read_dir(dir)
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
}

fn sorted(mut themes: Vec<Theme>) -> Vec<Theme> {
    themes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    themes
}

/// oh-my-zsh themes: `name.zsh-theme` files, saved by name.
pub fn zsh_themes(dir: &Path) -> Vec<Theme> {
    let themes = entries(dir)
        .into_iter()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let name = name.strip_suffix(".zsh-theme")?.to_string();
            Some(Theme {
                value: name.clone(),
                name,
            })
        })
        .collect();
    sorted(themes)
}

/// oh-my-bash themes: one folder per theme, saved by name.
pub fn bash_themes(dir: &Path) -> Vec<Theme> {
    let themes = entries(dir)
        .into_iter()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            Theme {
                value: name.clone(),
                name,
            }
        })
        .collect();
    sorted(themes)
}

/// oh-my-posh themes: `name.omp.json` (or `.yaml`, `.toml`) files, saved by
/// full path because `POSH_THEME` takes a path.
pub fn posh_themes(dir: &Path) -> Vec<Theme> {
    let themes = entries(dir)
        .into_iter()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            let name = ["json", "yaml", "yml", "toml"]
                .iter()
                .find_map(|ext| file.strip_suffix(&format!(".omp.{ext}")))?
                .to_string();
            Some(Theme {
                name,
                value: entry.path().to_string_lossy().into_owned(),
            })
        })
        .collect();
    sorted(themes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("myterm-themes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn zsh_themes_are_the_theme_files_by_name_sorted() {
        let dir = scratch("zsh");
        for file in ["robbyrussell.zsh-theme", "agnoster.zsh-theme", "README.md"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let names: Vec<_> = zsh_themes(&dir).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["agnoster", "robbyrussell"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bash_themes_are_the_theme_folders() {
        let dir = scratch("bash");
        std::fs::create_dir(dir.join("agnoster")).unwrap();
        std::fs::create_dir(dir.join("font")).unwrap();
        std::fs::write(dir.join("THEMES.md"), "").unwrap();
        let names: Vec<_> = bash_themes(&dir).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["agnoster", "font"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn posh_themes_are_saved_by_path() {
        let dir = scratch("posh");
        std::fs::write(dir.join("jandedobbeleer.omp.json"), "").unwrap();
        std::fs::write(dir.join("night.omp.yaml"), "").unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        let themes = posh_themes(&dir);
        let names: Vec<_> = themes.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["jandedobbeleer", "night"]);
        assert_eq!(
            themes[0].value,
            dir.join("jandedobbeleer.omp.json").to_string_lossy()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_folder_has_no_themes() {
        assert!(zsh_themes(Path::new("/nonexistent/myterm")).is_empty());
    }
}
