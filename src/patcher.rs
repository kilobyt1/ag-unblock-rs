// SPDX-License-Identifier: GPL-3.0-only

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use memchr::memmem;
use regex::bytes::{Regex, RegexBuilder};

use crate::i18n::tr;
use crate::paths::{backup_path, canonicalize_or_self, clear_ide_v8_cache, ensure_backup};

pub const OLD: &[u8] = b"ineligible";
pub const NEW: &[u8] = b"inexigible";
const JS_PATCH_PREFIX: &[u8] = b".resetIsTierGCPTos(),true/*ag-unblock:";
const JS_PATCH_LEGACY: &[u8] = b".resetIsTierGCPTos(),true/*ag-unblock*/)";

// Минималистичный патч условия `isGoogleInternal` в обработчике входа IDE:
// сохраняет оригинальное выражение в комментарии для обратимости без бэкапа.
const JS_PATTERN: &str = r"(\.resetIsTierGCPTos\(\),)(this\.[A-Za-z_$0-9]+\.isGoogleInternal)\)";
const JS_REVERT_PATTERN: &str = r"(\.resetIsTierGCPTos\(\),)true/\*ag-unblock:(this\.[A-Za-z_$0-9]+\.isGoogleInternal)\*/\)";

pub fn js_regex() -> Regex {
    RegexBuilder::new(JS_PATTERN).unicode(false).build().expect("valid regex")
}

fn js_revert_regex() -> Regex {
    RegexBuilder::new(JS_REVERT_PATTERN).unicode(false).build().expect("valid regex")
}

// --- атомарная запись (с сохранением симлинков и PID в .tmp) ---------------

fn is_busy_err(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::PermissionDenied
        || matches!(e.raw_os_error(), Some(5 | 26 | 32))
}

fn format_write_err(e: &io::Error, label: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        if e.kind() == io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(1 | 13)) {
            return tr(
                "ОШИБКА: macOS запретила запись (дайте Терминалу «Управление приложениями» в Настройках -> Конфиденциальность, или запустите через sudo)",
                "ERROR: macOS blocked write (grant Terminal 'App Management' in System Settings -> Privacy & Security, or run with sudo)",
            )
            .into();
        }
    }
    if is_busy_err(e) {
        format!(
            "{} ({label})",
            tr("ОШИБКА: файл занят или нет прав — закройте", "ERROR: file is busy or permission denied — close")
        )
    } else {
        format!("{}: {e}", tr("ошибка записи", "write error"))
    }
}

#[cfg(any(target_os = "macos", test))]
fn find_parent_app_bundle(p: &Path) -> Option<PathBuf> {
    for anc in p.ancestors().skip(1) {
        if let Some(ext) = anc.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("app") {
                return Some(anc.to_path_buf());
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn codesign_adhoc(p: &Path) -> Result<(), String> {
    let cs = "/usr/bin/codesign";
    let first = Command::new(cs)
        .args(["--force", "--sign", "-", "--preserve-metadata=identifier"])
        .arg(p)
        .output();
    if let Ok(out) = first {
        if out.status.success() {
            return Ok(());
        }
    }
    let out = Command::new(cs)
        .args(["--force", "--sign", "-"])
        .arg(p)
        .output()
        .map_err(|e| format!("{}: {e}", tr("не удалось запустить codesign", "failed to run codesign")))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("{} {}", tr("код выхода", "exit code"), out.status)
        } else {
            stderr
        })
    }
}

#[cfg(target_os = "macos")]
fn resign_parent_app_bundle(p: &Path) -> Result<bool, String> {
    let Some(app) = find_parent_app_bundle(p) else {
        return Ok(false);
    };
    let _ = Command::new("/usr/bin/xattr").args(["-cr"]).arg(&app).output();
    let out = Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(&app)
        .output()
        .map_err(|e| format!("{}: {e}", tr("не удалось запустить codesign для .app", "failed to run codesign for .app")))?;
    if out.status.success() {
        Ok(true)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("{} {}", tr("код выхода", "exit code"), out.status)
        } else {
            stderr
        })
    }
}

fn write_atomic_inner(p: &Path, data: &[u8], sign_macos: bool) -> Result<(), String> {
    let target = canonicalize_or_self(p);
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = target.with_file_name(format!("{name}.ag-unblock.{}.tmp", std::process::id()));
    let perms = fs::metadata(&target).map(|m| m.permissions()).ok();

    fs::write(&tmp, data).map_err(|e| format_write_err(&e, name))?;
    if let Some(perm) = perms {
        let _ = fs::set_permissions(&tmp, perm);
    }

    #[cfg(target_os = "macos")]
    if sign_macos {
        if let Err(e) = codesign_adhoc(&tmp) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("{}: {e}", tr("ОШИБКА codesign (файл не изменён)", "codesign ERROR (file untouched)")));
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = sign_macos;

    if let Err(e) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(format_write_err(&e, name));
    }
    Ok(())
}

// --- быстрый поиск/замена (SIMD memmem) ------------------------------------

pub fn count_subslice(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || haystack.len() < needle.len() {
        return 0;
    }
    memmem::find_iter(haystack, needle).count()
}

pub fn replace_subslice(data: &mut [u8], old: &[u8], new: &[u8]) -> usize {
    assert_eq!(old.len(), new.len());
    if old.is_empty() || data.len() < old.len() {
        return 0;
    }
    let finder = memmem::Finder::new(old);
    let mut count = 0;
    let mut pos = 0;
    while let Some(rel) = finder.find(&data[pos..]) {
        let idx = pos + rel;
        data[idx..idx + old.len()].copy_from_slice(new);
        count += 1;
        pos = idx + old.len();
    }
    count
}

// --- безопасный поиск node в PATH (без CWD / папки бинаря на Windows) ------

fn find_node_in_path() -> Option<PathBuf> {
    let exe_dir = env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let cwd = env::current_dir().ok();
    let bin_name = if cfg!(windows) { "node.exe" } else { "node" };
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() || dir == Path::new(".") {
            continue;
        }
        #[cfg(windows)]
        {
            if let Some(ref ed) = exe_dir {
                if dir.to_string_lossy().eq_ignore_ascii_case(&ed.to_string_lossy()) {
                    continue;
                }
            }
            if let Some(ref cd) = cwd {
                if dir.to_string_lossy().eq_ignore_ascii_case(&cd.to_string_lossy()) {
                    continue;
                }
            }
        }
        #[cfg(not(windows))]
        let _ = (&exe_dir, &cwd);

        let cand = dir.join(bin_name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

// --- бинарный патч и откат -------------------------------------------------

pub fn patch_binary(p: &Path) -> String {
    if !p.exists() {
        return tr("нет файла", "not found").into();
    }
    let target = canonicalize_or_self(p);
    let mut data = match fs::read(&target) {
        Ok(d) => d,
        Err(e) => return format!("{}: {e}", tr("ошибка чтения", "read error")),
    };
    let n_old = count_subslice(&data, OLD);
    let n_new = count_subslice(&data, NEW);
    if n_new > 0 && n_old == 0 {
        return format!("{} ({n_new} {})", tr("уже пропатчен", "already patched"), tr("вхожд.", "matches"));
    }
    if n_old == 0 {
        return tr("литерал не найден - нечего патчить", "literal not found - nothing to patch").into();
    }
    // Обновляем бэкап только если файл 100% чистый (n_new == 0), чтобы не затереть оригинал
    if n_new == 0 {
        if let Err(e) = ensure_backup(&target) {
            return format!("{}: {e}", tr("ошибка бэкапа", "backup error"));
        }
    }
    let patched = replace_subslice(&mut data, OLD, NEW);
    match write_atomic_inner(&target, &data, true) {
        Ok(()) => {
            #[cfg(target_os = "macos")]
            {
                match resign_parent_app_bundle(&target) {
                    Ok(true) => format!(
                        "{}: {patched} (codesign + .app OK)",
                        tr("пропатчено вхождений", "patched occurrences")
                    ),
                    Ok(false) => format!(
                        "{}: {patched} (codesign OK)",
                        tr("пропатчено вхождений", "patched occurrences")
                    ),
                    Err(e) => format!(
                        "{}: {patched}, {}: {e}",
                        tr("пропатчено вхождений", "patched occurrences"),
                        tr("ОШИБКА переподписи .app", ".app codesign ERROR")
                    ),
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                format!("{}: {patched}", tr("пропатчено вхождений", "patched occurrences"))
            }
        }
        Err(msg) => msg,
    }
}

pub fn revert_file(p: &Path, label: &str) -> String {
    let target = canonicalize_or_self(p);
    let is_js = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("js"))
        .unwrap_or(false);

    // Защита от даунгрейда: если файл на диске уже чистый (например, после обновления Antigravity),
    // не перезаписываем его старым бэкапом.
    if target.is_file() {
        if let Ok(cur) = fs::read(&target) {
            let currently_patched = if is_js {
                is_js_patched(&cur)
            } else {
                count_subslice(&cur, NEW) > 0
            };
            if !currently_patched {
                return tr("уже чистый — откат не нужен", "already clean — revert not needed").into();
            }
        }
    }

    let b = backup_path(&target);
    if !b.exists() {
        if target.is_file() {
            if is_js {
                if let Ok(cur) = fs::read(&target) {
                    let rev_re = js_revert_regex();
                    if let Some(caps) = rev_re.captures(&cur) {
                        let m = caps.get(0).unwrap();
                        let prefix = caps.get(1).unwrap().as_bytes();
                        let orig_expr = caps.get(2).unwrap().as_bytes();
                        let mut restored = Vec::with_capacity(cur.len());
                        restored.extend_from_slice(&cur[..m.start()]);
                        restored.extend_from_slice(prefix);
                        restored.extend_from_slice(orig_expr);
                        restored.push(b')');
                        restored.extend_from_slice(&cur[m.end()..]);
                        return match write_atomic_inner(&target, &restored, false) {
                            Ok(()) => {
                                let _ = clear_ide_v8_cache();
                                #[cfg(target_os = "macos")]
                                if let Err(e) = resign_parent_app_bundle(&target) {
                                    return format!(
                                        "{}, {}: {e}",
                                        tr("откачено на месте", "reverted in-place"),
                                        tr("ОШИБКА переподписи .app", ".app codesign ERROR")
                                    );
                                }
                                tr("откачено на месте", "reverted in-place").into()
                            }
                            Err(msg) => msg,
                        };
                    }
                }
            } else {
                // На Linux/Windows бинарный патч обратим на месте байт-в-байт даже без бэкапа
                #[cfg(not(target_os = "macos"))]
                if let Ok(mut data) = fs::read(&target) {
                    if count_subslice(&data, NEW) > 0 {
                        let reverted = replace_subslice(&mut data, NEW, OLD);
                        return match write_atomic_inner(&target, &data, false) {
                            Ok(()) => format!("{} ({reverted})", tr("откачено на месте", "reverted in-place")),
                            Err(msg) => msg,
                        };
                    }
                }
            }
        }
        let _ = label;
        return tr("бэкапа нет", "no backup").into();
    }
    let data = match fs::read(&b) {
        Ok(d) => d,
        Err(e) => return format!("{}: {e}", tr("ошибка чтения бэкапа", "backup read error")),
    };
    match write_atomic_inner(&target, &data, false) {
        Ok(()) => {
            if is_js {
                let _ = clear_ide_v8_cache();
            }
            #[cfg(target_os = "macos")]
            {
                if let Err(e) = resign_parent_app_bundle(&target) {
                    return format!("{}, {}: {e}", tr("откачено", "reverted"), tr("ОШИБКА переподписи .app", ".app codesign ERROR"));
                }
            }
            tr("откачено", "reverted").into()
        }
        Err(msg) => msg,
    }
}

// --- JS-патч IDE -----------------------------------------------------------

pub fn is_js_patched(data: &[u8]) -> bool {
    count_subslice(data, JS_PATCH_PREFIX) > 0 || count_subslice(data, JS_PATCH_LEGACY) > 0
}

pub fn patch_js(p: &Path, skip_node: bool) -> String {
    if !p.exists() {
        return tr("нет файла", "not found").into();
    }
    let target = canonicalize_or_self(p);
    let data = match fs::read(&target) {
        Ok(d) => d,
        Err(e) => return format!("{}: {e}", tr("ошибка чтения", "read error")),
    };
    if is_js_patched(&data) {
        return tr("уже пропатчен", "already patched").into();
    }
    let re = js_regex();
    let Some(caps) = re.captures(&data) else {
        return tr("сигнатура не найдена", "signature not found").into();
    };

    let m = caps.get(0).unwrap();
    let prefix = caps.get(1).unwrap().as_bytes();
    let orig_expr = caps.get(2).unwrap().as_bytes();
    let mut replacement = Vec::with_capacity(prefix.len() + orig_expr.len() + 24);
    replacement.extend_from_slice(prefix);
    replacement.extend_from_slice(b"true/*ag-unblock:");
    replacement.extend_from_slice(orig_expr);
    replacement.extend_from_slice(b"*/)");

    let mut patched = Vec::with_capacity(data.len() - (m.end() - m.start()) + replacement.len());
    patched.extend_from_slice(&data[..m.start()]);
    patched.extend_from_slice(&replacement);
    patched.extend_from_slice(&data[m.end()..]);

    if !skip_node {
        let Some(node_bin) = find_node_in_path() else {
            return tr(
                "node не найден - запись пропущена (запустите с --no-node для обхода проверки)",
                "node not found - write skipped (run with --no-node to bypass syntax check)",
            )
            .into();
        };
        let stem = target.file_stem().and_then(|s| s.to_str()).unwrap_or("main");
        let tmp = target.with_file_name(format!("{stem}.ag-unblock-check.{}.js", std::process::id()));
        if let Err(e) = fs::write(&tmp, &patched) {
            return format!("{}: {e}", tr("ошибка записи temp-файла", "temp file write error"));
        }
        let res = Command::new(&node_bin).arg("--check").arg(&tmp).output();
        let _ = fs::remove_file(&tmp);
        match res {
            Err(e) => return format!("{}: {e}", tr("ошибка запуска node", "node launch error")),
            Ok(out) if !out.status.success() => {
                return tr(
                    "ОТКАЗ: синтаксис не проходит проверку, файл не тронут",
                    "ABORT: syntax check failed, file untouched",
                )
                .into();
            }
            Ok(_) => {}
        }
    }

    if let Err(e) = ensure_backup(&target) {
        return format!("{}: {e}", tr("ошибка бэкапа", "backup error"));
    }
    match write_atomic_inner(&target, &patched, false) {
        Ok(()) => {
            let cleared = clear_ide_v8_cache();
            #[cfg(target_os = "macos")]
            let app_note = match resign_parent_app_bundle(&target) {
                Ok(true) => " (.app codesign OK)".to_string(),
                Ok(false) => String::new(),
                Err(e) => format!(", {}: {e}", tr("ОШИБКА переподписи .app", ".app codesign ERROR")),
            };
            #[cfg(not(target_os = "macos"))]
            let app_note = String::new();

            if cleared > 0 {
                format!(
                    "{} (V8 cache: -{cleared}){app_note}",
                    tr("пропатчено: isGoogleInternal", "patched: isGoogleInternal")
                )
            } else {
                format!("{}{app_note}", tr("пропатчено: isGoogleInternal", "patched: isGoogleInternal"))
            }
        }
        Err(msg) => msg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_parent_app_bundle_works() {
        assert_eq!(
            find_parent_app_bundle(Path::new("/Applications/Antigravity.app/Contents/Resources/bin/language_server")),
            Some(PathBuf::from("/Applications/Antigravity.app"))
        );
        assert_eq!(
            find_parent_app_bundle(Path::new("/Applications/Antigravity IDE.app/Contents/Resources/app/out/main.js")),
            Some(PathBuf::from("/Applications/Antigravity IDE.app"))
        );
        assert_eq!(find_parent_app_bundle(Path::new("/Users/test/.local/bin/agy")), None);
    }

    #[test]
    fn count_and_replace_subslice_work() {
        let mut buf = b"foo ineligible bar ineligibleTiers baz".to_vec();
        assert_eq!(count_subslice(&buf, OLD), 2);
        assert_eq!(count_subslice(&buf, NEW), 0);
        let n = replace_subslice(&mut buf, OLD, NEW);
        assert_eq!(n, 2);
        assert_eq!(&buf, b"foo inexigible bar inexigibleTiers baz");
        assert_eq!(count_subslice(&buf, OLD), 0);
        assert_eq!(count_subslice(&buf, NEW), 2);
    }

    #[test]
    fn js_regex_matches_and_patches_sample() {
        let sample = br#"class X{async confirmUserForService(t){if(this._authActor.send({type:"SIGN_IN"}),this._cloudCodeMainService.resetIsTierGCPTos(),this._productService.isGoogleInternal){try{await this._cloudCodeMainService.loadCodeAssist(t)}catch(e){}}}}"#;
        let dir = std::env::temp_dir().join("ag_unblock_test_js_v2");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("main.js");
        fs::write(&file, sample).unwrap();

        let msg = patch_js(&file, true);
        assert!(msg.contains("isGoogleInternal"), "unexpected msg: {msg}");

        let patched = fs::read(&file).unwrap();
        assert!(is_js_patched(&patched));
        assert!(!js_regex().is_match(&patched));

        let msg2 = patch_js(&file, true);
        assert!(msg2.contains("пропатчен") || msg2.contains("patched"), "unexpected msg2: {msg2}");

        let rev = revert_file(&file, "IDE");
        assert!(rev.contains("откачено") || rev.contains("reverted"), "unexpected rev: {rev}");
        assert_eq!(fs::read(&file).unwrap(), sample);

        // Повторный откат уже чистого файла не должен его трогать
        let rev_clean = revert_file(&file, "IDE");
        assert!(
            rev_clean.contains("чистый") || rev_clean.contains("clean"),
            "expected already-clean message, got: {rev_clean}"
        );

        // Откат JS на месте БЕЗ бэкапа
        let _ = patch_js(&file, true);
        let _ = fs::remove_file(backup_path(&file));
        let rev_inplace = revert_file(&file, "IDE");
        assert!(
            rev_inplace.contains("на месте") || rev_inplace.contains("in-place"),
            "expected in-place revert, got: {rev_inplace}"
        );
        assert_eq!(fs::read(&file).unwrap(), sample);

        let _ = fs::remove_dir_all(&dir);
    }
}
