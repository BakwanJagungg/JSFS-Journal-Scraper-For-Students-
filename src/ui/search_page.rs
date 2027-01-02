//! Primary search workspace: hero keyword bar, manuscript uploader, 4 student presets,
//! dual live progress bars, 4 KPI cards, and high-speed virtualized results table.

use crate::engine::file_ops::open_url_with_feedback;
use crate::engine::manuscript::ManuscriptSummary;
use crate::engine::{EngineEvent, EventSink};
use crate::models::{fee_counts, partial_match_warning, UiJournalItem};
use crate::ui::i18n::{t, AppLanguage};
use crate::ui::state::{
    activity_badge_label, filtered_sorted_indices, format_duration, save_saved_profiles_to,
    upsert_saved_profile, ApcFilter, AppState, FilterSettings, QuickPreset, SearchProgressView,
    SortColumn,
};
use crate::ui::theme::{
    accent_button_h, activity_badge_colors, apc_badge_colors, btn_danger, btn_danger_h,
    btn_export_sheet_h, btn_primary_h, btn_secondary_h, card, card_divider, card_padded,
    danger_button_h, draw_vector_icon, match_badge_colors, page_header, pill_badge,
    pill_badge_compact, quartile_pill_colors, secondary_button_h, Palette, VectorIcon,
};
use egui::{
    Align, Align2, CornerRadius, Frame, Layout, Margin, ProgressBar, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::path::PathBuf;

fn table_cell(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, add_contents);
}

/// Table form of the next issue estimate: "September" becomes "Sep", and the current month
/// becomes "bln ini", so that it fits beside the submission badge.
fn short_next_issue(estimate: &str) -> String {
    if estimate.ends_with("(Bulan Ini)") {
        "bln ini".to_string()
    } else {
        estimate.chars().take(3).collect()
    }
}

fn clean_publisher_subtitle(journal_name: &str, publisher: &str, email_short: &str) -> String {
    let j_trim = journal_name.trim();
    let mut pub_clean = publisher.trim();
    if !j_trim.is_empty() && pub_clean.len() > j_trim.len() {
        let low_p = pub_clean.to_ascii_lowercase();
        let low_j = j_trim.to_ascii_lowercase();
        if low_p.starts_with(&low_j) {
            pub_clean = pub_clean[j_trim.len()..]
                .trim_start_matches(|c: char| {
                    c.is_whitespace() || matches!(c, '-' | ':' | '|' | '•' | ',' | '/')
                })
                .trim();
        }
    }
    let mut parts: Vec<&str> = Vec::new();
    if !pub_clean.is_empty() && pub_clean != "-" {
        parts.push(pub_clean);
    }
    let em = email_short.trim();
    if !em.is_empty() && em != "-" {
        parts.push(em);
    }
    parts.join(" • ")
}

pub enum SearchPageAction {
    None,
    StartSearch,
    StopSearch,
    PickManuscript(PathBuf),
    ClearManuscript,
    OpenDetail(usize),
    OpenCompare,
    CopyWa(Vec<usize>),
    OpenExcel,
    NavigateFilters,
}

fn preset_chip(
    ui: &mut Ui,
    p: &Palette,
    active: bool,
    title: &str,
    desc: &str,
    accent: egui::Color32,
) -> bool {
    let title_color = if active { p.accent } else { p.text };
    let pad_x = 10.0_f32;
    let pad_y = 5.0_f32;
    let dot_d = 8.0_f32;
    let gap = 6.0_f32;
    let max_chip_w = ui.max_rect().width().max(80.0);
    let max_text_w = (max_chip_w - pad_x * 2.0 - dot_d - gap).max(32.0);
    let galley =
        egui::WidgetText::from(RichText::new(title).size(12.0).strong().color(title_color))
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                max_text_w,
                egui::TextStyle::Body,
            );
    let chip_w = (pad_x * 2.0 + dot_d + gap + galley.size().x)
        .ceil()
        .min(max_chip_w);
    let chip_h = (pad_y * 2.0 + galley.size().y.max(dot_d)).ceil();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(chip_w, chip_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if active {
            p.accent_soft
        } else if resp.hovered() {
            p.control_hover
        } else {
            p.control_bg
        };
        let border = if active || resp.hovered() {
            p.accent
        } else {
            p.line
        };
        ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(if active { 1.5 } else { 1.0 }, border),
            StrokeKind::Inside,
        );
        ui.painter().circle_filled(
            egui::pos2(rect.left() + pad_x + dot_d * 0.5, rect.center().y),
            4.0,
            accent,
        );
        ui.painter().galley(
            egui::pos2(
                rect.left() + pad_x + dot_d + gap,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            title_color,
        );
    }
    resp.on_hover_text(desc).clicked()
}

fn toggle_topic_in_keyword(keyword: &mut String, topic: &str, all_topics: &[String]) {
    let topic_low = topic.trim().to_ascii_lowercase();
    let all_joined = all_topics.join(", ");
    if keyword.trim().eq_ignore_ascii_case(&all_joined) && all_topics.len() > 1 {
        *keyword = topic.trim().to_string();
        return;
    }
    let mut parts: Vec<String> = keyword
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if let Some(pos) = parts
        .iter()
        .position(|p| p.eq_ignore_ascii_case(&topic_low))
    {
        parts.remove(pos);
    } else {
        parts.push(topic.trim().to_string());
    }
    *keyword = parts.join(", ");
}

/// Unit of the progress counter. While the portals are read it counts result pages
/// (or API steps), not journals.
fn progress_unit(phase: &str, current_item: &str) -> &'static str {
    if current_item.contains(" Hal. ") {
        "halaman"
    } else if phase == "fase1_portal" && !current_item.starts_with("Alamat situs jurnal") {
        "langkah"
    } else {
        "jurnal"
    }
}

fn render_kpi_cards(
    ui: &mut Ui,
    p: &Palette,
    max_w: f32,
    short: bool,
    items: [(&str, usize, egui::Color32); 5],
) {
    let draw_kpi_card = |ui: &mut Ui, label: &str, value: usize, color: egui::Color32| {
        if short {
            // One line per card leaves room for more result rows.
            Frame::new()
                .fill(p.card_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let value = RichText::new(value.to_string()).size(15.0).strong();
                        ui.label(value.color(color));
                        let label = RichText::new(label).size(11.5).color(p.muted);
                        ui.add(egui::Label::new(label).truncate());
                    });
                });
            return;
        }
        Frame::new()
            .fill(p.card_bg)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(
                    RichText::new(value.to_string())
                        .size(18.0)
                        .strong()
                        .color(color),
                );
                ui.add(egui::Label::new(RichText::new(label).size(11.5).color(p.muted)).wrap());
            });
    };

    ui.scope(|ui| {
        ui.set_max_width(max_w);
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
        if max_w < 620.0 {
            ui.columns(2, |cols| {
                for (idx, (label, value, color)) in items.into_iter().enumerate() {
                    let col = &mut cols[idx % 2];
                    if idx >= 2 {
                        col.add_space(10.0);
                    }
                    draw_kpi_card(col, label, value, color);
                }
            });
        } else {
            ui.columns(5, |cols| {
                for (idx, (label, value, color)) in items.into_iter().enumerate() {
                    draw_kpi_card(&mut cols[idx], label, value, color);
                }
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_search_page(
    ui: &mut Ui,
    p: &Palette,
    lang: AppLanguage,
    keyword: &mut String,
    target_text: &mut String,
    filters: &mut FilterSettings,
    app_state: &mut AppState,
    manuscript: Option<&ManuscriptSummary>,
    is_searching: bool,
    progress: &SearchProgressView,
    results: &[UiJournalItem],
    table_filter: &mut String,
    apc_filter: &mut ApcFilter,
    sort_col: &mut SortColumn,
    sort_desc: &mut bool,
    focus_search_input: &mut bool,
    sink: &EventSink,
) -> SearchPageAction {
    let mut action = SearchPageAction::None;
    let txt = t(lang);
    let is_en = matches!(lang, AppLanguage::En);

    // Live numbers while searching; afterwards they come from the listed journals themselves.
    let (kpi_total, kpi_free, kpi_paid, kpi_unknown) = if is_searching && progress.kpi_total > 0 {
        let unknown = progress
            .kpi_total
            .saturating_sub(progress.kpi_free + progress.kpi_paid);
        (
            progress.kpi_total,
            progress.kpi_free,
            progress.kpi_paid,
            unknown,
        )
    } else {
        let (free, paid, unknown) = fee_counts(results);
        (results.len(), free, paid, unknown)
    };
    let kpi_fast = progress.kpi_fast;
    let has_results = kpi_total > 0 || !results.is_empty();

    ScrollArea::vertical()
        .id_salt("search_page_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // On a laptop screen the results get the space that headings would take.
            let short = ui.ctx().viewport_rect().height() < 820.0;
            let gap = if short { 8.0 } else { 12.0 };
            let content_top = ui.cursor().top();
            let view_h = ui.clip_rect().height();
            let page_w = ui.available_width().max(320.0);
            ui.set_max_width(page_w);
            let content_w = if has_results {
                page_w
            } else {
                page_w.min(880.0)
            };
            let side_pad = ((page_w - content_w) * 0.5).max(0.0);
            let mut render_workspace = |ui: &mut Ui| {
            if has_results && !short {
                page_header(ui, p, txt.search_title, "");
            } else if !has_results {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(txt.search_title)
                            .size(21.0)
                            .strong()
                            .color(p.text),
                    );
                });
                ui.add_space(14.0);
            }

    // Card 1: Clean 2-Row Anti-Overflow Search Header + On-Demand Manuscript Chip Selector
    card(ui, p, |ui| {
        let card_inner_w = (content_w - 32.0).max(240.0);
        ui.set_width(card_inner_w);
        ui.set_max_width(card_inner_w);
        let mut enter_pressed = false;
        let narrow_bar = ui.available_width() < 760.0;

        let render_action_controls = |ui: &mut Ui,
                                      action: &mut SearchPageAction,
                                      target_text: &mut String,
                                      filters: &mut FilterSettings| {
            ui.label(RichText::new(txt.target_label).size(12.5).color(p.muted));
            let tgt_resp = ui.add_sized(
                [48.0, 34.0],
                egui::TextEdit::singleline(target_text)
                    .align(Align2::CENTER_CENTER)
                    .margin(Margin::symmetric(4, 6))
                    .hint_text("40"),
            );
            if tgt_resp.changed() {
                if let Ok(n) = target_text.trim().parse::<usize>() {
                    filters.clamp_target(n);
                    filters.active_preset = QuickPreset::Custom;
                }
            }
            if btn_secondary_h(ui, p, VectorIcon::Upload, txt.upload_ms, 34.0).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Dokumen Naskah", &["docx", "pdf"])
                    .pick_file()
                {
                    *action = SearchPageAction::PickManuscript(path);
                }
            }
            if is_searching {
                if danger_button_h(ui, p, txt.stop_search, 34.0).clicked() {
                    *action = SearchPageAction::StopSearch;
                }
            } else if btn_primary_h(ui, p, VectorIcon::Search, txt.start_search, 34.0).clicked() {
                if let Ok(n) = target_text.trim().parse::<usize>() {
                    filters.clamp_target(n);
                }
                *action = SearchPageAction::StartSearch;
            }
            if btn_secondary_h(ui, p, VectorIcon::Sliders, txt.filter_btn, 34.0).clicked() {
                *action = SearchPageAction::NavigateFilters;
            }
        };

        if narrow_bar {
            let input_w = ui.available_width().max(180.0);
            let resp = ui.add_sized(
                [input_w, 34.0],
                egui::TextEdit::singleline(keyword)
                    .align(Align2::LEFT_CENTER)
                    .margin(Margin::symmetric(10, 6))
                    .hint_text(txt.keyword_hint),
            );
            if *focus_search_input {
                resp.request_focus();
                *focus_search_input = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                enter_pressed = true;
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                render_action_controls(ui, &mut action, target_text, filters);
            });
        } else {
            // Baris 1: Input kata kunci (fleksibel) + Target + Unggah Naskah + Mulai Cari + Filter
            ui.allocate_ui(Vec2::new(ui.available_width(), 36.0), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if btn_secondary_h(ui, p, VectorIcon::Sliders, txt.filter_btn, 36.0).clicked() {
                        action = SearchPageAction::NavigateFilters;
                    }

                    if is_searching {
                        if danger_button_h(ui, p, txt.stop_search, 36.0).clicked() {
                            action = SearchPageAction::StopSearch;
                        }
                    } else if btn_primary_h(ui, p, VectorIcon::Search, txt.start_search, 36.0)
                        .clicked()
                    {
                        if let Ok(n) = target_text.trim().parse::<usize>() {
                            filters.clamp_target(n);
                        }
                        action = SearchPageAction::StartSearch;
                    }

                    if btn_secondary_h(ui, p, VectorIcon::Upload, txt.upload_ms, 36.0).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Dokumen Naskah", &["docx", "pdf"])
                            .pick_file()
                        {
                            action = SearchPageAction::PickManuscript(path);
                        }
                    }

                    let tgt_resp = ui.add_sized(
                        [48.0, 36.0],
                        egui::TextEdit::singleline(target_text)
                            .align(Align2::CENTER_CENTER)
                            .margin(Margin::symmetric(4, 7))
                            .hint_text("40"),
                    );
                    if tgt_resp.changed() {
                        if let Ok(n) = target_text.trim().parse::<usize>() {
                            filters.clamp_target(n);
                            filters.active_preset = QuickPreset::Custom;
                        }
                    }
                    ui.label(RichText::new(txt.target_label).size(12.5).color(p.muted));

                    let input_w = ui.available_width().max(120.0);
                    let resp = ui.add_sized(
                        [input_w, 36.0],
                        egui::TextEdit::singleline(keyword)
                            .align(Align2::LEFT_CENTER)
                            .margin(Margin::symmetric(10, 7))
                            .hint_text(txt.keyword_hint),
                    );
                    if *focus_search_input {
                        resp.request_focus();
                        *focus_search_input = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        enter_pressed = true;
                    }
                });
            });
        }
        if enter_pressed && !is_searching {
            if let Ok(n) = target_text.trim().parse::<usize>() {
                filters.clamp_target(n);
            }
            action = SearchPageAction::StartSearch;
        }

        ui.add_space(8.0);

        // Baris 2: Toolbar Ringkas Berbasis Dropdown (Preset & Profil) + Ringkasan Filter
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            let preset_base = match filters.active_preset {
                QuickPreset::SkripsiS1 => format!("Preset: {}", txt.preset_skripsi),
                QuickPreset::JurnalGratis => format!("Preset: {}", txt.preset_free),
                QuickPreset::TerbitTerdekat => format!("Preset: {}", txt.preset_soon),
                QuickPreset::CepatTerbitGaruda => format!("Preset: {}", txt.preset_fast_garuda),
                QuickPreset::ReputasiTinggi => format!("Preset: {}", txt.preset_high),
                QuickPreset::Custom => if is_en {
                    "Preset: Custom".to_string()
                } else {
                    "Preset: Kustom".to_string()
                },
            };
            let mut preset_disp = preset_base;
            if filters.only_open_submission {
                preset_disp.push_str(" • Open Submit");
            }
            if filters.offline_mode {
                preset_disp.push_str(" • Offline");
            }
            egui::ComboBox::from_id_salt("preset_dropdown_combo")
                .selected_text(preset_disp)
                .show_ui(ui, |ui| {
                    let presets = [
                        (QuickPreset::SkripsiS1, txt.preset_skripsi),
                        (QuickPreset::JurnalGratis, txt.preset_free),
                        (QuickPreset::TerbitTerdekat, txt.preset_soon),
                        (QuickPreset::CepatTerbitGaruda, txt.preset_fast_garuda),
                        (QuickPreset::ReputasiTinggi, txt.preset_high),
                    ];
                    for (preset, title) in presets {
                        if ui
                            .selectable_label(filters.active_preset == preset, title)
                            .clicked()
                        {
                            let msg = filters.apply_preset(preset);
                            *target_text = filters.target_count.to_string();
                            sink.send(crate::engine::EngineEvent::LogLine(msg.to_string()));
                            sink.send(crate::engine::EngineEvent::Toast(msg.to_string()));
                        }
                    }
                    ui.separator();
                    let open_lbl = if is_en {
                        "Open Submit / CFP Only"
                    } else {
                        "Hanya Open Submit / CFP"
                    };
                    if ui
                        .selectable_label(filters.only_open_submission, open_lbl)
                        .clicked()
                    {
                        filters.only_open_submission = !filters.only_open_submission;
                        filters.active_preset = QuickPreset::Custom;
                        let msg = if filters.only_open_submission {
                            "Filter Hanya Open Submit / CFP diaktifkan."
                        } else {
                            "Filter Hanya Open Submit / CFP dinonaktifkan."
                        };
                        sink.send(crate::engine::EngineEvent::Toast(msg.to_string()));
                    }
                    let offline_lbl = if is_en {
                        "Search Local Cache (Offline)"
                    } else {
                        "Cari dari Cache Lokal (Offline)"
                    };
                    if ui
                        .selectable_label(filters.offline_mode, offline_lbl)
                        .clicked()
                    {
                        filters.offline_mode = !filters.offline_mode;
                        let msg = if filters.offline_mode {
                            "Mode Offline diaktifkan: pencarian langsung dari cache SQLite lokal."
                        } else {
                            "Mode Online diaktifkan kembali."
                        };
                        sink.send(crate::engine::EngineEvent::Toast(msg.to_string()));
                    }
                });

            let prof_lbl = if is_en {
                format!("Profiles ({})", app_state.saved_profiles.len())
            } else {
                format!("Profil ({})", app_state.saved_profiles.len())
            };
            egui::ComboBox::from_id_salt("saved_profiles_combo")
                .selected_text(prof_lbl)
                .show_ui(ui, |ui| {
                    let save_lbl = if is_en {
                        "+ Save Current Search & Filters"
                    } else {
                        "+ Simpan Pencarian & Filter Ini"
                    };
                    if ui.selectable_label(false, save_lbl).clicked() {
                        let pname = if !keyword.trim().is_empty() {
                            keyword.trim().chars().take(24).collect::<String>()
                        } else {
                            format!("Profil {}", app_state.saved_profiles.len() + 1)
                        };
                        upsert_saved_profile(&mut app_state.saved_profiles, &pname, keyword, filters);
                        let _ = save_saved_profiles_to(
                            &crate::config::saved_profiles_path(),
                            &app_state.saved_profiles,
                        );
                        sink.send(crate::engine::EngineEvent::Toast(format!(
                            "Profil '{pname}' disimpan."
                        )));
                    }
                    ui.separator();
                    if app_state.saved_profiles.is_empty() {
                        ui.label(
                            RichText::new(if is_en {
                                "No saved profiles yet"
                            } else {
                                "Belum ada profil tersimpan"
                            })
                            .size(11.5)
                            .color(p.muted),
                        );
                    } else {
                        let cloned = app_state.saved_profiles.clone();
                        for prof in cloned {
                            if ui
                                .selectable_label(false, format!("{} ({})", prof.name, prof.keyword))
                                .clicked()
                            {
                                *keyword = prof.keyword.clone();
                                *filters = prof.filters.clone();
                                *target_text = filters.target_count.to_string();
                                sink.send(crate::engine::EngineEvent::Toast(format!(
                                    "Profil '{}' dimuat.",
                                    prof.name
                                )));
                            }
                        }
                    }
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut summary = filters.summary_text();
                if filters.only_open_submission && !results.is_empty() {
                    let open_cnt = results
                        .iter()
                        .filter(|r| r.submission_open == Some(true))
                        .count();
                    summary.push_str(&format!(" ({open_cnt}/{} lolos)", results.len()));
                }
                ui.add(
                    egui::Label::new(RichText::new(summary).size(11.5).color(p.muted))
                        .truncate(),
                );
            });
        });

        // Kartu Naskah & Rekomendasi Chip Topik (Hanya muncul saat naskah diunggah)
        if let Some(ms) = manuscript {
            card_divider(ui, p);

            let ms_name_disp = if ms.name.chars().count() > 40 {
                let truncated: String = ms.name.chars().take(39).collect();
                format!("{truncated}…")
            } else {
                ms.name.clone()
            };
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(card_inner_w);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                ui.scope(|ui| {
                    pill_badge(ui, &format!("📄 {ms_name_disp}"), p.good, p.good_soft);
                })
                .response
                .on_hover_text(&ms.name);
                let struct_lbl = if !ms.summary_badge.is_empty() {
                    ms.summary_badge.clone()
                } else {
                    format!("{} kata • ~{} ref", ms.word_count, ms.estimated_refs)
                };
                let (cl_fg, cl_bg) = if ms.imrad_complete {
                    (p.good, p.good_soft)
                } else {
                    (p.warn, p.warn_soft)
                };
                pill_badge(ui, &struct_lbl, cl_fg, cl_bg);

                if btn_danger(ui, p, VectorIcon::Trash, txt.remove_ms)
                    .on_hover_text(if is_en {
                        "Removes the manuscript and its entry in My Manuscripts. Your original file is not touched."
                    } else {
                        "Menghapus naskah dan catatannya di Koleksi Naskah Saya. Berkas asli Anda tidak diubah."
                    })
                    .clicked()
                {
                    action = SearchPageAction::ClearManuscript;
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(card_inner_w);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                pill_badge(
                    ui,
                    if is_en {
                        "🔒 Read on this computer, never uploaded"
                    } else {
                        "🔒 Dibaca di komputer ini, tidak diunggah"
                    },
                    p.good,
                    p.good_soft,
                );
            });

            let chips: Vec<String> = if !ms.recommended_topics.is_empty() {
                ms.recommended_topics.clone()
            } else {
                ms.detected_keywords.iter().take(6).cloned().collect()
            };

            if !chips.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(card_inner_w);
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    ui.label(
                        RichText::new(if is_en {
                            "Recommended Topics:"
                        } else {
                            "Rekomendasi Topik Naskah:"
                        })
                        .size(11.5)
                        .strong()
                        .color(p.muted),
                    );
                    for topic in &chips {
                        let is_selected = keyword
                            .split([',', ';'])
                            .any(|part| part.trim().eq_ignore_ascii_case(topic));
                        if preset_chip(
                            ui,
                            p,
                            is_selected,
                            topic,
                            "Klik untuk menambah atau menghapus topik ini di kolom pencarian",
                            p.accent,
                        ) {
                            toggle_topic_in_keyword(keyword, topic, &chips);
                        }
                    }

                    let auto_search_lbl = if is_en {
                        "🔍 Find Matching Journals Now"
                    } else {
                        "🔍 Cari Jurnal Cocok Sekarang"
                    };
                    if accent_button_h(ui, p, auto_search_lbl, 26.0).clicked() && !is_searching {
                        let top_topics = chips.iter().take(3).cloned().collect::<Vec<_>>();
                        if !top_topics.is_empty() {
                            *keyword = top_topics.join(", ");
                        }
                        if let Ok(n) = target_text.trim().parse::<usize>() {
                            filters.clamp_target(n);
                        }
                        action = SearchPageAction::StartSearch;
                        sink.send(crate::engine::EngineEvent::Toast(if is_en {
                            format!("Searching journals matching: {}", keyword)
                        } else {
                            format!("Mencari jurnal cocok untuk: {}", keyword)
                        }));
                    }

                    let use_all_lbl = if is_en {
                        "Use All Topics"
                    } else {
                        "Gunakan Semua Topik"
                    };
                    if secondary_button_h(ui, p, use_all_lbl, 26.0).clicked() {
                        *keyword = chips.join(", ");
                        sink.send(crate::engine::EngineEvent::Toast(format!(
                            "Seluruh topik naskah diisi: {}",
                            keyword
                        )));
                    }
                });
            }
        }
    });

    ui.add_space(gap);

    // Row 2: Progressive Disclosure 4 Compact KPI Cards (shown ONLY once results appear)
    if has_results {
        render_kpi_cards(
            ui,
            p,
            content_w,
            short,
            [
                (txt.kpi_total, kpi_total, p.text),
                (txt.kpi_free, kpi_free, p.good),
                (txt.kpi_paid, kpi_paid, p.warn),
                (txt.kpi_unknown, kpi_unknown, p.muted),
                (txt.kpi_soon, kpi_fast, p.accent),
            ],
        );
        ui.add_space(gap);
    }

    if let Some(warning) = partial_match_warning(results) {
        Frame::new()
            .fill(p.card_bg)
            .stroke(Stroke::new(1.0, p.warn))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(format!("⚠ {warning}"))
                        .size(13.0)
                        .strong()
                        .color(p.warn),
                );
            });
        ui.add_space(12.0);
    }

    // Row 3: Compact 1-Line Live Progress Strip (shown ONLY while actively searching)
    if is_searching {
        let frac = if progress.total > 0 {
            (progress.current as f32 / progress.total as f32).clamp(0.0, 1.0)
        } else if progress.percent > 0.0 {
            (progress.percent as f32 / 100.0).clamp(0.0, 1.0)
        } else {
            match progress.phase.as_str() {
                "fase1_portal" => 0.15,
                "fase3_ai" => 0.85,
                "fase4_export" => 0.95,
                _ => 0.05,
            }
        };
        let pct = (frac * 100.0).round() as u32;
        let unit = progress_unit(&progress.phase, &progress.current_item);
        let count_txt = if progress.total > 0 {
            format!("{} / {} {unit}", progress.current, progress.total)
        } else {
            format!("{} {unit}", progress.current)
        };
        card_padded(ui, p, 12, |ui| {
            let prog_inner_w = (content_w - 24.0).max(240.0);
            ui.set_width(prog_inner_w);
            ui.set_max_width(prog_inner_w);
            ui.allocate_ui_with_layout(
                Vec2::new(prog_inner_w, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    pill_badge(ui, &format!("{pct}%"), p.accent, p.accent_soft);
                    ui.label(RichText::new(count_txt).size(12.0).strong().color(p.text));
                    ui.add(
                        ProgressBar::new(frac)
                            .fill(p.accent)
                            .desired_height(7.0)
                            .desired_width((prog_inner_w * 0.22).clamp(80.0, 180.0)),
                    );
                    let status_line = if !progress.current_item.trim().is_empty() {
                        &progress.current_item
                    } else {
                        &progress.status_text
                    };
                    let rem_w = ui.available_width().max(60.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(rem_w, 22.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if let Some(eta) = progress.eta_seconds {
                                pill_badge(
                                    ui,
                                    &format!("Sisa ~{eta} dtk"),
                                    p.accent,
                                    p.accent_soft,
                                );
                            } else {
                                pill_badge(
                                    ui,
                                    &format_duration(progress.elapsed_seconds),
                                    p.muted,
                                    p.control_bg,
                                );
                            }
                            let status_w = ui.available_width().max(24.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(status_w, 20.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_max_width(status_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(status_line).size(11.5).color(p.muted),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        },
                    );
                },
            );
        });
        ui.add_space(gap);
    }

    // Row 4: Canvas-Direct Quick-Start (no nested outer box) or Virtualized Results Table Card
    if results.is_empty() && is_searching {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(if is_en {
                    "Journals appear here as soon as they have been checked."
                } else {
                    "Jurnal muncul di sini begitu selesai diperiksa."
                })
                .size(12.5)
                .color(p.muted),
            );
        });
    } else if results.is_empty() {
        if app_state.shows_no_result(keyword) {
            card(ui, p, |ui| {
                ui.label(
                    RichText::new(if is_en {
                        format!("No journals found for \"{}\"", keyword.trim())
                    } else {
                        format!("Tidak ada jurnal yang cocok untuk \"{}\"", keyword.trim())
                    })
                    .size(14.0)
                    .strong()
                    .color(p.text),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(match (filters.offline_mode, is_en) {
                            (true, true) => "Offline mode only searches journals you have opened in the last 14 days. Turn it off or try a more general keyword.",
                            (true, false) => "Mode offline hanya mencari jurnal yang tersimpan dalam 14 hari terakhir. Matikan mode offline atau pakai kata kunci yang lebih umum.",
                            (false, true) => "Try a more general keyword, or loosen the filters for accreditation, fee, and schedule.",
                            (false, false) => "Coba kata kunci yang lebih umum, atau longgarkan filter akreditasi, biaya, dan jadwal.",
                        })
                        .size(12.5)
                        .color(p.muted),
                    )
                    .wrap(),
                );
                let suggestions = crate::parser::doc_matcher::suggest_expanded_queries(keyword);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    if btn_secondary_h(ui, p, VectorIcon::Sliders, txt.filter_btn, 28.0).clicked() {
                        action = SearchPageAction::NavigateFilters;
                    }
                    for sug in suggestions {
                        if btn_secondary_h(ui, p, VectorIcon::Search, &sug, 28.0).clicked() {
                            *keyword = sug;
                            action = SearchPageAction::StartSearch;
                        }
                    }
                });
            });
        }
        let quick_w = ui.available_width().min(content_w);
        ui.set_max_width(quick_w);
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(if is_en {
                    "Quick-Start: Choose Your Student Workflow"
                } else {
                    "Mulai Cepat: Pilih Alur Pencarian Mahasiswa"
                })
                .size(17.0)
                .strong()
                .color(p.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(if is_en {
                    "Click any quick-action card below or type your research topic in the bar above."
                } else {
                    "Klik salah satu kartu aksi 1-klik di bawah atau ketik topik penelitian pada kolom di atas."
                })
                .size(12.5)
                .color(p.muted),
            );
        });
        ui.add_space(16.0);

        let draw_quick_card = |ui: &mut Ui,
                               card_w: f32,
                               icon: VectorIcon,
                               fg: egui::Color32,
                               soft_bg: egui::Color32,
                               title: &str,
                               desc: &str,
                               cta: &str| {
            let inner = Frame::new()
                .fill(p.card_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    let inner_card_w = (card_w - 32.0).max(100.0);
                    ui.set_width(inner_card_w);
                    ui.set_max_width(inner_card_w);
                    ui.set_min_height(132.0);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    ui.painter()
                        .rect_filled(badge_rect, CornerRadius::same(8), soft_bg);
                    draw_vector_icon(ui.painter(), badge_rect.shrink(7.0), icon, fg);
                    ui.add(
                        egui::Label::new(RichText::new(title).size(13.5).strong().color(p.text))
                            .wrap(),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(desc).size(12.0).color(p.muted)).wrap(),
                    );
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(cta).size(12.0).strong().color(fg)).wrap());
                });
            let resp = inner.response.interact(Sense::click());
            if resp.hovered() {
                ui.painter().rect_stroke(
                    inner.response.rect,
                    CornerRadius::same(12),
                    Stroke::new(1.0, fg),
                    StrokeKind::Inside,
                );
            }
            resp
        };

        let c1 = (
            VectorIcon::Book,
            p.accent,
            p.accent_soft,
            if is_en { "S1 Thesis Target (SINTA 3-5)" } else { "Target Skripsi S1 (SINTA 3-5)" },
            if is_en {
                "Applies S1 preset (SINTA 3-5, fast turnaround) and starts search instantly."
            } else {
                "Terapkan preset SINTA 3-5 dengan review bersahabat & langsung mulai cari."
            },
            if is_en { "→ Start 1-Click Search" } else { "→ Mulai Cari 1-Klik" },
        );
        let c2 = (
            VectorIcon::Spark,
            p.good,
            p.good_soft,
            if is_en { "Free Journals (Rp 0 APC)" } else { "Cari Jurnal Gratis (Rp 0)" },
            if is_en {
                "Filter zero-fee Diamond Open Access journals without any APC fees."
            } else {
                "Saring jurnal Diamond Open Access tanpa biaya APC sepeserpun untuk mahasiswa."
            },
            if is_en { "→ Search Free Journals" } else { "→ Cari Jurnal Bebas Biaya" },
        );
        let c3 = (
            VectorIcon::Refresh,
            p.accent,
            p.accent_soft,
            if is_en { "Fast Issue / Garuda Non-SINTA" } else { "Cepat Terbit / Garuda Non-SINTA" },
            if is_en {
                "Includes ISSN Garuda journals not yet SINTA-accredited and sorts by nearest issue."
            } else {
                "Sertakan jurnal Garuda ber-ISSN non-SINTA dan urutkan berdasar jadwal terbit terdekat."
            },
            if is_en { "→ Search Nearest Issues" } else { "→ Cari Terbit Terdekat" },
        );
        let c4 = (
            VectorIcon::Document,
            p.warn,
            p.warn_soft,
            if is_en { "Upload Manuscript (Word/PDF)" } else { "Unggah Naskah Word / PDF" },
            if is_en {
                "Reads the title, abstract, and keywords on this computer. Nothing is uploaded."
            } else {
                "Judul, abstrak, dan kata kunci dibaca di komputer ini. Naskah tidak diunggah."
            },
            if is_en { "→ Browse File (.docx/.pdf)" } else { "→ Pilih Berkas (.docx/.pdf)" },
        );

        let gap = 14.0_f32;
        let slot = |ui: &mut Ui,
                    w: f32,
                    card: &(VectorIcon, egui::Color32, egui::Color32, &str, &str, &str)| {
            ui.allocate_ui_with_layout(
                Vec2::new(w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(w);
                    ui.set_max_width(w);
                    draw_quick_card(ui, w, card.0, card.1, card.2, card.3, card.4, card.5)
                        .clicked()
                },
            )
            .inner
        };

        let (clicked1, clicked2, clicked3, clicked4) = if quick_w < 600.0 {
            let r1 = draw_quick_card(ui, quick_w, c1.0, c1.1, c1.2, c1.3, c1.4, c1.5);
            ui.add_space(gap);
            let r2 = draw_quick_card(ui, quick_w, c2.0, c2.1, c2.2, c2.3, c2.4, c2.5);
            ui.add_space(gap);
            let r3 = draw_quick_card(ui, quick_w, c3.0, c3.1, c3.2, c3.3, c3.4, c3.5);
            ui.add_space(gap);
            let r4 = draw_quick_card(ui, quick_w, c4.0, c4.1, c4.2, c4.3, c4.4, c4.5);
            (r1.clicked(), r2.clicked(), r3.clicked(), r4.clicked())
        } else if quick_w < 920.0 {
            let mut clicks = (false, false, false, false);
            let col_w = ((quick_w - gap) / 2.0).floor().max(160.0);
            ui.scope(|ui| {
                ui.set_max_width(quick_w);
                ui.spacing_mut().item_spacing.x = gap;
                ui.horizontal_top(|ui| {
                    clicks.0 = slot(ui, col_w, &c1);
                    clicks.1 = slot(ui, col_w, &c2);
                });
                ui.add_space(gap);
                ui.horizontal_top(|ui| {
                    clicks.2 = slot(ui, col_w, &c3);
                    clicks.3 = slot(ui, col_w, &c4);
                });
            });
            clicks
        } else {
            let mut clicks = (false, false, false, false);
            let total_gap = 3.0 * gap;
            let col_w = ((quick_w - total_gap) / 4.0).floor().max(160.0);
            ui.scope(|ui| {
                ui.set_max_width(quick_w);
                ui.spacing_mut().item_spacing.x = gap;
                ui.horizontal_top(|ui| {
                    clicks.0 = slot(ui, col_w, &c1);
                    clicks.1 = slot(ui, col_w, &c2);
                    clicks.2 = slot(ui, col_w, &c3);
                    clicks.3 = slot(ui, col_w, &c4);
                });
            });
            clicks
        };

        if clicked1 && !is_searching {
            filters.apply_preset(QuickPreset::SkripsiS1);
            *target_text = filters.target_count.to_string();
            if keyword.trim().is_empty() {
                *keyword = "Sistem Informasi".to_string();
            }
            action = SearchPageAction::StartSearch;
            sink.send(crate::engine::EngineEvent::Toast(if is_en {
                "Applied S1 Thesis Preset & searching...".to_string()
            } else {
                "Preset Skripsi S1 aktif & memulai pencarian...".to_string()
            }));
        }
        if clicked2 && !is_searching {
            filters.apply_preset(QuickPreset::JurnalGratis);
            *target_text = filters.target_count.to_string();
            if keyword.trim().is_empty() {
                *keyword = "Informatika".to_string();
            }
            action = SearchPageAction::StartSearch;
            sink.send(crate::engine::EngineEvent::Toast(if is_en {
                "Applied Free Journals Filter & searching...".to_string()
            } else {
                "Filter Jurnal Gratis Rp 0 aktif & memulai pencarian...".to_string()
            }));
        }
        if clicked3 && !is_searching {
            filters.apply_preset(QuickPreset::CepatTerbitGaruda);
            *target_text = filters.target_count.to_string();
            if keyword.trim().is_empty() {
                *keyword = "Sistem Informasi".to_string();
            }
            action = SearchPageAction::StartSearch;
            sink.send(crate::engine::EngineEvent::Toast(if is_en {
                "Applied Fast Issue / Garuda Non-SINTA Preset & searching...".to_string()
            } else {
                "Preset Cepat Terbit / Garuda Non-SINTA aktif & memulai pencarian...".to_string()
            }));
        }
        if clicked4 {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Dokumen Naskah", &["docx", "pdf"])
                .pick_file()
            {
                action = SearchPageAction::PickManuscript(path);
            }
        }
        ui.add_space(20.0);
    } else {
        card(ui, p, |ui| {
            let tbl_card_w = (content_w - 32.0).max(480.0);
            ui.set_width(tbl_card_w);
            ui.set_max_width(tbl_card_w);

        let bm_filter = app_state.only_bookmarked.then_some(&app_state.bookmarked_ids);
        let mut filtered = filtered_sorted_indices(
            results,
            table_filter,
            *apc_filter,
            bm_filter,
            *sort_col,
            *sort_desc,
        );
        if filters.only_open_submission {
            filtered.retain(|&idx| results[idx].submission_open == Some(true));
        }
        let bm_count = app_state.bookmarked_count(results);

        // Auto-Query Expansion banner when results are few (< 5 journals)
        if !is_searching && results.len() < 5 && !keyword.trim().is_empty() {
            let suggestions = crate::parser::doc_matcher::suggest_expanded_queries(keyword);
            if !suggestions.is_empty() {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(p.warn_soft)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(if matches!(lang, AppLanguage::En) {
                                    "Few results? Expand search to:"
                                } else {
                                    "Hasil sedikit? Perluas pencarian ke:"
                                })
                                .size(12.0)
                                .strong()
                                .color(p.warn),
                            );
                            for (idx, sug) in suggestions.iter().enumerate() {
                                if idx > 0 {
                                    ui.label(RichText::new("|").size(12.0).color(p.muted));
                                }
                                let btn = egui::Button::new(
                                    RichText::new(format!("[{sug}]"))
                                        .size(12.0)
                                        .strong()
                                        .color(p.accent),
                                )
                                .frame(false);
                                if ui
                                    .add(btn)
                                    .on_hover_text(if matches!(lang, AppLanguage::En) {
                                        "Click to search with this expanded query"
                                    } else {
                                        "Klik untuk langsung mencari kata kunci ini"
                                    })
                                    .clicked()
                                {
                                    *keyword = sug.clone();
                                    action = SearchPageAction::StartSearch;
                                }
                            }
                        });
                    });
                ui.add_space(6.0);
            }
        }

        // Table Toolbar (tightened gaps/padding fit all controls cleanly on 1 row at 1366px+)
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(tbl_card_w);
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 6.0);
            ui.spacing_mut().button_padding = Vec2::new(6.5, 4.0);
            ui.label(RichText::new(txt.results_heading).size(13.5).strong().color(p.text));
            pill_badge(
                ui,
                &format!("{} / {} {}", filtered.len(), results.len(), txt.results_unit),
                p.accent,
                p.accent_soft,
            );

            let (bm_fg, bm_fill, bm_border) = if app_state.only_bookmarked {
                (p.warn, p.warn_soft, p.warn)
            } else {
                (p.text, p.control_bg, p.line)
            };
            let bm_btn = egui::Button::new(
                RichText::new(format!("★ {} ({bm_count})", txt.shortlisted_btn))
                    .size(12.0)
                    .strong()
                    .color(bm_fg),
            )
            .fill(bm_fill)
            .stroke(Stroke::new(if app_state.only_bookmarked { 1.4 } else { 1.0 }, bm_border))
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(0.0, 26.0));
            if ui
                .add(bm_btn)
                .on_hover_text("Tampilkan hanya jurnal yang ditandai bintang")
                .clicked()
            {
                app_state.only_bookmarked = !app_state.only_bookmarked;
            }

            let can_compare = (2..=4).contains(&bm_count);
            let cmp_lbl = if matches!(lang, AppLanguage::En) {
                format!("Compare ({bm_count})")
            } else {
                format!("Bandingkan ({bm_count})")
            };
            if ui
                .add_enabled_ui(can_compare, |ui| secondary_button_h(ui, p, &cmp_lbl, 26.0))
                .inner
                .on_hover_text(if can_compare {
                    "Bandingkan jurnal bertanda ★ secara berdampingan (side-by-side)"
                } else {
                    "Tandai 2–4 jurnal dengan bintang ★ untuk mengaktifkan perbandingan"
                })
                .clicked()
            {
                action = SearchPageAction::OpenCompare;
            }

            ui.add_sized(
                [ui.available_width().clamp(110.0, 140.0), 26.0],
                egui::TextEdit::singleline(table_filter)
                    .hint_text(txt.filter_table_hint),
            );

            egui::ComboBox::from_id_salt("apc_filter_combo")
                .width(90.0)
                .selected_text(apc_filter.label())
                .show_ui(ui, |ui| {
                    ui.selectable_value(apc_filter, ApcFilter::All, ApcFilter::All.label());
                    ui.selectable_value(apc_filter, ApcFilter::Free, ApcFilter::Free.label());
                    ui.selectable_value(apc_filter, ApcFilter::Paid, ApcFilter::Paid.label());
                    ui.selectable_value(apc_filter, ApcFilter::Unknown, ApcFilter::Unknown.label());
                });

            egui::ComboBox::from_id_salt("sort_col_combo")
                .width(92.0)
                .selected_text(match *sort_col {
                    SortColumn::MatchScore => "Urut: Match",
                    SortColumn::Cost => "Urut: Biaya",
                    SortColumn::Sinta => "Urut: SINTA / Q",
                    SortColumn::Activity => "Urut: Keaktifan",
                    SortColumn::Title => "Urut: Nama",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(sort_col, SortColumn::MatchScore, "Match Score");
                    ui.selectable_value(sort_col, SortColumn::Cost, "Biaya (APC)");
                    ui.selectable_value(sort_col, SortColumn::Sinta, "Peringkat SINTA / Q1-Q4");
                    ui.selectable_value(sort_col, SortColumn::Activity, "Tahun Edisi Terakhir");
                    ui.selectable_value(sort_col, SortColumn::Title, "Nama Jurnal (A-Z)");
                });

            let dir_lbl = if *sort_desc { "Turun" } else { "Naik" };
            if secondary_button_h(ui, p, dir_lbl, 26.0).clicked() {
                *sort_desc = !*sort_desc;
            }

            // The enabled-state child `Ui` cannot wrap by itself, so wrap the row before it.
            const COPY_WA_BTN_W: f32 = 112.0;
            if ui.available_size_before_wrap().x < COPY_WA_BTN_W {
                ui.end_row();
            }
            if ui
                .add_enabled_ui(!filtered.is_empty(), |ui| {
                    btn_secondary_h(ui, p, VectorIcon::Copy, txt.copy_wa_btn, 26.0)
                })
                .inner
                .on_hover_text("Salin daftar jurnal tampil ke clipboard (format WhatsApp)")
                .clicked()
            {
                action = SearchPageAction::CopyWa(filtered.clone());
            }

            if btn_export_sheet_h(ui, p, VectorIcon::Table, "Excel", 26.0)
                .on_hover_text("Buka file Excel hasil pencarian terakhir")
                .clicked()
            {
                action = SearchPageAction::OpenExcel;
            }

            let density_btn_lbl = if app_state.compact_table {
                if is_en { "Rows: Compact" } else { "Baris: Padat" }
            } else {
                if is_en { "Rows: Spacious" } else { "Baris: Lega" }
            };
            if secondary_button_h(ui, p, density_btn_lbl, 26.0)
                .on_hover_text(if is_en {
                    "Change the row height. Compact shows more journals at once."
                } else {
                    "Ganti tinggi baris. Padat menampilkan lebih banyak jurnal sekaligus."
                })
                .clicked()
            {
                app_state.compact_table = !app_state.compact_table;
            }

            let has_active_filters = filters.only_open_submission
                || filters.only_free
                || filters.min_rp > 0
                || filters.max_rp < 1_500_000
                || filters.months.iter().any(|&m| !m)
                || filters.max_turnaround_weeks > 0
                || filters.target_deadline_month > 0;
            if has_active_filters
                && btn_danger_h(ui, p, VectorIcon::Refresh, "Reset", 26.0)
                    .on_hover_text("Kembalikan semua filter ke pengaturan default")
                    .clicked()
            {
                let saved_target = filters.target_count;
                let saved_usd = filters.usd_to_idr;
                let saved_currency = filters.display_currency;
                let saved_portals = (
                    filters.garuda,
                    filters.sinta_src,
                    filters.openalex,
                    filters.doaj,
                );
                *filters = FilterSettings::default();
                filters.target_count = saved_target;
                filters.usd_to_idr = saved_usd;
                filters.display_currency = saved_currency;
                filters.garuda = saved_portals.0;
                filters.sinta_src = saved_portals.1;
                filters.openalex = saved_portals.2;
                filters.doaj = saved_portals.3;
                sink.send(EngineEvent::Toast(
                    "Filter dikembalikan ke default.".to_string(),
                ));
            }
        });

        if filtered.is_empty() {
            ui.label(
                RichText::new(if is_en {
                    "No journal in these results fits the table filter."
                } else {
                    "Tidak ada jurnal di hasil ini yang cocok dengan saringan tabel."
                })
                .size(12.5)
                .color(p.muted),
            );
        }
        ui.add_space(if short { 2.0 } else { 12.0 });

        // The table ends at the bottom of the window, wherever the page is scrolled to.
        let used_h = ui.cursor().top() - content_top;
        let avail_h = (view_h - used_h - 62.0).clamp(300.0, 780.0);
        let table_w = (ui.available_width() - 16.0).max(460.0);
        let id = ui.make_persistent_id("search_tbl_last_len");
        let reset_tbl_scroll = ui.data_mut(|d| {
            let prev = d.get_temp::<usize>(id).unwrap_or(0);
            d.insert_temp(id, results.len());
            prev != results.len()
        });
        ui.scope(|ui| {
            ui.set_max_width(table_w);
            if short {
                ui.spacing_mut().item_spacing.y = 2.0;
            }
            ScrollArea::horizontal()
                .id_salt("results_h_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Below this width the Detail and Web buttons show their icon only, which
                    // leaves room for the journal name. The rank column must fit "S3 / Q2".
                    let compact = table_w < 960.0;
                    let (col_sinta, col_match, col_apc, col_activity, col_action) =
                        if table_w < 800.0 {
                            (84.0_f32, 56.0, 100.0, 160.0, 116.0) // very narrow
                        } else if compact {
                            (84.0_f32, 56.0, 104.0, 168.0, 116.0) // compact
                        } else {
                            (84.0_f32, 58.0, 138.0, 172.0, 200.0) // standard
                        };
                    let fixed_w = col_sinta + col_match + col_apc + col_activity + col_action;
                    let col0_w = (table_w - fixed_w - 52.0).max(if table_w < 800.0 { 120.0 } else { 150.0 });
                    let mut table = TableBuilder::new(ui)
                        .striped(true)
                        .resizable(false)
                        .min_scrolled_height(300.0)
                        .max_scroll_height(avail_h)
                        .cell_layout(Layout::left_to_right(Align::Center))
                        .column(Column::exact(col0_w).clip(true))
                        .column(Column::exact(col_sinta))
                        .column(Column::exact(col_match))
                        .column(Column::exact(col_apc))
                        .column(Column::exact(col_activity))
                        .column(Column::exact(col_action));
                    if reset_tbl_scroll {
                        table = table.scroll_to_row(0, Some(Align::TOP));
                    }

            table
                .header(28.0, |mut header| {
                    for (col_idx, title) in [
                        txt.col_journal,
                        txt.col_accred,
                        txt.col_match,
                        txt.col_apc,
                        txt.col_activity,
                        txt.col_action,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        header.col(|ui| {
                            Frame::new()
                                .inner_margin(Margin {
                                    left: if col_idx == 0 { 10 } else { 8 },
                                    right: 8,
                                    top: 3,
                                    bottom: 3,
                                })
                                .show(ui, |ui| {
                                    let resp = ui.label(
                                        RichText::new(title).size(11.5).strong().color(p.muted),
                                    );
                                    if title == txt.col_apc {
                                        resp.on_hover_text(if matches!(lang, AppLanguage::En) {
                                            "APC (Article Processing Charge): publishing fee after manuscript acceptance"
                                        } else {
                                            "APC (Article Processing Charge): biaya penerbitan artikel setelah naskah diterima"
                                        });
                                    }
                                });
                        });
                    }
                })
                .body(|body| {
                    let row_h = match (app_state.compact_table, short) {
                        (true, _) => 44.0,
                        (false, true) => 54.0,
                        (false, false) => 64.0,
                    };
                    body.rows(row_h, filtered.len(), |mut row| {
                        let real_idx = filtered[row.index()];
                        let item = &results[real_idx];

                        row.col(|ui| {
                            let inner_w = (col0_w - 18.0).max(120.0);
                            Frame::new()
                                .inner_margin(Margin {
                                    left: 10,
                                    right: 8,
                                    top: 4,
                                    bottom: 4,
                                })
                                .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width(inner_w);
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    let partial = item.is_partial_match();
                                    let link_resp = if item.cited_count == 0
                                        && item.risk_warning.is_none()
                                        && !partial
                                    {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&item.nama)
                                                    .size(13.0)
                                                    .strong()
                                                    .color(p.text),
                                            )
                                            .truncate()
                                            .sense(Sense::click()),
                                        )
                                    } else {
                                        let reserve = if item.cited_count > 0 { 82.0 } else { 0.0 }
                                            + if item.risk_warning.is_some() {
                                                68.0
                                            } else {
                                                0.0
                                            }
                                            + if partial { 104.0 } else { 0.0 };
                                        let title_w = (inner_w - reserve).max(90.0);
                                        ui.horizontal(|ui| {
                                            ui.set_max_width(inner_w);
                                            let resp = ui
                                                .vertical(|ui| {
                                                    ui.set_max_width(title_w);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&item.nama)
                                                                .size(13.0)
                                                                .strong()
                                                                .color(p.text),
                                                        )
                                                        .truncate()
                                                        .sense(Sense::click()),
                                                    )
                                                })
                                                .inner;
                                            if partial {
                                                pill_badge(
                                                    ui,
                                                    "Relevansi rendah",
                                                    p.warn,
                                                    p.control_bg,
                                                );
                                            }
                                            if item.cited_count > 0 {
                                                ui.scope(|ui| {
                                                    pill_badge(
                                                        ui,
                                                        &format!("Dikutip {}x", item.cited_count),
                                                        p.accent,
                                                        p.accent_soft,
                                                    );
                                                })
                                                .response
                                                .on_hover_text(format!(
                                                    "Jurnal ini dikutip {}x di Daftar Pustaka naskah Anda",
                                                    item.cited_count
                                                ));
                                            }
                                            if let Some(ref warn) = item.risk_warning {
                                                let w_resp = ui.add(
                                                    egui::Label::new(
                                                        RichText::new("⚠ Periksa")
                                                            .size(10.5)
                                                            .strong()
                                                            .color(p.bad),
                                                    )
                                                    .sense(Sense::hover()),
                                                );
                                                w_resp.on_hover_text(warn);
                                            }
                                            resp
                                        })
                                        .inner
                                    };
                                    if link_resp.clicked() {
                                        action = SearchPageAction::OpenDetail(real_idx);
                                    }
                                    // Context menu (right-click) pada baris jurnal
                                    link_resp.context_menu(|ui| {
                                        ui.set_min_width(200.0);
                                        if ui.button("🔍 Buka Detail & Persiapan").clicked() {
                                            action = SearchPageAction::OpenDetail(real_idx);
                                            ui.close();
                                        }
                                        let web_url = if item.url.starts_with("http") {
                                            item.url.clone()
                                        } else {
                                            item.garuda_url.clone()
                                        };
                                        if ui.button("🌐 Buka Website OJS").clicked() {
                                            open_url_with_feedback(&web_url, sink);
                                            ui.close();
                                        }
                                        if ui.button("📋 Salin Link OJS").clicked() {
                                            ui.ctx().copy_text(web_url.clone());
                                            ui.close();
                                        }
                                        ui.separator();
                                        let wa_text = format!(
                                            "*{}*\nPenerbit: {}\nSINTA: {}\nAPC: {}\n{}",
                                            item.nama,
                                            item.penerbit,
                                            if item.sinta.is_empty() { "-" } else { &item.sinta },
                                            item.apc_label,
                                            web_url,
                                        );
                                        if ui.button("💬 Salin Ringkasan WA").clicked() {
                                            ui.ctx().copy_text(wa_text);
                                            ui.close();
                                        }
                                        let starred = app_state.is_bookmarked(item);
                                        if ui
                                            .button(if starred {
                                                "☆ Hapus dari Shortlist ★"
                                            } else {
                                                "★ Tandai ke Shortlist"
                                            })
                                            .clicked()
                                        {
                                            app_state.toggle_bookmark(item);
                                            ui.close();
                                        }
                                    });
                                    let track_key =
                                        crate::cache::SubmissionTrack::canonical_key(
                                            &item.url,
                                            &item.nama,
                                        );
                                    let status_suffix = app_state
                                        .submission_tracks
                                        .get(&track_key)
                                        .filter(|t| {
                                            !t.status.trim().is_empty()
                                                && t.status != "Belum Dikirim"
                                        })
                                        .map(|t| format!(" • [{}]", t.status))
                                        .unwrap_or_default();
                                    let lang_suffix =
                                        if !item.article_languages.trim().is_empty() {
                                            format!(" • {}", item.article_languages)
                                        } else {
                                            String::new()
                                        };
                                    let is_visited = app_state.is_visited(item);
                                    let visited_prefix = if is_visited {
                                        if is_en { "[Visited] • " } else { "[Dilihat] • " }
                                    } else {
                                        ""
                                    };
                                    let base_sub = clean_publisher_subtitle(
                                        &item.nama,
                                        &item.penerbit,
                                        &item.email_short,
                                    );
                                    let sub_line = if base_sub.is_empty() {
                                        format!("{visited_prefix}{}{status_suffix}", item.sumber)
                                    } else {
                                        format!(
                                            "{visited_prefix}{base_sub}{lang_suffix}{status_suffix}"
                                        )
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(sub_line)
                                                .size(11.5)
                                                .color(p.muted),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                        });

                        row.col(|ui| {
                            table_cell(ui, |ui| {
                                if let Some(both) = item.sinta_and_quartile_text() {
                                    let q = item.quartile.as_deref().unwrap_or_default().trim();
                                    let (q_fg, q_bg) = quartile_pill_colors(p, q);
                                    pill_badge(ui, &both, q_fg, q_bg);
                                } else if let Some(q) = item
                                    .quartile
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                {
                                    let (q_fg, q_bg) = quartile_pill_colors(p, q);
                                    pill_badge(ui, &q.to_ascii_uppercase(), q_fg, q_bg);
                                } else if !item.sinta.is_empty() {
                                    pill_badge(
                                        ui,
                                        &format!("SINTA {}", item.sinta),
                                        p.accent,
                                        p.accent_soft,
                                    );
                                } else if item.is_international {
                                    pill_badge(ui, "Intl OA", p.good, p.good_soft);
                                } else {
                                    pill_badge(ui, "Garuda", p.accent, p.accent_soft);
                                }
                            });
                        });

                        row.col(|ui| {
                            table_cell(ui, |ui| {
                                if item.kesesuaian_naskah == crate::config::MATCH_NO_KEYWORDS_LABEL
                                {
                                    pill_badge_compact(ui, "-", p.muted, p.control_bg);
                                } else {
                                    let (fg, bg) = match_badge_colors(p, item.match_score);
                                    pill_badge_compact(
                                        ui,
                                        &format!("{:.0}%", item.match_score),
                                        fg,
                                        bg,
                                    );
                                }
                            });
                        });

                        row.col(|ui| {
                            table_cell(ui, |ui| {
                                let (fg, bg) = apc_badge_colors(p, &item.apc_category);
                                let (disp_text, hover_hint): (&str, Option<&str>) =
                                    if item.apc_label.contains("Proteksi Bot") {
                                        (
                                            "Proteksi Bot",
                                            Some(
                                                "Situs jurnal membatasi pengecekan otomatis. Klik tombol Web untuk cek langsung di browser.",
                                            ),
                                        )
                                    } else if item.apc_label.contains("Tidak dicantumkan") {
                                        (
                                            "Cek Web OJS",
                                            Some(
                                                "Nominal biaya tidak tertulis di halaman depan: periksa panduan penulis di web jurnal",
                                            ),
                                        )
                                    } else {
                                        (item.apc_label.as_str(), None)
                                    };
                                let badge_resp = ui
                                    .scope(|ui| {
                                        pill_badge(ui, disp_text, fg, bg);
                                    })
                                    .response;
                                if let Some(hint) = hover_hint {
                                    badge_resp.on_hover_text(hint);
                                }
                            });
                        });

                        row.col(|ui| {
                            table_cell(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    // A badge line is as high as its badges, so both lines fit in a compact row.
                                    ui.spacing_mut().interact_size.y = 18.0;
                                    let act_lbl = activity_badge_label(item);
                                    let (fg, bg) = activity_badge_colors(
                                        p,
                                        item.is_dormant,
                                        item.bot_protected,
                                        item.last_issue_year.is_some(),
                                        &item.activity_status,
                                    );
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        pill_badge(ui, &act_lbl, fg, bg);
                                        if !item.turnaround_label.trim().is_empty() {
                                            pill_badge(
                                                ui,
                                                &item.turnaround_label,
                                                p.accent,
                                                p.accent_soft,
                                            );
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if let Some(open) = item.submission_open {
                                            if open {
                                                pill_badge(ui, "Open Submit", p.good, p.good_soft);
                                            } else {
                                                pill_badge(ui, "Tutup", p.bad, p.bad_soft);
                                            }
                                        }
                                        if item.terbit_terdekat != "-" {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "Next: {}",
                                                        short_next_issue(&item.terbit_terdekat)
                                                    ))
                                                    .size(11.0)
                                                    .color(p.muted),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(format!(
                                                "Next: {}",
                                                item.terbit_terdekat
                                            ));
                                        }
                                    });
                                });
                            });
                        });

                        row.col(|ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        ui.spacing_mut().button_padding = Vec2::new(7.0, 4.0);
                                        let starred = app_state.is_bookmarked(item);
                                        let (star_txt, star_fg, star_fill, star_border) =
                                            if starred {
                                                ("★", p.warn, p.warn_soft, p.warn)
                                            } else {
                                                ("☆", p.muted, p.control_bg, p.line)
                                            };
                                        let star_btn = egui::Button::new(
                                            RichText::new(star_txt).size(13.5).color(star_fg),
                                        )
                                        .fill(star_fill)
                                        .stroke(Stroke::new(1.0, star_border))
                                        .corner_radius(CornerRadius::same(7))
                                        .min_size(Vec2::new(26.0, 26.0));
                                        if ui
                                            .add(star_btn)
                                            .on_hover_text(if starred {
                                                "Hapus dari shortlist pilihan"
                                            } else {
                                                "Simpan ke shortlist pilihan"
                                            })
                                            .clicked()
                                        {
                                            app_state.toggle_bookmark(item);
                                        }
                                        let (detail_txt, web_txt) =
                                            if compact { ("", "") } else { ("Detail", "Web") };
                                        let mut detail = btn_secondary_h(
                                            ui,
                                            p,
                                            VectorIcon::Document,
                                            detail_txt,
                                            26.0,
                                        );
                                        if compact {
                                            detail = detail.on_hover_text(if is_en {
                                                "Journal detail"
                                            } else {
                                                "Detail jurnal"
                                            });
                                        }
                                        if detail.clicked() {
                                            action = SearchPageAction::OpenDetail(real_idx);
                                        }
                                        let mut web = btn_secondary_h(
                                            ui,
                                            p,
                                            VectorIcon::External,
                                            web_txt,
                                            26.0,
                                        );
                                        if compact {
                                            web = web.on_hover_text(if is_en {
                                                "Open journal website"
                                            } else {
                                                "Buka website jurnal"
                                            });
                                        }
                                        if web.clicked() {
                                            let target = if item.url.starts_with("http") {
                                                &item.url
                                            } else {
                                                &item.garuda_url
                                            };
                                            open_url_with_feedback(target, sink);
                                        }
                                    });
                                });
                        });
                    });
                });
            });
        });
        ui.add_space(6.0);
        });
    }
            };

            if side_pad > 1.0 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(side_pad);
                    ui.vertical(|ui| {
                        ui.set_width(content_w);
                        ui.set_max_width(content_w);
                        render_workspace(ui);
                    });
                });
            } else {
                ui.scope(|ui| {
                    ui.set_width(content_w);
                    ui.set_max_width(content_w);
                    render_workspace(ui);
                });
            }
    });

    action
}

#[cfg(test)]
mod progress_unit_tests {
    use super::progress_unit;

    #[test]
    fn portal_phase_does_not_call_pages_journals() {
        assert_eq!(
            progress_unit("fase1_portal", "SINTA 'x' Hal. 13/42"),
            "halaman"
        );
        assert_eq!(
            progress_unit("fase1_portal", "DOAJ Diamond OA: 'x'..."),
            "langkah"
        );
        assert_eq!(
            progress_unit("fase1_portal", "Alamat situs jurnal 2/9"),
            "jurnal"
        );
        assert_eq!(progress_unit("fase2_deep", "Jurnal A"), "jurnal");
    }
}
