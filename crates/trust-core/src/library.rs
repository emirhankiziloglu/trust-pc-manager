//! Installed games, read from what the launchers keep on this PC. Nothing is asked over the network.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};

use crate::util::{env_path, is_below};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Ea,
    Ubisoft,
    BattleNet,
    Riot,
    Xbox,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    /// `steam:570`. Stays the same when the game moves to another drive.
    pub id: String,
    pub name: String,
    pub source: Source,
    pub dir: PathBuf,
    /// Only when it is known for sure; for `Manual` it is the game itself.
    pub exe: Option<PathBuf>,
}

/// A game the user added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manual {
    pub name: String,
    pub exe: PathBuf,
}

/// The value after `"key"` on the same line, everywhere in a Valve text file.
fn vdf(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut parts = l.trim().split('"').filter(|p| !p.trim().is_empty());
            (parts.next()?.eq_ignore_ascii_case(key))
                .then(|| parts.next().unwrap_or_default().replace("\\\\", "\\"))
        })
        .collect()
}

fn steam_root() -> Option<PathBuf> {
    let k = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?;
    let p: String = k.get_value("SteamPath").ok()?;
    Some(PathBuf::from(p.replace('/', "\\"))).filter(|p| p.is_dir())
}

fn steam(root: &Path) -> Vec<Game> {
    let folders =
        std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut libs: Vec<PathBuf> = vdf(&folders, "path")
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if !libs.iter().any(|l| {
        l.to_string_lossy()
            .eq_ignore_ascii_case(&root.to_string_lossy())
    }) {
        libs.push(root.into());
    }
    let mut out = vec![];
    for apps in libs.iter().map(|l| l.join("steamapps")) {
        for f in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let text = std::fs::read_to_string(f.path()).unwrap_or_default();
            let one = |k| vdf(&text, k).into_iter().next().unwrap_or_default();
            let (id, title, dir) = (one("appid"), one("name"), one("installdir"));
            // 228980 is the shared runtime folder, not a game; the same goes for Proton and Steam's tools.
            let tool = id == "228980"
                || ["steamworks", "steam linux runtime", "proton", "steamvr"]
                    .iter()
                    .any(|t| title.to_lowercase().starts_with(t));
            if !tool && !id.is_empty() && !dir.is_empty() {
                out.push(Game {
                    id: format!("steam:{id}"),
                    name: title,
                    source: Source::Steam,
                    dir: apps.join("common").join(dir),
                    exe: None,
                });
            }
        }
    }
    out
}

fn epic(manifests: &Path) -> Vec<Game> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Item {
        app_name: String,
        display_name: String,
        install_location: PathBuf,
        #[serde(default)]
        launch_executable: String,
        #[serde(default)]
        app_categories: Vec<String>,
    }
    std::fs::read_dir(manifests)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| {
            f.path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("item"))
        })
        .filter_map(|f| serde_json::from_slice::<Item>(&std::fs::read(f.path()).ok()?).ok())
        .filter(|i| i.app_categories.is_empty() || i.app_categories.iter().any(|c| c == "games"))
        .map(|i| Game {
            id: format!("epic:{}", i.app_name),
            name: i.display_name,
            source: Source::Epic,
            exe: inside(&i.install_location, &i.launch_executable),
            dir: i.install_location,
        })
        .collect()
}

/// `rel` below `dir`, if it is a program that really is there.
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let p = dir.join(rel);
    (!rel.is_empty() && !rel.contains("..") && is_below(&p, dir) && p.is_file()).then_some(p)
}

fn each_key(path: &str, mut f: impl FnMut(&str, &RegKey)) {
    for (root, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_CURRENT_USER, 0),
    ] {
        let Ok(k) = RegKey::predef(root).open_subkey_with_flags(path, KEY_READ | view) else {
            continue;
        };
        for name in k.enum_keys().flatten() {
            if let Ok(sub) = k.open_subkey_with_flags(&name, KEY_READ | view) {
                f(&name, &sub);
            }
        }
    }
}

fn text(k: &RegKey, name: &str) -> Option<String> {
    k.get_value::<String, _>(name)
        .ok()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
}

fn folder_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn from_registry() -> Vec<Game> {
    let mut out = vec![];
    each_key(r"SOFTWARE\GOG.com\Games", |id, k| {
        if let (Some(name), Some(dir)) = (text(k, "gameName"), text(k, "path"))
            && text(k, "dependsOn").is_none()
        {
            out.push(Game {
                id: format!("gog:{id}"),
                name,
                source: Source::Gog,
                dir: dir.into(),
                exe: text(k, "exe").map(PathBuf::from).filter(|e| e.is_file()),
            });
        }
    });
    each_key(r"SOFTWARE\Ubisoft\Launcher\Installs", |id, k| {
        if let Some(dir) = text(k, "InstallDir")
            .map(|d| PathBuf::from(d.replace('/', "\\").trim_end_matches('\\')))
        {
            out.push(Game {
                id: format!("ubisoft:{id}"),
                name: folder_name(&dir),
                source: Source::Ubisoft,
                dir,
                exe: None,
            });
        }
    });
    // EA writes one key per game with the folder in it, below its own name or that of a studio.
    for vendor in [
        "EA Games",
        "Electronic Arts",
        "EA Sports",
        "BioWare",
        "Respawn",
        "DICE",
        "Criterion Games",
        "Maxis",
    ] {
        each_key(&format!(r"SOFTWARE\{vendor}"), |name, k| {
            if let Some(dir) =
                text(k, "Install Dir").map(|d| PathBuf::from(d.trim_end_matches('\\')))
            {
                let title = text(k, "DisplayName").unwrap_or_else(|| name.into());
                out.push(Game {
                    id: format!("ea:{}", name.to_lowercase()),
                    name: title,
                    source: Source::Ea,
                    dir,
                    exe: None,
                });
            }
        });
    }
    each_key(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        |id, k| {
            let (Some(name), Some(dir)) = (
                text(k, "DisplayName"),
                text(k, "InstallLocation").map(PathBuf::from),
            ) else {
                return;
            };
            let how = text(k, "UninstallString")
                .unwrap_or_default()
                .to_lowercase();
            // The launcher has an entry of its own next to its games.
            let source = if name == "Riot Client" {
                return;
            } else if how.contains("riotclientservices") {
                Source::Riot
            } else if how.contains("battle.net") && !name.to_lowercase().contains("battle.net") {
                Source::BattleNet
            } else {
                return;
            };
            let prefix = if source == Source::Riot {
                "riot"
            } else {
                "battlenet"
            };
            out.push(Game {
                id: format!("{prefix}:{}", id.to_lowercase()),
                name,
                source,
                dir,
                exe: None,
            });
        },
    );
    out
}

fn xml_value(text: &str, tag: &str, attribute: &str) -> Option<String> {
    let at = text.find(&format!("<{tag} "))?;
    let element = &text[at..at + text[at..].find('>')?];
    let from = element.find(&format!("{attribute}=\""))? + attribute.len() + 2;
    Some(element[from..from + element[from..].find('"')?].to_string())
}

/// `.GamingRoot`: the letters RGBX, a number, then the folder name below the drive.
fn gaming_root(drive: &Path, bytes: &[u8]) -> Option<PathBuf> {
    let name = bytes.strip_prefix(b"RGBX")?.get(4..)?;
    let units: Vec<u16> = name
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let name = crate::util::from_wide(&units);
    (!name.is_empty() && !name.contains("..")).then(|| drive.join(name.trim_start_matches('\\')))
}

fn xbox() -> Vec<Game> {
    let mut out = vec![];
    for v in crate::monitor::list_volumes() {
        let drive = PathBuf::from(&v.mount);
        let Some(root) = std::fs::read(drive.join(".GamingRoot"))
            .ok()
            .and_then(|b| gaming_root(&drive, &b))
        else {
            continue;
        };
        for f in std::fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().is_dir())
        {
            let content = f.path().join("Content");
            let dir = if content.is_dir() { content } else { f.path() };
            let Ok(config) = std::fs::read_to_string(dir.join("MicrosoftGame.config")) else {
                continue;
            };
            let folder = f.file_name().to_string_lossy().into_owned();
            let name = xml_value(&config, "ShellVisuals", "DefaultDisplayName")
                .filter(|n| !n.starts_with("ms-resource"))
                .unwrap_or_else(|| folder.clone());
            let id = xml_value(&config, "Identity", "Name").unwrap_or(folder);
            out.push(Game {
                id: format!("xbox:{id}"),
                name,
                source: Source::Xbox,
                exe: xml_value(&config, "Executable", "Name").and_then(|e| inside(&dir, &e)),
                dir,
            });
        }
    }
    out
}

/// Everything found, by name. A game in two launchers appears once, under the first.
pub fn games(manual: &[Manual]) -> Vec<Game> {
    let mut all: Vec<Game> = manual
        .iter()
        .map(|m| Game {
            id: format!("manual:{}", m.exe.to_string_lossy().to_lowercase()),
            name: m.name.clone(),
            source: Source::Manual,
            dir: m.exe.parent().unwrap_or(&m.exe).into(),
            exe: Some(m.exe.clone()),
        })
        .collect();
    all.extend(steam_root().map(|r| steam(&r)).unwrap_or_default());
    all.extend(
        env_path("ProgramData")
            .map(|p| epic(&p.join(r"Epic\EpicGamesLauncher\Data\Manifests")))
            .unwrap_or_default(),
    );
    all.extend(from_registry());
    all.extend(xbox());
    // A folder like C:\ or Program Files would turn every program on the PC into a game.
    all.retain(|g| {
        g.source == Source::Manual
            || (g.dir.components().count() >= 3 && !too_wide(&g.dir) && g.dir.is_dir())
    });
    let mut seen = std::collections::HashSet::new();
    all.retain(|g| {
        g.source == Source::Manual
            || seen.insert(
                g.dir
                    .to_string_lossy()
                    .trim_end_matches('\\')
                    .to_lowercase(),
            )
    });
    let mut ids = std::collections::HashSet::new();
    all.retain(|g| ids.insert(g.id.clone()));
    all.sort_by_key(|g| g.name.to_lowercase());
    all
}

fn too_wide(dir: &Path) -> bool {
    [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "SystemRoot",
    ]
    .iter()
    .filter_map(|v| env_path(v))
    .any(|p| is_below(&p, dir) || p == dir)
}

/// Programs that sit next to a game but are not the game.
fn helper(exe: &Path) -> bool {
    let n = folder_name(exe).to_lowercase();
    [
        "crash",
        "unins",
        "setup",
        "install",
        "redist",
        "vcredist",
        "dxsetup",
        "launcher",
        "updater",
        "easyanticheat",
        "beservice",
        "helper",
        "cefprocess",
        "webview",
        "report",
        "dotnet",
    ]
    .iter()
    .any(|k| n.contains(k))
        || crate::background::protected(&n, exe) == Some(crate::background::Why::AntiCheat)
}

/// Which game this running program belongs to.
pub fn find<'a>(games: &'a [Game], exe: &Path) -> Option<&'a Game> {
    let same = |a: &Path| {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&exe.to_string_lossy())
    };
    games
        .iter()
        .find(|g| g.source == Source::Manual && g.exe.as_deref().is_some_and(same))
        .or_else(|| {
            games.iter().find(|g| {
                g.source != Source::Manual
                    && is_below(exe, &g.dir)
                    && (g.exe.as_deref().is_some_and(same) || !helper(exe))
            })
        })
}

/// The program file to take the icon from: the known one, otherwise the biggest in the folder.
pub fn main_exe(g: &Game) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: u8, best: &mut Option<(u64, PathBuf)>) {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (p, Ok(kind)) = (f.path(), f.file_type()) else {
                continue;
            };
            if kind.is_dir() && depth > 0 {
                walk(&p, depth - 1, best);
            } else if kind.is_file()
                && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                && !helper(&p)
            {
                let size = f.metadata().map_or(0, |m| m.len());
                if best.as_ref().is_none_or(|b| b.0 < size) {
                    *best = Some((size, p));
                }
            }
        }
    }
    if g.exe.is_some() {
        return g.exe.clone();
    }
    let mut best = None;
    walk(&g.dir, 4, &mut best);
    best.map(|b| b.1)
}

/// Cover pictures that Steam already keeps on this PC, as JPEG bytes.
pub fn covers(games: &[Game]) -> HashMap<String, Vec<u8>> {
    let Some(cache) = steam_root().map(|r| r.join(r"appcache\librarycache")) else {
        return HashMap::new();
    };
    let find = |app: &str| {
        let mut places = vec![
            cache.join(format!("{app}_library_600x900.jpg")),
            cache.join(app).join("library_600x900.jpg"),
        ];
        // Newer clients put each picture into a folder named after its hash.
        places.extend(
            std::fs::read_dir(cache.join(app))
                .into_iter()
                .flatten()
                .flatten()
                .map(|d| d.path().join("library_600x900.jpg")),
        );
        places
            .into_iter()
            .find_map(|p| std::fs::read(p).ok())
            .filter(|b| b.len() < 1 << 20 && b.starts_with(&[0xFF, 0xD8]))
    };
    games
        .iter()
        .filter_map(|g| Some((g.id.clone(), find(g.id.strip_prefix("steam:")?)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_libraries() {
        let t = tempfile::tempdir().unwrap();
        let other = t.path().join("other");
        for d in [t.path().join("steamapps"), other.join("steamapps")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let lib = other.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(
            t.path().join(r"steamapps\libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{lib}\"\n\t}}\n}}"),
        )
        .unwrap();
        let acf = |id: &str, name: &str| {
            format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"dir {id}\"\n}}"
            )
        };
        std::fs::write(
            other.join(r"steamapps\appmanifest_570.acf"),
            acf("570", "Dota 2"),
        )
        .unwrap();
        std::fs::write(
            t.path().join(r"steamapps\appmanifest_228980.acf"),
            acf("228980", "Steamworks Common Redistributables"),
        )
        .unwrap();
        let g = steam(t.path());
        assert_eq!(g.len(), 1);
        assert_eq!(
            (g[0].id.as_str(), g[0].name.as_str()),
            ("steam:570", "Dota 2")
        );
        assert_eq!(g[0].dir, other.join(r"steamapps\common\dir 570"));
    }

    #[test]
    fn epic_manifests() {
        let t = tempfile::tempdir().unwrap();
        let game = t.path().join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("g.exe"), "").unwrap();
        let item = |cat: &str, exe: &str| {
            serde_json::json!({"AppName":"abc","DisplayName":"A Game","InstallLocation":game,"LaunchExecutable":exe,"AppCategories":[cat]}).to_string()
        };
        std::fs::write(t.path().join("a.item"), item("games", "g.exe")).unwrap();
        std::fs::write(t.path().join("b.item"), item("plugins", "g.exe")).unwrap();
        std::fs::write(t.path().join("c.item"), "{ broken").unwrap();
        let g = epic(t.path());
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].exe, Some(game.join("g.exe")));
        assert_eq!(inside(&game, r"..\g.exe"), None);
    }

    #[test]
    fn xbox_files() {
        let mut b = b"RGBX\x01\0\0\0".to_vec();
        b.extend("XboxGames\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(
            gaming_root(Path::new("D:\\"), &b),
            Some(PathBuf::from(r"D:\XboxGames"))
        );
        assert_eq!(gaming_root(Path::new("D:\\"), b"nope"), None);
        let x = r#"<Game><Identity Name="A.B" Version="1"/><ExecutableList><Executable Name="x.exe" Id="G"/></ExecutableList></Game>"#;
        assert_eq!(xml_value(x, "Identity", "Name").as_deref(), Some("A.B"));
        assert_eq!(xml_value(x, "Executable", "Name").as_deref(), Some("x.exe"));
        assert_eq!(xml_value(x, "Missing", "Name"), None);
    }

    #[test]
    fn running_programs_find_their_game() {
        let g = |id: &str, dir: &str, source, exe: Option<&str>| Game {
            id: id.into(),
            name: id.into(),
            source,
            dir: dir.into(),
            exe: exe.map(Into::into),
        };
        let all = [
            g("steam:1", r"D:\Games\One", Source::Steam, None),
            g(
                "manual:x",
                r"D:\Tools",
                Source::Manual,
                Some(r"D:\Tools\play.exe"),
            ),
        ];
        let id = |p: &str| find(&all, Path::new(p)).map(|g| g.id.as_str());
        assert_eq!(id(r"d:\games\one\bin\One.exe"), Some("steam:1"));
        assert_eq!(id(r"D:\Games\One\UnityCrashHandler64.exe"), None);
        assert_eq!(id(r"D:\Games\OneMore\x.exe"), None);
        assert_eq!(id(r"D:\Tools\PLAY.exe"), Some("manual:x"));
        assert_eq!(id(r"D:\Tools\other.exe"), None);
    }

    #[test]
    fn wide_folders_are_not_games() {
        assert!(too_wide(Path::new(r"C:\")) && too_wide(&env_path("ProgramFiles").unwrap()));
        assert!(!too_wide(Path::new(r"C:\Program Files\Game")));
        for g in games(&[]) {
            assert!(g.dir.is_dir() && !too_wide(&g.dir), "{g:?}");
        }
    }
}
