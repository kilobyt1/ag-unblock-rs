// SPDX-License-Identifier: GPL-3.0-only

mod flow_ext;
mod gui;
mod i18n;
mod net;
mod patcher;
mod paths;

use std::env;
use std::fmt::Write as FmtWrite;
use std::fs;
use std::io::{self, Write};
use std::panic;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use flow_ext::run_flow_ext_output;
use i18n::{init_language, is_ru, set_ru, tr};
use net::{cmd_verify, resolve_v4, AUTH_HOST, GATE_HOSTS};
use patcher::{count_subslice, is_js_patched, patch_binary, patch_js, revert_file, NEW, OLD};
use paths::{backup_dir, clean_path, find_bin_targets, find_js_targets, save_custom_path};

pub const SUPPORT_URL: &str = "https://t.me/+_jsj3pvTqwc4Yzg6";

pub fn run_status_output(extra: &[PathBuf]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}",
        tr(
            "=== Клиентский гейт: патч ineligible -> inexigible ===",
            "=== Client gate: ineligible -> inexigible patch ==="
        )
    );
    for p in find_bin_targets(extra) {
        let _ = writeln!(out, "  {}", p.display());
        if !p.exists() {
            let _ = writeln!(out, "      {}", tr("нет файла", "not found"));
            continue;
        }
        match fs::read(&p) {
            Ok(d) => {
                let n_old = count_subslice(&d, OLD);
                let n_new = count_subslice(&d, NEW);
                let st = if n_new > 0 && n_old == 0 {
                    tr("ПРОПАТЧЕН", "PATCHED")
                } else {
                    tr("НЕ ПРОПАТЧЕН", "NOT PATCHED")
                };
                let _ = writeln!(out, "      ineligible={n_old}  inexigible={n_new}  -> {st}");
            }
            Err(e) => {
                let _ = writeln!(out, "      {}: {e}", tr("ошибка чтения", "read error"));
            }
        }
    }

    let _ = writeln!(
        out,
        "\n{}",
        tr("=== IDE: JS-обработчик отказа ===", "=== IDE: JS auth-gate handler ===")
    );
    for p in find_js_targets(extra) {
        let _ = writeln!(out, "  {}", p.display());
        if !p.exists() {
            let _ = writeln!(out, "      {}", tr("нет файла", "not found"));
            continue;
        }
        match fs::read(&p) {
            Ok(d) => {
                let patched = is_js_patched(&d);
                let _ = writeln!(
                    out,
                    "      -> {}",
                    if patched { tr("ПРОПАТЧЕН", "PATCHED") } else { tr("НЕ ПРОПАТЧЕН", "NOT PATCHED") }
                );
            }
            Err(e) => {
                let _ = writeln!(out, "      {}: {e}", tr("ошибка чтения", "read error"));
            }
        }
    }

    let _ = writeln!(
        out,
        "\n{}",
        tr(
            "=== Сеть: DNS-подмена gate-хостов (системный резолвер) ===",
            "=== Network: gate hosts DNS resolution (system resolver) ==="
        )
    );
    for &h in GATE_HOSTS.iter().chain(std::iter::once(&AUTH_HOST)) {
        let ips: Vec<String> = resolve_v4(h).into_iter().map(|ip| ip.to_string()).collect();
        let line = if ips.is_empty() {
            tr("НЕ РАЗРЕШАЕТСЯ", "UNRESOLVED").into()
        } else {
            ips.join(", ")
        };
        let _ = writeln!(out, "  {h}\n      {line}");
    }
    out
}

pub fn run_apply_output(skip_node: bool, extra: &[PathBuf]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", tr("=== Бинари ===", "=== Binaries ==="));
    for p in find_bin_targets(extra) {
        let _ = writeln!(out, "  {}: {}", p.display(), patch_binary(&p));
    }
    let _ = writeln!(out, "\n=== IDE JS ===");
    for p in find_js_targets(extra) {
        let _ = writeln!(out, "  {}: {}", p.display(), patch_js(&p, skip_node));
    }
    let _ = writeln!(out, "\n{}: {}", tr("Бэкапы", "Backups"), backup_dir().display());
    let _ = writeln!(
        out,
        "{}",
        tr("Перезапустите Antigravity / Antigravity IDE.", "Restart Antigravity / Antigravity IDE.")
    );
    out
}

pub fn run_revert_output(extra: &[PathBuf]) -> String {
    let mut out = String::new();
    for p in find_bin_targets(extra) {
        let _ = writeln!(out, "  {}: {}", p.display(), revert_file(&p, "Antigravity / agy"));
    }
    for p in find_js_targets(extra) {
        let _ = writeln!(out, "  {}: {}", p.display(), revert_file(&p, "Antigravity IDE"));
    }
    out
}

fn cmd_status(extra: &[PathBuf]) -> ExitCode {
    print!("{}", run_status_output(extra));
    ExitCode::SUCCESS
}

fn cmd_apply(skip_node: bool, extra: &[PathBuf]) -> ExitCode {
    print!("{}", run_apply_output(skip_node, extra));
    ExitCode::SUCCESS
}

fn cmd_revert(extra: &[PathBuf]) -> ExitCode {
    print!("{}", run_revert_output(extra));
    ExitCode::SUCCESS
}

#[cfg(windows)]
fn enable_utf8_console() {
    extern "system" {
        fn SetConsoleOutputCP(code_page_id: u32) -> i32;
        fn SetConsoleCP(code_page_id: u32) -> i32;
    }
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
    }
}

#[cfg(not(windows))]
fn enable_utf8_console() {}

pub fn open_url(url: &str) {
    println!("{}: {url}", tr("Открытие", "Opening"));
    #[cfg(windows)]
    let res = {
        let sys_root = env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let cmd_path = PathBuf::from(sys_root).join("System32").join("cmd.exe");
        Command::new(cmd_path).args(["/C", "start", "", url]).spawn()
    };
    #[cfg(target_os = "macos")]
    let res = Command::new("/usr/bin/open").arg(url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let res = Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = res {
        println!(
            "{} ({e}). {}",
            tr("Не удалось открыть браузер автоматически", "Failed to open browser automatically"),
            tr("Скопируйте ссылку выше вручную.", "Copy the link above manually.")
        );
    }
}

fn run_menu() -> ExitCode {
    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        println!("\n=== ag-unblock ===");
        println!("{}: {SUPPORT_URL}", tr("Чат поддержки", "Support chat"));
        println!("  1. {}", tr("Статус (файлы и DNS)", "Status (files & DNS)"));
        println!("  2. {}", tr("Применить патч (apply)", "Apply patch (apply)"));
        println!(
            "  3. {}",
            tr(
                "Применить патч без проверки Node.js (apply --no-node)",
                "Apply patch without Node.js check (apply --no-node)"
            )
        );
        println!("  4. {}", tr("Откатить патч (revert)", "Revert patch (revert)"));
        println!("  5. {}", tr("Проверить сеть и сертификаты (verify)", "Verify network & certificates (verify)"));
        println!("  6. {}", tr("Открыть чат поддержки (Telegram)", "Open support chat (Telegram)"));
        println!("  7. {}", tr("Добавить папку/файл вручную", "Add custom folder/file path"));
        println!("  8. {}", tr("Язык / Language: RU -> EN", "Language / Язык: EN -> RU"));
        println!("  9. {}", tr("Google Flow (распаковать расширение для браузера)", "Google Flow (extract browser extension)"));
        println!("  0. {}", tr("Выход", "Exit"));
        print!("\n{} [0-9]: ", tr("Выберите действие", "Select an action"));
        let _ = io::stdout().flush();

        line.clear();
        match stdin.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }

        println!();
        match line.trim() {
            "1" => { let _ = cmd_status(&[]); }
            "2" => { let _ = cmd_apply(false, &[]); }
            "3" => { let _ = cmd_apply(true, &[]); }
            "4" => { let _ = cmd_revert(&[]); }
            "5" => { let _ = cmd_verify(); }
            "6" => { open_url(SUPPORT_URL); }
            "7" => {
                print!("{}: ", tr("Введите путь к папке установки или файлу", "Enter install folder or file path"));
                let _ = io::stdout().flush();
                let mut raw = String::new();
                if stdin.read_line(&mut raw).is_ok() && !raw.trim().is_empty() {
                    println!("{}", save_custom_path(&raw));
                }
            }
            "8" => {
                set_ru(!is_ru());
                continue;
            }
            "9" => {
                println!("{}", run_flow_ext_output());
            }
            "0" | "q" | "exit" => break,
            _ => {
                println!("{}", tr("Неизвестный пункт. Введите цифру от 0 до 9.", "Unknown option. Enter a digit from 0 to 9."));
                continue;
            }
        }

        print!("\n{}", tr("Нажмите Enter, чтобы вернуться в меню...", "Press Enter to return to menu..."));
        let _ = io::stdout().flush();
        line.clear();
        if matches!(stdin.read_line(&mut line), Ok(0) | Err(_)) {
            break;
        }
    }
    ExitCode::SUCCESS
}

fn parse_extra_paths(args: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--path" && i + 1 < args.len() {
            out.push(clean_path(&args[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

fn main() -> ExitCode {
    enable_utf8_console();
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let args = init_language(&raw_args);
    let extra = if args.len() > 1 { parse_extra_paths(&args[1..]) } else { Vec::new() };
    match args.first().map(String::as_str) {
        None | Some("gui") | Some("--gui") => match panic::catch_unwind(gui::run_gui) {
            Ok(Ok(())) => ExitCode::SUCCESS,
            Ok(Err(e)) => {
                eprintln!("{}: {e}", tr("GUI недоступен, переход в консольное меню", "GUI unavailable, falling back to CLI menu"));
                run_menu()
            }
            Err(_) => {
                eprintln!(
                    "{}",
                    tr(
                        "GUI не смог инициализироваться (OpenGL/драйвер), переход в консольное меню",
                        "GUI failed to initialize (OpenGL/driver), falling back to CLI menu"
                    )
                );
                run_menu()
            }
        },
        Some("--cli") | Some("menu") => run_menu(),
        Some("status") => cmd_status(&extra),
        Some("apply") => cmd_apply(args[1..].iter().any(|a| a == "--no-node"), &extra),
        Some("revert") => cmd_revert(&extra),
        Some("verify") => cmd_verify(),
        Some("add-path") if args.len() >= 2 => {
            println!("{}", save_custom_path(&args[1]));
            ExitCode::SUCCESS
        }
        Some("flow-ext") => {
            println!("{}", run_flow_ext_output());
            ExitCode::SUCCESS
        }
        Some("support") => {
            open_url(SUPPORT_URL);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "{}",
                tr(
                    "Использование: ag-unblock [gui | --cli | status | apply [--no-node] | revert | verify | flow-ext | add-path <путь> | support] [--path <путь>] [--lang ru|en]",
                    "Usage: ag-unblock [gui | --cli | status | apply [--no-node] | revert | verify | flow-ext | add-path <path> | support] [--path <path>] [--lang ru|en]"
                )
            );
            ExitCode::from(2)
        }
    }
}
