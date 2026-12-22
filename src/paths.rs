// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::i18n::tr;

// --- SHA-1 (совместим с backup_key из Python-версии) -----------------------

pub fn sha1_hex12(input: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (input.len() as u64) * 8;
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    format!("{:08x}{:08x}", h[0], h[1])[..12].to_string()
}

// --- пути и бэкапы ---------------------------------------------------------

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn dir_is_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".ag-unblock-probe.{}.tmp", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn fallback_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("ag-unblock");
        }
        home_dir().join("AppData").join("Local").join("ag-unblock")
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library").join("Application Support").join("ag-unblock")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("ag-unblock");
            }
        }
        home_dir().join(".local").join("share").join("ag-unblock")
    }
}

pub fn state_root() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            if dir_is_writable(parent) {
                return parent.to_path_buf();
            }
        }
    }
    fallback_data_dir()
}

pub fn backup_dir() -> PathBuf {
    state_root().join("backup")
}

pub fn canonicalize_or_self(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn backup_key(p: &Path) -> String {
    let resolved = canonicalize_or_self(p);
    let s = resolved.to_string_lossy();
    if cfg!(windows) {
        sha1_hex12(s.to_lowercase().as_bytes())
    } else {
        sha1_hex12(s.as_bytes())
    }
}

pub fn backup_path(p: &Path) -> PathBuf {
    let resolved = canonicalize_or_self(p);
    let name = resolved.file_name().and_then(|n| n.to_str()).unwrap_or("target");
    backup_dir().join(format!("{name}.{}", backup_key(&resolved)))
}

pub fn ensure_backup(p: &Path) -> io::Result<PathBuf> {
    let resolved = canonicalize_or_self(p);
    let dir = backup_dir();
    fs::create_dir_all(&dir)?;
    let dst = backup_path(&resolved);
    let tmp = dst.with_extension(format!("bak.{}.tmp", std::process::id()));
    if let Err(e) = fs::copy(&resolved, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, &dst) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(dst)
}

fn paths_file() -> PathBuf {
    state_root().join("paths.txt")
}

pub fn clean_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

fn load_saved_paths() -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(paths_file()) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(clean_path)
        .collect()
}

pub fn expand_custom_path(p: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut bins = Vec::new();
    let mut jss = Vec::new();
    if p.is_file() {
        let is_js = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("js"))
            .unwrap_or(false);
        if is_js {
            jss.push(p.to_path_buf());
        } else {
            bins.push(p.to_path_buf());
        }
        return (bins, jss);
    }
    if p.is_dir() {
        for sub in [
            p.join("resources").join("bin"),
            p.join("resources").join("app").join("extensions").join("antigravity").join("bin"),
            p.join("Contents").join("Resources").join("bin"),
            p.join("Contents")
                .join("Resources")
                .join("app")
                .join("extensions")
                .join("antigravity")
                .join("bin"),
            p.join("bin"),
            p.to_path_buf(),
        ] {
            if let Ok(entries) = fs::read_dir(&sub) {
                for entry in entries.flatten() {
                    let fp = entry.path();
                    if !fp.is_file() {
                        continue;
                    }
                    let Some(name) = fp.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    let lower = name.to_lowercase();
                    let skip_ext = lower.ends_with(".json")
                        || lower.ends_with(".js")
                        || lower.ends_with(".txt")
                        || lower.ends_with(".tmp")
                        || lower.contains(".bak");
                    if skip_ext {
                        continue;
                    }
                    let is_target = if cfg!(windows) {
                        (lower.starts_with("language_server") && lower.ends_with(".exe"))
                            || lower == "agy.exe"
                    } else {
                        lower.starts_with("language_server") || lower == "agy"
                    };
                    if is_target {
                        bins.push(fp);
                    }
                }
            }
        }
        for main_js in [
            p.join("resources").join("app").join("out").join("main.js"),
            p.join("Contents").join("Resources").join("app").join("out").join("main.js"),
        ] {
            if main_js.is_file() {
                jss.push(main_js);
            }
        }
    }
    (bins, jss)
}

pub fn save_custom_path(raw: &str) -> String {
    let p = clean_path(raw);
    if !p.exists() {
        return format!("{}: {}", tr("путь не найден", "path not found"), p.display());
    }
    let (bins, jss) = expand_custom_path(&p);
    let saved = load_saved_paths();
    let key = if cfg!(windows) {
        p.to_string_lossy().to_lowercase()
    } else {
        p.to_string_lossy().into_owned()
    };
    let exists = saved.iter().any(|x| {
        let xk = if cfg!(windows) {
            x.to_string_lossy().to_lowercase()
        } else {
            x.to_string_lossy().into_owned()
        };
        xk == key
    });
    if !exists {
        let pf = paths_file();
        if let Some(parent) = pf.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                return format!("{}: {e}", tr("ошибка сохранения paths.txt", "failed to save paths.txt"));
            }
        }
        let write_res = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&pf)
            .and_then(|mut f| writeln!(f, "{}", p.display()));
        if let Err(e) = write_res {
            return format!("{}: {e}", tr("ошибка сохранения paths.txt", "failed to save paths.txt"));
        }
    }
    format!(
        "{}: {} ({}: {})",
        tr("добавлено", "added"),
        p.display(),
        tr("найдено целей", "targets found"),
        bins.len() + jss.len()
    )
}

pub fn has_bak_component(p: &Path) -> bool {
    p.components().any(|c| {
        c.as_os_str()
            .to_str()
            .map(|s| s.to_lowercase().contains(".bak"))
            .unwrap_or(false)
    })
}

fn dedup_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in paths {
        let canon = if p.exists() { canonicalize_or_self(&p) } else { p.clone() };
        let key = if cfg!(windows) {
            canon.to_string_lossy().to_lowercase()
        } else {
            canon.to_string_lossy().into_owned()
        };
        if seen.insert(key) {
            out.push(p);
        }
    }
    out
}

fn targets_from_extra(extra: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut bins = Vec::new();
    let mut jss = Vec::new();
    for cp in extra {
        let (cb, cj) = expand_custom_path(cp);
        bins.extend(cb);
        jss.extend(cj);
    }
    (dedup_paths(bins), dedup_paths(jss))
}

#[cfg(target_os = "macos")]
pub fn find_bin_targets(extra: &[PathBuf]) -> Vec<PathBuf> {
    if !extra.is_empty() {
        return targets_from_extra(extra).0;
    }
    let home = home_dir();
    let mut out = vec![
        PathBuf::from("/Applications/Antigravity.app/Contents/Resources/bin/language_server"),
        home.join("Applications/Antigravity.app/Contents/Resources/bin/language_server"),
        home.join(".gemini/bin/agy"),
        home.join(".local/bin/agy"),
    ];
    for app_root in [
        PathBuf::from("/Applications/Antigravity IDE.app"),
        home.join("Applications/Antigravity IDE.app"),
    ] {
        let ext_bin = app_root
            .join("Contents")
            .join("Resources")
            .join("app")
            .join("extensions")
            .join("antigravity")
            .join("bin");
        if let Ok(entries) = fs::read_dir(&ext_bin) {
            for entry in entries.flatten() {
                let fp = entry.path();
                if fp.is_file() {
                    if let Some(name) = fp.file_name().and_then(|n| n.to_str()) {
                        if name.starts_with("language_server") {
                            out.push(fp);
                        }
                    }
                }
            }
        }
    }
    for cp in load_saved_paths() {
        let (cb, _) = expand_custom_path(&cp);
        out.extend(cb);
    }
    dedup_paths(out).into_iter().filter(|p| !has_bak_component(p)).collect()
}

#[cfg(target_os = "macos")]
pub fn find_js_targets(extra: &[PathBuf]) -> Vec<PathBuf> {
    if !extra.is_empty() {
        return targets_from_extra(extra).1;
    }
    let home = home_dir();
    let mut out = vec![
        PathBuf::from("/Applications/Antigravity IDE.app/Contents/Resources/app/out/main.js"),
        home.join("Applications/Antigravity IDE.app/Contents/Resources/app/out/main.js"),
    ];
    for cp in load_saved_paths() {
        let (_, cj) = expand_custom_path(&cp);
        out.extend(cj);
    }
    dedup_paths(out).into_iter().filter(|p| !has_bak_component(p)).collect()
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn linux_scan_antigravity_roots(base_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for base in base_dirs {
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    let lower = name.to_lowercase();
                    if lower.contains("antigravity") && !lower.contains(".bak") {
                        roots.push(p);
                    }
                }
            }
        }
    }
    roots
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn find_bin_targets(extra: &[PathBuf]) -> Vec<PathBuf> {
    if !extra.is_empty() {
        return targets_from_extra(extra).0;
    }
    let home = home_dir();
    let mut out = vec![
        PathBuf::from("/opt/antigravity-Linux/resources/bin/language_server"),
        home.join(".gemini/bin/agy"),
        home.join(".local/bin/agy"),
    ];
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let p = dir.join("agy");
            if p.is_file() {
                out.push(p);
            }
        }
    }
    let scan_bases = [
        PathBuf::from("/opt"),
        PathBuf::from("/usr/share"),
        home.join(".local/opt"),
        home.join(".local/share"),
    ];
    for root in linux_scan_antigravity_roots(&scan_bases) {
        let (cb, _) = expand_custom_path(&root);
        out.extend(cb);
    }
    for cp in load_saved_paths() {
        let (cb, _) = expand_custom_path(&cp);
        out.extend(cb);
    }
    let unique: Vec<PathBuf> = dedup_paths(out)
        .into_iter()
        .filter(|p| !has_bak_component(p))
        .collect();
    let existing: Vec<PathBuf> = unique.iter().filter(|p| p.is_file()).cloned().collect();
    if existing.is_empty() { unique } else { existing }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn find_js_targets(extra: &[PathBuf]) -> Vec<PathBuf> {
    if !extra.is_empty() {
        return targets_from_extra(extra).1;
    }
    let home = home_dir();
    let mut out = vec![PathBuf::from("/opt/antigravity-ide-Linux/resources/app/out/main.js")];
    let scan_bases = [
        PathBuf::from("/opt"),
        PathBuf::from("/usr/share"),
        home.join(".local/opt"),
        home.join(".local/share"),
    ];
    for root in linux_scan_antigravity_roots(&scan_bases) {
        let (_, cj) = expand_custom_path(&root);
        out.extend(cj);
    }
    for cp in load_saved_paths() {
        let (_, cj) = expand_custom_path(&cp);
        out.extend(cj);
    }
    let unique: Vec<PathBuf> = dedup_paths(out)
        .into_iter()
        .filter(|p| !has_bak_component(p))
        .collect();
    let existing: Vec<PathBuf> = unique.iter().filter(|p| p.is_file()).cloned().collect();
    if existing.is_empty() { unique } else { existing }
}

#[cfg(windows)]
fn win_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for var in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)", "APPDATA"] {
        if let Some(val) = env::var_os(var) {
            let base = PathBuf::from(val);
            roots.push(base.join("Programs").join("Antigravity"));
            roots.push(base.join("Programs").join("Antigravity IDE"));
            roots.push(base.join("Antigravity"));
            roots.push(base.join("Antigravity IDE"));
        }
    }
    roots
}

#[cfg(windows)]
pub fn find_bin_targets(extra: &[PathBuf]) -> Vec<PathBuf> {
    if !extra.is_empty() {
        return targets_from_extra(extra).0;
    }
    let home = home_dir();
    let mut cands = vec![
        home.join(".gemini").join("bin").join("agy.exe"),
        home.join(".local").join("bin").join("agy.exe"),
        home.join(".gemini").join("antigravity").join("bin").join("language_server.exe"),
        home.join(".gemini").join("antigravity").join("bin").join("language_server_windows_x64.exe"),
    ];
    for root in win_roots() {
        cands.push(root.join("agy.exe"));
        for sub in [
            root.join("resources").join("bin"),
            root.join("resources").join("app").join("extensions").join("antigravity").join("bin"),
        ] {
            if let Ok(entries) = fs::read_dir(&sub) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        let lower = name.to_lowercase();
                        if lower.starts_with("language_server") && lower.ends_with(".exe") {
                            cands.push(p);
                        }
                    }
                }
            } else {
                cands.push(sub.join("language_server_windows_x64.exe"));
            }
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let p = dir.join("agy.exe");
            if p.is_file() {
                cands.push(p);
            }
        }
    }
    for cp in load_saved_paths() {
        let (cb, _) = expand_custom_path(&cp);
        cands.extend(cb);
    }
    let unique: Vec<PathBuf> = dedup_paths(cands)
        .into_iter()
        .filter(|p| !has_bak_component(p))
        .collect();
    let existing: Vec<PathBuf> = unique.iter().filter(|p| p.is_file()).cloned().collect();
    if existing.is_empty() { unique.into_iter().take(4).collect() } else { existing }
}

#[cfg(windows)]
pub fn find_js_targets(extra: &[PathBuf]) -> Vec<PathBuf> {
    if !extra.is_empty() {
        return targets_from_extra(extra).1;
    }
    let mut cands: Vec<PathBuf> = win_roots()
        .into_iter()
        .map(|r| r.join("resources").join("app").join("out").join("main.js"))
        .collect();
    for cp in load_saved_paths() {
        let (_, cj) = expand_custom_path(&cp);
        cands.extend(cj);
    }
    let unique: Vec<PathBuf> = dedup_paths(cands)
        .into_iter()
        .filter(|p| !has_bak_component(p))
        .collect();
    let existing: Vec<PathBuf> = unique.iter().filter(|p| p.is_file()).cloned().collect();
    if existing.is_empty() { unique.into_iter().take(2).collect() } else { existing }
}

// --- очистка V8-кеша Electron IDE после патча main.js ----------------------

pub fn clear_ide_v8_cache() -> usize {
    let mut profile_dirs = Vec::new();
    #[cfg(windows)]
    {
        if let Some(appdata) = env::var_os("APPDATA") {
            let base = PathBuf::from(appdata);
            profile_dirs.push(base.join("Antigravity IDE"));
            profile_dirs.push(base.join("Antigravity"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let base = home_dir().join("Library").join("Application Support");
        profile_dirs.push(base.join("Antigravity IDE"));
        profile_dirs.push(base.join("Antigravity"));
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let base = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"));
        profile_dirs.push(base.join("Antigravity IDE"));
        profile_dirs.push(base.join("Antigravity"));
    }

    let mut cleared = 0;
    for prof in profile_dirs {
        for sub in [prof.join("CachedData"), prof.join("Code Cache").join("js")] {
            if sub.is_dir() && fs::remove_dir_all(&sub).is_ok() {
                cleared += 1;
            }
        }
    }
    cleared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_standard_vector() {
        assert_eq!(sha1_hex12(b"abc"), "a9993e364706");
        assert_eq!(sha1_hex12(b""), "da39a3ee5e6b");
    }

    #[test]
    fn clean_path_strips_quotes() {
        assert_eq!(clean_path("  \"/opt/antigravity\"  "), PathBuf::from("/opt/antigravity"));
        assert_eq!(clean_path("'/tmp/test'"), PathBuf::from("/tmp/test"));
    }

    #[test]
    fn explicit_path_scopes_targets_only_to_extra() {
        let dir = env::temp_dir().join("ag_unblock_test_scope");
        let _ = fs::create_dir_all(&dir);
        let bin = dir.join("agy");
        let js = dir.join("main.js");
        fs::write(&bin, b"dummy").unwrap();
        fs::write(&js, b"dummy").unwrap();

        let bins = find_bin_targets(&[bin.clone()]);
        assert_eq!(bins, vec![bin]);
        assert!(find_js_targets(&[dir.join("agy")]).is_empty());

        let jss = find_js_targets(&[js.clone()]);
        assert_eq!(jss, vec![js]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    #[test]
    fn linux_scan_finds_local_opt_antigravity() {
        let base = env::temp_dir().join("ag_unblock_test_local_opt");
        let app = base.join("Antigravity-x64").join("resources").join("bin");
        let _ = fs::create_dir_all(&app);
        let ls = app.join("language_server");
        fs::write(&ls, b"dummy").unwrap();

        let roots = linux_scan_antigravity_roots(&[base.clone()]);
        assert_eq!(roots.len(), 1);
        let (bins, _) = expand_custom_path(&roots[0]);
        assert_eq!(bins, vec![ls]);

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    #[test]
    fn linux_scan_skips_bak_dirs() {
        let base = env::temp_dir().join("ag_unblock_test_skip_bak");
        let _ = fs::remove_dir_all(&base);
        let good = base.join("antigravity");
        let bak = base.join("antigravity.1107.bak");
        let _ = fs::create_dir_all(&good);
        let _ = fs::create_dir_all(&bak);

        let roots = linux_scan_antigravity_roots(&[base.clone()]);
        assert_eq!(roots, vec![good]);
        assert!(has_bak_component(&bak.join("resources/app/out/main.js")));

        let _ = fs::remove_dir_all(&base);
    }
}
