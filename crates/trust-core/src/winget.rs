//! App updates and installs through winget. The table is read by column position, so it works in every language.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::cmd::{self, Encoding, find_percent};
use crate::util::{Progress, env_path};
use crate::{Ctx, Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub id: String,
    pub name: String,
    pub current: String,
    pub available: String,
}

fn exe() -> Result<PathBuf> {
    env_path("LOCALAPPDATA")
        .map(|p| p.join(r"Microsoft\WindowsApps\winget.exe"))
        .filter(|p| std::fs::symlink_metadata(p).is_ok())
        .ok_or_else(|| Error::NotFound("winget".into()))
}

fn width(c: char) -> usize {
    let wide = matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6);
    if wide { 2 } else { 1 }
}

/// Text between two display columns.
fn cut(line: &str, from: usize, to: usize) -> String {
    let mut col = 0;
    let mut out = String::new();
    for c in line.chars() {
        if col >= from && col < to {
            out.push(c);
        }
        col += width(c);
    }
    out.trim().to_string()
}

pub fn parse(text: &str) -> Vec<Update> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Update> = vec![];
    for (i, line) in lines.iter().enumerate().skip(1) {
        if line.len() < 20 || !line.trim_end().chars().all(|c| c == '-') {
            continue;
        }
        // Column starts: a letter after a space.
        let (mut starts, mut col, mut space) = (vec![], 0, true);
        for c in lines[i - 1].chars() {
            if space && c != ' ' {
                starts.push(col);
            }
            space = c == ' ';
            col += width(c);
        }
        // Name, Id, Version, Available, and Source when more than one source is set up.
        if !(4..=5).contains(&starts.len()) {
            continue;
        }
        starts.push(usize::MAX);
        for row in lines[i + 1..].iter().take_while(|r| r.chars().map(width).sum::<usize>() > starts[3]) {
            let u = Update {
                name: cut(row, starts[0], starts[1]),
                id: cut(row, starts[1], starts[2]),
                current: cut(row, starts[2], starts[3]),
                available: cut(row, starts[3], starts[4]),
            };
            if valid_id(&u.id) && !u.available.is_empty() && !out.iter().any(|o| o.id == u.id) {
                out.push(u);
            }
        }
    }
    out
}

fn valid_id(id: &str) -> bool {
    // A cut-off id ends with "…" and must not be used.
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

pub fn updates(ctx: &Ctx) -> Result<Vec<Update>> {
    let out = cmd::run_live(
        &exe()?,
        &["upgrade", "--source", "winget", "--accept-source-agreements", "--disable-interactivity"],
        Encoding::Utf8,
        ctx,
        |_| {},
    )?;
    let list = parse(&out.text);
    // winget also returns an error code for "nothing to update".
    if list.is_empty() && out.code != 0 && out.code != 0x8A15_002Bu32 as i32 {
        return Err(Error::Command(out.text.lines().last().unwrap_or("winget").trim().into()));
    }
    Ok(list)
}

/// Ids of the installed programs that winget knows. `export` writes JSON, so no id is cut off.
pub fn installed(ctx: &Ctx) -> Result<Vec<String>> {
    let file = std::env::temp_dir().join(format!("trust-winget-{}-{}.json", std::process::id(), crate::util::now_ms()));
    let path = file.display().to_string();
    let args = ["export", "--output", &path, "--source", "winget", "--accept-source-agreements", "--disable-interactivity"];
    let out = cmd::run_live(&exe()?, &args, Encoding::Utf8, ctx, |_| {});
    let text = std::fs::read(&file);
    let _ = std::fs::remove_file(&file);
    let out = out?;
    match text {
        Ok(t) => parse_export(&t),
        Err(_) => Err(Error::Command(out.text.lines().last().unwrap_or("winget").trim().into())),
    }
}

fn parse_export(json: &[u8]) -> Result<Vec<String>> {
    let v: serde_json::Value = serde_json::from_slice(json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json))?;
    let list = |v: &serde_json::Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    Ok(list(&v, "Sources")
        .iter()
        .flat_map(|s| list(s, "Packages"))
        .filter_map(|p| p["PackageIdentifier"].as_str().map(String::from))
        .collect())
}

/// Installs one update. The installer asks for administrator rights itself when it needs them.
pub fn upgrade(id: &str, ctx: &Ctx) -> Result<()> {
    change("upgrade", id, &["--include-unknown"], ctx)
}

pub fn install(id: &str, ctx: &Ctx) -> Result<()> {
    change("install", id, &[], ctx)
}

fn change(verb: &str, id: &str, more: &[&str], ctx: &Ctx) -> Result<()> {
    if !valid_id(id) {
        return Err(Error::Invalid(id.into()));
    }
    let mut args = vec![
        verb, "--id", id, "--exact", "--source", "winget", "--silent",
        "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity",
    ];
    args.extend(more);
    let out = cmd::run_live(&exe()?, &args, Encoding::Utf8, ctx, |line| {
        ctx.report(Progress { percent: find_percent(line), message: line.trim().into(), ..Default::default() })
    })?;
    match out.code {
        0 => Ok(()),
        _ => Err(Error::Command(out.text.lines().rev().find(|l| find_percent(l).is_none()).unwrap_or("winget").trim().into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TR: &str = "\
Ad                            Kimlik                    Sürüm          Kullanılabilir Kaynak
--------------------------------------------------------------------------------------------
Linux için Windows Alt Sistemi Microsoft.WSL            2.7.11.0       3.0.5          winget
Driver Booster 13             IObit.DriverBooster       < 14.1.0.572   14.2           winget
微信                          Tencent.WeChat            3.9            4.0            winget
Çok Uzun                      Some.VeryLongIdentifie…   1              2              winget
4 yükseltme var.
";

    #[test]
    fn reads_a_localized_table() {
        // The first row's name is one column too wide, as real output never is: only it may fail.
        let u = parse(TR);
        assert!(u.contains(&Update {
            id: "IObit.DriverBooster".into(),
            name: "Driver Booster 13".into(),
            current: "< 14.1.0.572".into(),
            available: "14.2".into()
        }));
        assert!(u.iter().any(|x| x.id == "Tencent.WeChat" && x.available == "4.0"));
        assert!(!u.iter().any(|x| x.id.contains('…')));
    }

    #[test]
    fn no_table_means_no_updates() {
        assert!(parse("Yüklü paket bulunamadı.").is_empty());
        assert!(parse("").is_empty());
    }

    #[test]
    fn reads_the_list_of_installed_programs() {
        let json = br#"{"Sources":[{"Packages":[{"PackageIdentifier":"7zip.7zip"},{"PackageIdentifier":"Git.Git","Version":"1"}],"SourceDetails":{"Name":"winget"}}]}"#;
        assert_eq!(parse_export(json).unwrap(), ["7zip.7zip", "Git.Git"]);
        assert!(parse_export(b"{}").unwrap().is_empty());
        assert!(parse_export(b"oops").is_err());
    }

    #[test]
    fn the_catalog_has_valid_unique_ids() {
        let mut seen = std::collections::HashSet::new();
        for a in crate::catalog::APPS {
            assert!(valid_id(a.id) && seen.insert(a.id), "{}", a.id);
        }
        assert!(crate::catalog::find("Evil.App").is_err());
    }

    #[test]
    fn ids_cannot_carry_options() {
        assert!(valid_id("Notepad++.Notepad++") && valid_id("Microsoft.VCRedist.2015+.x64"));
        for bad in ["--all", "a b", "a\"b", "", "a;b"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
