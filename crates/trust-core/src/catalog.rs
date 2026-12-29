//! Well-known programs that can be installed with one click. Only these: the UI sends an id from this list.
//! The choice follows the program list of ChrisTitusTech/winutil; every id was checked in winget's own source.

use serde::Serialize;

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
}

const fn app(group: &'static str, name: &'static str, id: &'static str) -> App {
    App { id, name, group }
}

pub const APPS: &[App] = &[
    app("browser", "Google Chrome", "Google.Chrome"),
    app("browser", "Mozilla Firefox", "Mozilla.Firefox"),
    app("browser", "Brave", "Brave.Brave"),
    app("browser", "Vivaldi", "Vivaldi.Vivaldi"),
    app("browser", "Zen Browser", "Zen-Team.Zen-Browser"),
    app("chat", "Discord", "Discord.Discord"),
    app("chat", "Telegram", "Telegram.TelegramDesktop"),
    app("chat", "Signal", "OpenWhisperSystems.Signal"),
    app("chat", "Zoom", "Zoom.Zoom"),
    app("chat", "Microsoft Teams", "Microsoft.Teams"),
    app("chat", "Thunderbird", "Mozilla.Thunderbird"),
    app("media", "VLC", "VideoLAN.VLC"),
    app("media", "Spotify", "Spotify.Spotify"),
    app("media", "OBS Studio", "OBSProject.OBSStudio"),
    app("media", "GIMP", "GIMP.GIMP.3"),
    app("media", "Paint.NET", "dotPDN.PaintDotNet"),
    app("media", "Audacity", "Audacity.Audacity"),
    app("media", "HandBrake", "HandBrake.HandBrake"),
    app("office", "LibreOffice", "TheDocumentFoundation.LibreOffice"),
    app("office", "Adobe Acrobat Reader", "Adobe.Acrobat.Reader.64-bit"),
    app("office", "Sumatra PDF", "SumatraPDF.SumatraPDF"),
    app("office", "PDF24 Creator", "geeksoftwareGmbH.PDF24Creator"),
    app("office", "Obsidian", "Obsidian.Obsidian"),
    app("tools", "7-Zip", "7zip.7zip"),
    app("tools", "Everything", "voidtools.Everything"),
    app("tools", "PowerToys", "Microsoft.PowerToys"),
    app("tools", "Bitwarden", "Bitwarden.Bitwarden"),
    app("tools", "KeePassXC", "KeePassXCTeam.KeePassXC"),
    app("tools", "LocalSend", "LocalSend.LocalSend"),
    app("tools", "qBittorrent", "qBittorrent.qBittorrent"),
    app("tools", "AnyDesk", "AnyDesk.AnyDesk"),
    app("tools", "Rufus", "Rufus.Rufus"),
    app("games", "Steam", "Valve.Steam"),
    app("games", "Epic Games Launcher", "EpicGames.EpicGamesLauncher"),
    app("games", "GOG Galaxy", "GOG.Galaxy"),
    app("games", "EA App", "ElectronicArts.EADesktop"),
    app("games", "Ubisoft Connect", "Ubisoft.Connect"),
    app("games", "Playnite", "Playnite.Playnite"),
    app("dev", "Visual Studio Code", "Microsoft.VisualStudioCode"),
    app("dev", "Git", "Git.Git"),
    app("dev", "GitHub Desktop", "GitHub.GitHubDesktop"),
    app("dev", "Node.js LTS", "OpenJS.NodeJS.LTS"),
    app("dev", "Python 3.14", "Python.Python.3.14"),
    app("dev", "Docker Desktop", "Docker.DockerDesktop"),
    app("dev", "Notepad++", "Notepad++.Notepad++"),
    app("dev", "Windows Terminal", "Microsoft.WindowsTerminal"),
    app("system", "CPU-Z", "CPUID.CPU-Z"),
    app("system", "GPU-Z", "TechPowerUp.GPU-Z"),
    app("system", "HWiNFO", "REALiX.HWiNFO"),
    app("system", "CrystalDiskInfo", "CrystalDewWorld.CrystalDiskInfo"),
    app("system", "Visual C++ 2015–2022 (x64)", "Microsoft.VCRedist.2015+.x64"),
    app("system", ".NET Desktop Runtime 10", "Microsoft.DotNet.DesktopRuntime.10"),
];

pub fn find(id: &str) -> Result<&'static App> {
    APPS.iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound(id.into()))
}
