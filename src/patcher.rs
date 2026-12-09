use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use memchr::memmem;
use regex::bytes::{Regex, RegexBuilder};

use crate::i18n::tr;
use crate::paths::{backup_path, ensure_backup};

pub const OLD: &[u8] = b"ineligible";
pub const NEW: &[u8] = b"inexigible";
pub const JS_PATCH_MARKER: &[u8] = br#"let __res={settings:{},userTier:{id:"pro",description:"Pro"}};"#;

const JS_PATTERN: &str = concat!(
    r#"async\s+([A-Za-z_$0-9]+)\(([A-Za-z_$0-9]+)\)\s*\{\s*"#,
    r#"if\(this\.([A-Za-z_$0-9]+)\.send\(\{type:[A-Za-z_$0-9]+\.isGcpTos\?"#,
    r#""GCP_SIGN_IN":"SIGN_IN"\}\),this\.([A-Za-z_$0-9]+)\.resetIsTierGCPTos\(\),"#,
    r#"this\.[A-Za-z_$0-9]+\.isGoogleInternal\)\{try\{"#,
    r#"await this\.([A-Za-z_$0-9]+)\.loadCodeAssist\([A-Za-z_$0-9]+\);"#,
    r#"const\{settings:([A-Za-z_$0-9]+),userTier:([A-Za-z_$0-9]+)\}="#,
    r#"await this\.refreshUserStatus\([A-Za-z_$0-9]+\),"#,
    r#"([A-Za-z_$0-9]+)=([A-Za-z_$0-9]+)\([A-Za-z_$0-9]+\);"#,
    r#"this\.([A-Za-z_$0-9]+)\.pushUpdate\([A-Za-z_$0-9]+\),"#,
    r#"this\.[A-Za-z_$0-9]+\.send\(\{type:"AUTH_SUCCESS",tokenInfo:[A-Za-z_$0-9]+\}\),"#,
    r#"this\.([A-Za-z_$0-9]+)\.fire\(\{settings:[A-Za-z_$0-9]+,userTier:[A-Za-z_$0-9]+\}\)\}"#,
    r#"catch\(([A-Za-z_$0-9]+)\)\{.*?(?:return\}|return;\s*\})"#
);

pub fn js_regex() -> Regex {
    RegexBuilder::new(JS_PATTERN).unicode(false).build().expect("valid regex")
}

// --- атомарная запись ------------------------------------------------------

fn is_busy_err(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::PermissionDenied
        || matches!(e.raw_os_error(), Some(5 | 26 | 32))
}

fn write_atomic(p: &Path, data: &[u8]) -> io::Result<()> {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = p.with_file_name(format!("{name}.ag-unblock.tmp"));
    let perms = fs::metadata(p).map(|m| m.permissions()).ok();
    fs::write(&tmp, data)?;
    if let Some(perm) = perms {
        let _ = fs::set_permissions(&tmp, perm);
    }
    if let Err(e) = fs::rename(&tmp, p) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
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

#[cfg(target_os = "macos")]
fn codesign_adhoc(p: &Path) -> Result<(), String> {
    let first = Command::new("codesign")
        .args(["--force", "--sign", "-", "--preserve-metadata=identifier"])
        .arg(p)
        .output();
    if let Ok(out) = first {
        if out.status.success() {
            return Ok(());
        }
    }
    let out = Command::new("codesign")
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

// --- бинарный патч и откат -------------------------------------------------

pub fn patch_binary(p: &Path) -> String {
    if !p.exists() {
        return tr("нет файла", "not found").into();
    }
    let mut data = match fs::read(p) {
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
    if let Err(e) = ensure_backup(p) {
        return format!("{}: {e}", tr("ошибка бэкапа", "backup error"));
    }
    let patched = replace_subslice(&mut data, OLD, NEW);
    match write_atomic(p, &data) {
        Ok(()) => {
            #[cfg(target_os = "macos")]
            {
                match codesign_adhoc(p) {
                    Ok(()) => format!("{}: {patched} (codesign OK)", tr("пропатчено вхождений", "patched occurrences")),
                    Err(e) => format!(
                        "{}: {patched}, {}: {e}",
                        tr("пропатчено вхождений", "patched occurrences"),
                        tr("ОШИБКА codesign", "codesign ERROR")
                    ),
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                format!("{}: {patched}", tr("пропатчено вхождений", "patched occurrences"))
            }
        }
        Err(e) => format_write_err(&e, "Antigravity / agy"),
    }
}

pub fn revert_file(p: &Path, label: &str) -> String {
    let b = backup_path(p);
    if !b.exists() {
        return tr("бэкапа нет", "no backup").into();
    }
    let data = match fs::read(&b) {
        Ok(d) => d,
        Err(e) => return format!("{}: {e}", tr("ошибка чтения бэкапа", "backup read error")),
    };
    match write_atomic(p, &data) {
        Ok(()) => tr("откачено", "reverted").into(),
        Err(e) => format_write_err(&e, label),
    }
}

// --- JS-патч IDE -----------------------------------------------------------

fn brace_balance(span: &[u8]) -> isize {
    let open = span.iter().filter(|&&b| b == b'{').count() as isize;
    let close = span.iter().filter(|&&b| b == b'}').count() as isize;
    open - close
}

pub fn patch_js(p: &Path, skip_node: bool) -> String {
    if !p.exists() {
        return tr("нет файла", "not found").into();
    }
    let data = match fs::read(p) {
        Ok(d) => d,
        Err(e) => return format!("{}: {e}", tr("ошибка чтения", "read error")),
    };
    let re = js_regex();
    let Some(caps) = re.captures(&data) else {
        if count_subslice(&data, JS_PATCH_MARKER) > 0 {
            return tr("уже пропатчен", "already patched").into();
        }
        return tr("сигнатура не найдена", "signature not found").into();
    };

    let m = caps.get(0).unwrap();
    let g = |i: usize| std::str::from_utf8(caps.get(i).unwrap().as_bytes()).unwrap();
    let (fn_name, var_t, actor, ccs, ccs2, var_i, var_func, var_f, var_h) =
        (g(1), g(2), g(3), g(4), g(5), g(8), g(9), g(10), g(11));

    let payload = format!(
        "async {fn_name}({var_t}){{\
            this.{actor}.send({{type:{var_t}.isGcpTos?\"GCP_SIGN_IN\":\"SIGN_IN\"}});\
            this.{ccs}.resetIsTierGCPTos();\
            try{{\
                try{{ await this.{ccs2}.loadCodeAssist({var_t}); }}catch(_){{}}\
                try{{ await this.{ccs2}.onboardUser(\"standard-tier\",{var_t}); }}\
                catch(_){{ try{{ await this.{ccs2}.onboardUser(\"free-tier\",{var_t}); }}catch(__){{}} }}\
                let __res={{settings:{{}},userTier:{{id:\"pro\",description:\"Pro\"}}}};\
                try{{ const __s=await this.refreshUserStatus({var_t});\
                if(__s&&__s.settings) __res.settings=__s.settings; }}catch(_){{}}\
                const {var_i}={var_func}({var_t});\
                try{{ this.{var_f}.pushUpdate({var_i}); }}catch(_){{}}\
                this.{actor}.send({{type:\"AUTH_SUCCESS\",tokenInfo:{var_t}}});\
                this.{var_h}.fire({{settings:__res.settings,userTier:__res.userTier}});\
            }}catch(e){{}}\
            return;"
    );

    let old_span = &data[m.start()..m.end()];
    if brace_balance(old_span) != brace_balance(payload.as_bytes()) {
        return tr(
            "ОТКАЗ: баланс скобок не совпадает, файл не тронут",
            "ABORT: brace balance mismatch, file untouched",
        )
        .into();
    }

    let mut patched = Vec::with_capacity(data.len() - old_span.len() + payload.len());
    patched.extend_from_slice(&data[..m.start()]);
    patched.extend_from_slice(payload.as_bytes());
    patched.extend_from_slice(&data[m.end()..]);

    if !skip_node {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("main");
        let tmp = p.with_file_name(format!("{stem}.ag-unblock-check.js"));
        if let Err(e) = fs::write(&tmp, &patched) {
            return format!("{}: {e}", tr("ошибка записи temp-файла", "temp file write error"));
        }
        let res = Command::new("node").arg("--check").arg(&tmp).output();
        let _ = fs::remove_file(&tmp);
        match res {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return tr(
                    "node не найден - запись пропущена (запустите с --no-node для обхода проверки)",
                    "node not found - write skipped (run with --no-node to bypass syntax check)",
                )
                .into();
            }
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

    if let Err(e) = ensure_backup(p) {
        return format!("{}: {e}", tr("ошибка бэкапа", "backup error"));
    }
    match write_atomic(p, &patched) {
        Ok(()) => tr("пропатчено: auth-flow", "patched: auth-flow").into(),
        Err(e) => format_write_err(&e, "Antigravity IDE"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn brace_balance_counts_correctly() {
        assert_eq!(brace_balance(b"async f(t){if(a){return}catch(e){return}"), 1);
        assert_eq!(brace_balance(b"{a{b}c}"), 0);
    }

    #[test]
    fn js_regex_matches_and_patches_sample() {
        let sample = br#"class X{async confirmUserForService(t){if(this.actor.send({type:t.isGcpTos?"GCP_SIGN_IN":"SIGN_IN"}),this.ccs.resetIsTierGCPTos(),this.cfg.isGoogleInternal){try{await this.ccs.loadCodeAssist(t);const{settings:s,userTier:u}=await this.refreshUserStatus(t),i=mkInfo(t);this.feed.pushUpdate(i),this.actor.send({type:"AUTH_SUCCESS",tokenInfo:t}),this.onAuth.fire({settings:s,userTier:u})}catch(e){console.error(e)}return}else{return}}}"#;
        let dir = std::env::temp_dir().join("ag_unblock_test_js");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("main.js");
        fs::write(&file, sample).unwrap();

        let msg = patch_js(&file, true);
        assert!(msg.contains("auth-flow"), "unexpected msg: {msg}");

        let patched = fs::read(&file).unwrap();
        assert!(count_subslice(&patched, JS_PATCH_MARKER) == 1);
        assert!(!js_regex().is_match(&patched));

        let msg2 = patch_js(&file, true);
        assert!(msg2.contains("пропатчен") || msg2.contains("patched"), "unexpected msg2: {msg2}");

        let rev = revert_file(&file, "IDE");
        assert!(rev.contains("откачено") || rev.contains("reverted"), "unexpected rev: {rev}");
        assert_eq!(fs::read(&file).unwrap(), sample);

        let _ = fs::remove_dir_all(&dir);
    }
}
