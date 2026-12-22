// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui;

use crate::flow_ext::{extract_flow_extension, flow_ext_dir, open_folder, FLOW_URL};
use crate::i18n::{is_ru, set_ru, tr};
use crate::net::run_verify_output;
use crate::paths::save_custom_path;
use crate::{open_url, run_apply_output, run_revert_output, run_status_output, SUPPORT_URL};

const REPO_URL: &str = "https://github.com/kilobyt1/ag-unblock-rs";
const VIDEO_URL: &str = "https://youtu.be/8Q700iW13E8";

struct TaskResult {
    title: String,
    body: String,
    ok: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Antigravity,
    GoogleFlow,
}

enum FlowStatus {
    Extracted,
    Copied,
    ExtractErr(String),
    OpenErr(String),
}

struct AgUnblockApp {
    active_tab: ActiveTab,
    output: String,
    last_title: String,
    last_ok: Option<bool>,
    custom_path: String,
    show_about: bool,
    rx: Option<Receiver<TaskResult>>,
    busy_label: String,
    flow_ext_path: String,
    flow_status: Option<FlowStatus>,
}

impl AgUnblockApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(egui::Color32::from_rgb(235, 237, 242));
        visuals.extreme_bg_color = egui::Color32::from_rgb(22, 24, 29);
        cc.egui_ctx.set_visuals(visuals);

        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.5));
        cc.egui_ctx.set_style(style);

        let mut app = Self {
            active_tab: ActiveTab::Antigravity,
            output: String::new(),
            last_title: String::new(),
            last_ok: None,
            custom_path: String::new(),
            show_about: false,
            rx: None,
            busy_label: String::new(),
            flow_ext_path: flow_ext_dir().display().to_string(),
            flow_status: None,
        };
        app.start_task(
            tr("Статус", "Status").to_string(),
            cc.egui_ctx.clone(),
            || (None, run_status_output(&[])),
        );
        app
    }

    fn trigger_flow_extract(&mut self) {
        match extract_flow_extension() {
            Ok(dir) => {
                self.flow_ext_path = dir.display().to_string();
                self.flow_status = Some(FlowStatus::Extracted);
            }
            Err(e) => {
                self.flow_status = Some(FlowStatus::ExtractErr(e));
            }
        }
    }

    fn is_busy(&self) -> bool {
        self.rx.is_some()
    }

    fn start_task<F>(&mut self, title: String, ctx: egui::Context, job: F)
    where
        F: FnOnce() -> (Option<bool>, String) + Send + 'static,
    {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.busy_label = title.clone();
        self.rx = Some(rx);
        thread::spawn(move || {
            let (ok, body) = job();
            let _ = tx.send(TaskResult { title, body, ok });
            ctx.request_repaint();
        });
    }

    fn poll_task(&mut self) {
        let mut clear = false;
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.last_title = res.title;
                    self.output = res.body;
                    self.last_ok = res.ok;
                    clear = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.last_title = self.busy_label.clone();
                    self.output = tr(
                        "Ошибка: фоновая задача завершилась аварийно.",
                        "Error: background task terminated unexpectedly.",
                    )
                    .into();
                    self.last_ok = Some(false);
                    clear = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if clear {
            self.busy_label.clear();
            self.rx = None;
        }
    }

    fn action_button(ui: &mut egui::Ui, label: &str, fill: Option<egui::Color32>, hint: &str) -> egui::Response {
        let mut text = egui::RichText::new(label).size(14.5);
        if fill.is_some() {
            text = text.strong().color(egui::Color32::WHITE);
        }
        let mut btn = egui::Button::new(text).min_size(egui::vec2(0.0, 34.0));
        if let Some(c) = fill {
            btn = btn.fill(c);
        }
        ui.add(btn).on_hover_text(hint)
    }

    fn draw_lang_button(ui: &mut egui::Ui) -> egui::Response {
        let ru = is_ru();
        let label = if ru { "RU / EN" } else { "EN / RU" };
        let desired = egui::vec2(96.0, 28.0);
        let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());

        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&resp);
            let bg = if resp.hovered() {
                egui::Color32::from_rgb(56, 68, 86)
            } else {
                egui::Color32::from_rgb(42, 50, 62)
            };
            let stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(90, 115, 150));
            let p = ui.painter();
            p.rect(rect, 4.0, bg, stroke);

            // Мини-флаг 20x13 слева внутри кнопки (работает без эмодзи-шрифтов на всех ОС)
            let fw = 20.0;
            let fh = 13.0;
            let fx = rect.left() + 8.0;
            let fy = rect.center().y - fh * 0.5;
            let flag_rect = egui::Rect::from_min_size(egui::pos2(fx, fy), egui::vec2(fw, fh));

            if ru {
                let h3 = fh / 3.0;
                p.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(fx, fy), egui::vec2(fw, h3)),
                    0.0,
                    egui::Color32::from_rgb(245, 245, 245),
                );
                p.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(fx, fy + h3), egui::vec2(fw, h3)),
                    0.0,
                    egui::Color32::from_rgb(0, 82, 180),
                );
                p.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(fx, fy + 2.0 * h3), egui::vec2(fw, h3)),
                    0.0,
                    egui::Color32::from_rgb(216, 40, 40),
                );
            } else {
                // Флаг UK (синий фон + белый и красный кресты)
                p.rect_filled(flag_rect, 0.0, egui::Color32::from_rgb(1, 33, 105));
                let cx = flag_rect.center().x;
                let cy = flag_rect.center().y;
                // Диагонали
                let w_stroke = egui::Stroke::new(2.0_f32, egui::Color32::WHITE);
                p.line_segment([flag_rect.left_top(), flag_rect.right_bottom()], w_stroke);
                p.line_segment([flag_rect.left_bottom(), flag_rect.right_top()], w_stroke);
                // Белый прямой крест
                p.rect_filled(
                    egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(fw, 4.2)),
                    0.0,
                    egui::Color32::WHITE,
                );
                p.rect_filled(
                    egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(4.2, fh)),
                    0.0,
                    egui::Color32::WHITE,
                );
                // Красный прямой крест
                let red = egui::Color32::from_rgb(200, 16, 46);
                p.rect_filled(
                    egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(fw, 2.2)),
                    0.0,
                    red,
                );
                p.rect_filled(
                    egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(2.2, fh)),
                    0.0,
                    red,
                );
            }
            p.rect_stroke(flag_rect, 0.0, egui::Stroke::new(0.5_f32, egui::Color32::from_rgb(120, 125, 135)));

            p.text(
                egui::pos2(fx + fw + 8.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(13.5),
                visuals.text_color(),
            );
        }

        resp.on_hover_text(tr("Переключить язык: RU → EN", "Switch language: EN → RU"))
    }

    fn draw_about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        let mut open = self.show_about;
        egui::Window::new(tr("О программе", "About"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([440.0, 260.0])
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.heading(format!("ag-unblock v{}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label(tr(
                    "Кроссплатформенная утилита для снятия клиентской региональной блокировки Google Antigravity (Desktop 2.0, IDE, CLI) и проверки сети (DNS / TLS / GeoIP).",
                    "Cross-platform utility to remove client-side regional gates in Google Antigravity (Desktop 2.0, IDE, CLI) and verify DNS / TLS / GeoIP.",
                ));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr(
                        "Без локального прокси, фоновых служб и изменения системного DNS.",
                        "No local proxy, no background services, no system DNS modifications.",
                    ))
                    .color(egui::Color32::from_rgb(185, 193, 205)),
                );
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(format!("{}: kilobyt1", tr("Автор", "Author")));
                ui.label(format!("{}: GNU GPL v3.0", tr("Лицензия", "License")));
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("GitHub").clicked() {
                        open_url(REPO_URL);
                    }
                    if ui.button(tr("Видеоинструкция (YouTube)", "Video guide (YouTube)")).clicked() {
                        open_url(VIDEO_URL);
                    }
                    if ui.button(tr("Чат поддержки (Telegram)", "Support chat (Telegram)")).clicked() {
                        open_url(SUPPORT_URL);
                    }
                });
            });
        self.show_about = open;
    }

    fn draw_flow_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let back_btn = egui::Button::new(
                egui::RichText::new(tr("← Назад к Antigravity", "← Back to Antigravity")).size(14.0),
            )
            .min_size(egui::vec2(0.0, 34.0));
            if ui.add(back_btn).clicked() {
                self.active_tab = ActiveTab::Antigravity;
            }
            ui.add_space(6.0);
            ui.heading(tr(
                "Google Flow — расширение для браузера",
                "Google Flow — Browser Extension",
            ));
        });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label(tr(
                "Снимает клиентскую проверку региона на flow.google.com поверх вашего VPN. Без лишних разрешений, телеметрии и сторонних серверов.",
                "Removes the client-side region check on flow.google.com when used with your own VPN. Zero extra permissions, zero telemetry, zero external servers.",
            ));

            ui.add_space(10.0);

            ui.label(
                egui::RichText::new(tr(
                    "Папка с распакованным расширением:",
                    "Extracted extension folder:",
                ))
                .strong(),
            );
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                let mut path_ro = self.flow_ext_path.as_str();
                ui.add(
                    egui::TextEdit::singleline(&mut path_ro)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(ui.available_width() - 10.0),
                );
            });

            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                if Self::action_button(
                    ui,
                    tr("Открыть папку", "Open folder"),
                    Some(egui::Color32::from_rgb(45, 92, 168)),
                    tr(
                        "Открыть папку с расширением в файловом менеджере",
                        "Open the extracted extension folder in your file manager",
                    ),
                )
                .clicked()
                {
                    let mut dir = PathBuf::from(&self.flow_ext_path);
                    if !dir.is_dir() {
                        self.trigger_flow_extract();
                        dir = PathBuf::from(&self.flow_ext_path);
                    }
                    if dir.is_dir() {
                        if let Err(e) = open_folder(&dir) {
                            self.flow_status = Some(FlowStatus::OpenErr(e));
                        }
                    }
                }

                if Self::action_button(
                    ui,
                    tr("Копировать путь", "Copy path"),
                    None,
                    tr(
                        "Скопировать путь к папке расширения в буфер обмена",
                        "Copy the extension folder path to clipboard",
                    ),
                )
                .clicked()
                {
                    ui.output_mut(|o| o.copied_text = self.flow_ext_path.clone());
                    self.flow_status = Some(FlowStatus::Copied);
                }

                if Self::action_button(
                    ui,
                    tr("Перераспаковать", "Re-extract"),
                    None,
                    tr(
                        "Заново записать manifest.json и flow-patch.js в папку",
                        "Re-write manifest.json and flow-patch.js into the folder",
                    ),
                )
                .clicked()
                {
                    self.trigger_flow_extract();
                }

                if Self::action_button(
                    ui,
                    tr("Открыть flow.google.com", "Open flow.google.com"),
                    None,
                    tr("Открыть Google Flow в браузере", "Open Google Flow in your browser"),
                )
                .clicked()
                {
                    open_url(FLOW_URL);
                }
            });

            if let Some(st) = &self.flow_status {
                ui.add_space(6.0);
                let (ok, msg) = match st {
                    FlowStatus::Extracted => (
                        true,
                        tr(
                            "Расширение распаковано и готово к установке.",
                            "Extension extracted and ready to load.",
                        )
                        .to_string(),
                    ),
                    FlowStatus::Copied => (
                        true,
                        tr("Путь скопирован в буфер обмена.", "Path copied to clipboard.")
                            .to_string(),
                    ),
                    FlowStatus::ExtractErr(e) => (
                        false,
                        format!("{}: {e}", tr("Ошибка распаковки", "Extraction failed")),
                    ),
                    FlowStatus::OpenErr(e) => (
                        false,
                        format!("{}: {e}", tr("Не удалось открыть папку", "Failed to open folder")),
                    ),
                };
                let color = if ok {
                    egui::Color32::from_rgb(80, 220, 120)
                } else {
                    egui::Color32::from_rgb(245, 165, 65)
                };
                ui.label(egui::RichText::new(msg).color(color));
            }

            ui.add_space(12.0);

            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(28, 31, 38))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(tr(
                            "Как установить расширение (Chrome / Edge / Brave / Opera / Vivaldi / Яндекс):",
                            "How to install (Chrome / Edge / Brave / Opera / Vivaldi):",
                        ))
                        .strong()
                        .size(15.0),
                    );
                    ui.add_space(8.0);

                    let steps = if is_ru() {
                        [
                            "1. Включите свой VPN (рекомендуется сервер США или Европы).",
                            "2. Откройте в браузере страницу chrome://extensions (в Edge — edge://extensions).",
                            "3. Включите «Режим разработчика» (переключатель в правом верхнем углу).",
                            "4. Нажмите «Загрузить распакованное расширение» и выберите папку выше (или просто перетащите папку в окно браузера).",
                            "5. Откройте или обновите https://flow.google.com (Ctrl+Shift+R).",
                        ]
                    } else {
                        [
                            "1. Turn on your VPN (US or EU server recommended).",
                            "2. Open chrome://extensions in your browser (or edge://extensions in Edge).",
                            "3. Enable Developer mode (toggle in the top-right corner).",
                            "4. Click \"Load unpacked\" and select the folder above (or drag and drop the folder onto the page).",
                            "5. Open or refresh https://flow.google.com (Ctrl+Shift+R).",
                        ]
                    };

                    for step in steps {
                        ui.label(step);
                        ui.add_space(4.0);
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(tr(
                            "Примечание: не удаляйте распакованную папку — браузер загружает расширение напрямую из неё. Для работы по-прежнему нужен ваш VPN.",
                            "Note: keep the extracted folder on disk — your browser loads the unpacked extension from it. Your own VPN is still required.",
                        ))
                        .color(egui::Color32::from_rgb(175, 183, 196)),
                    );
                });
        });
    }
}

impl eframe::App for AgUnblockApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_task();

        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(format!("ag-unblock v{}", env!("CARGO_PKG_VERSION")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Self::draw_lang_button(ui).clicked() {
                        set_ru(!is_ru());
                    }
                    if ui.button(tr("О программе", "About")).clicked() {
                        self.show_about = !self.show_about;
                    }
                    if ui.button(tr("Чат поддержки (Telegram)", "Support chat (Telegram)")).clicked() {
                        open_url(SUPPORT_URL);
                    }
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("footer").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.is_busy() {
                    ui.spinner();
                    ui.label(format!("{}: {}...", tr("Выполняется", "Running"), self.busy_label));
                } else if !self.last_title.is_empty() {
                    let badge = match self.last_ok {
                        Some(true) => egui::RichText::new(tr("ОК", "OK")).color(egui::Color32::from_rgb(80, 220, 120)),
                        Some(false) => {
                            egui::RichText::new(tr("Есть проблемы", "Issues detected"))
                                .color(egui::Color32::from_rgb(245, 165, 65))
                        }
                        None => egui::RichText::new(tr("Готово", "Done")).color(egui::Color32::LIGHT_GRAY),
                    };
                    ui.label(format!("{}:", self.last_title));
                    ui.label(badge);
                } else {
                    ui.label(tr("Готов к работе", "Ready"));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Копировать лог", "Copy log")).clicked() {
                        ui.output_mut(|o| o.copied_text = self.output.clone());
                    }
                    if ui.button(tr("Очистить", "Clear")).clicked() {
                        self.output.clear();
                        self.last_title.clear();
                        self.last_ok = None;
                    }
                });
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.active_tab == ActiveTab::GoogleFlow {
                self.draw_flow_tab(ui);
                return;
            }

            let busy = self.is_busy();

            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    let h_apply = tr(
                        "Пропатчить бинари (language_server, agy) и IDE main.js с проверкой Node.js и сохранением бэкапов",
                        "Patch binaries (language_server, agy) and IDE main.js with Node.js syntax check and automatic backups",
                    );
                    if Self::action_button(
                        ui,
                        tr("Применить патч", "Apply patch"),
                        Some(egui::Color32::from_rgb(38, 125, 72)),
                        h_apply,
                    )
                    .clicked()
                    {
                        self.start_task(
                            tr("Применить патч", "Apply patch").to_string(),
                            ctx.clone(),
                            || (None, run_apply_output(false, &[])),
                        );
                    }

                    let h_nonode = tr(
                        "Применить патч без проверки синтаксиса main.js через Node.js (если Node.js не установлен)",
                        "Apply patch without Node.js syntax check for main.js (use when Node.js is not installed)",
                    );
                    if Self::action_button(
                        ui,
                        tr("Применить (--no-node)", "Apply (--no-node)"),
                        None,
                        h_nonode,
                    )
                    .clicked()
                    {
                        self.start_task(
                            tr("Применить (--no-node)", "Apply (--no-node)").to_string(),
                            ctx.clone(),
                            || (None, run_apply_output(true, &[])),
                        );
                    }

                    let h_status = tr(
                        "Показать найденные файлы Antigravity, статус патча и текущие DNS-записи",
                        "Show detected Antigravity files, patch status, and current DNS records",
                    );
                    if Self::action_button(ui, tr("Статус", "Status"), None, h_status).clicked() {
                        self.start_task(
                            tr("Статус", "Status").to_string(),
                            ctx.clone(),
                            || (None, run_status_output(&[])),
                        );
                    }

                    let h_revert = tr(
                        "Откатить все изменения и восстановить оригинальные файлы из папки backup/",
                        "Revert all changes and restore original files from backup/",
                    );
                    if Self::action_button(ui, tr("Откатить", "Revert"), None, h_revert).clicked() {
                        self.start_task(
                            tr("Откатить", "Revert").to_string(),
                            ctx.clone(),
                            || (None, run_revert_output(&[])),
                        );
                    }

                    let h_verify = tr(
                        "Проверить DNS, TLS-сертификаты Google, IPv4/IPv6, геолокацию Google и ответ API (401)",
                        "Check DNS, Google TLS certificates, IPv4/IPv6, Google Geolocation, and API 401 probe",
                    );
                    if Self::action_button(
                        ui,
                        tr("Проверить сеть", "Verify network"),
                        None,
                        h_verify,
                    )
                    .clicked()
                    {
                        self.start_task(
                            tr("Проверка сети", "Network verify").to_string(),
                            ctx.clone(),
                            || {
                                let (ok, txt) = run_verify_output();
                                (Some(ok), txt)
                            },
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let h_flow = tr(
                            "Отдельная функция: распаковать расширение для разблокировки Google Flow (поверх VPN) и открыть инструкцию",
                            "Separate feature: extract browser extension to unlock Google Flow (with your VPN) and view install guide",
                        );
                        if Self::action_button(
                            ui,
                            "Google Flow",
                            Some(egui::Color32::from_rgb(45, 92, 168)),
                            h_flow,
                        )
                        .clicked()
                        {
                            self.active_tab = ActiveTab::GoogleFlow;
                            self.trigger_flow_extract();
                        }
                    });
                });

                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label(tr("Свой путь:", "Custom path:"));
                    let edit = egui::TextEdit::singleline(&mut self.custom_path)
                        .hint_text(
                            egui::RichText::new(tr(
                                "/путь/к/папке Antigravity или файлу",
                                "/path/to/Antigravity folder or file",
                            ))
                            .size(13.5)
                            .color(egui::Color32::from_rgb(145, 152, 165)),
                        )
                        .desired_width(ui.available_width() - 140.0);
                    let resp = ui.add(edit);
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let add_btn = ui
                        .add(egui::Button::new(tr("Добавить", "Add")).min_size(egui::vec2(0.0, 28.0)))
                        .on_hover_text(tr(
                            "Сохранить нестандартный путь установки в paths.txt",
                            "Save a custom installation path to paths.txt",
                        ));
                    if (add_btn.clicked() || enter) && !self.custom_path.trim().is_empty() {
                        let raw = self.custom_path.trim().to_string();
                        let res = save_custom_path(&raw);
                        self.output = res;
                        self.last_title = tr("Добавление пути", "Add path").to_string();
                        self.last_ok = None;
                        self.custom_path.clear();
                    }
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                let mut text = self.output.as_str();
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .frame(false),
                );
            });
        });

        self.draw_about_window(ctx);
    }
}

pub fn run_gui() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([880.0, 580.0])
            .with_min_inner_size([780.0, 420.0])
            .with_title(format!("ag-unblock v{}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    };
    eframe::run_native(
        "ag-unblock",
        options,
        Box::new(|cc| Ok(Box::new(AgUnblockApp::new(cc)))),
    )
    .map_err(|e| e.to_string())
}
