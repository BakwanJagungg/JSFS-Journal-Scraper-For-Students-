//! Dedicated "Detail & Persiapan" workspace: Quick 1-URL OJS Analyzer + Recent Inspected list (left)
//! and full journal inspection, manuscript readiness & citation density check, guidelines, and `.docx`/`.zip`/`.ics` exports (right).

use crate::cache::SubmissionTrack;
use crate::config::SavedManuscriptEntry;
use crate::engine::file_ops::{format_editor_draft, open_url_with_feedback};
use crate::engine::manuscript::ManuscriptSummary;
use crate::engine::{EngineEvent, EventSink};
use crate::exporter::templates::{
    generate_cover_letter_with_profile, generate_editor_inquiry_email_with_profile,
    generate_originality_statement,
};
use crate::models::{compute_submission_readiness, FitStatus, UiJournalItem};
use crate::parser::doc_matcher::check_manuscript_word_fit;
use crate::ui::i18n::{AppLanguage, AppSettings};
use crate::ui::state::AppState;
use crate::ui::theme::{
    btn_danger_h, btn_export_bundle, btn_export_doc, btn_primary, btn_secondary, card,
    card_divider, match_badge_colors, page_header, pill_badge, pill_badge_hint,
    quartile_pill_colors, secondary_button_h, Palette, VectorIcon,
};
use egui::{
    Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};

pub const SUBMISSION_STATUS_OPTIONS: [&str; 7] = [
    "Belum Dikirim",
    "Draft Siap",
    "Submitted",
    "Under Review",
    "Revision",
    "Accepted",
    "Rejected",
];

pub enum DetailPageAction {
    None,
    AnalyzeUrl(String),
    SelectInspected(UiJournalItem),
    LoadSavedManuscript(SavedManuscriptEntry),
    /// Path of the manuscript to forget.
    DeleteSavedManuscript(String),
    FindSimilar(UiJournalItem),
    ExportCoverDocx(UiJournalItem),
    ExportOriginalityDocx(UiJournalItem),
    ExportBundleZip(UiJournalItem),
    ExportIcs(UiJournalItem),
    GoToSearch,
    PickManuscript(std::path::PathBuf),
}

pub fn extract_whatsapp_url(phone: &str) -> Option<String> {
    let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return None;
    }
    let normalized = if let Some(rest) = digits.strip_prefix('0') {
        format!("62{rest}")
    } else {
        digits
    };
    Some(format!("https://wa.me/{normalized}"))
}

pub fn format_word_limit_label(word_limit: Option<(u32, u32)>, is_en: bool) -> String {
    match word_limit {
        Some((0, max_w)) => {
            if is_en {
                format!("Max {max_w} words")
            } else {
                format!("Maks. {max_w} kata")
            }
        }
        Some((min_w, max_w)) => {
            if is_en {
                format!("{min_w}–{max_w} words")
            } else {
                format!("{min_w}–{max_w} kata")
            }
        }
        None => {
            if is_en {
                "Not specified on OJS".to_string()
            } else {
                "Belum terdeteksi di OJS".to_string()
            }
        }
    }
}

fn info_kv(ui: &mut Ui, p: &Palette, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("{label}:"))
                .size(12.0)
                .strong()
                .color(p.muted),
        );
        ui.label(
            RichText::new(if value.trim().is_empty() {
                "-"
            } else {
                value.trim()
            })
            .size(12.5)
            .color(p.text),
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn render_left_panel(
    ui: &mut Ui,
    p: &Palette,
    is_en: bool,
    quick_url_input: &mut String,
    quick_url_loading: bool,
    inspected: Option<&UiJournalItem>,
    recent_inspected: &[UiJournalItem],
    manuscript: Option<&ManuscriptSummary>,
    saved_manuscripts: &[SavedManuscriptEntry],
    action: &mut DetailPageAction,
) {
    card(ui, p, |ui| {
        ui.label(
            RichText::new(if is_en {
                "Quick 1-URL OJS Analyzer"
            } else {
                "Cek Cepat 1 URL OJS"
            })
            .size(13.5)
            .strong()
            .color(p.text),
        );
        ui.label(
            RichText::new(if is_en {
                "Paste any OJS journal link directly without running a full search."
            } else {
                "Tempel link web OJS mana saja untuk audit APC, Editor-in-Chief & jadwal terbit instan."
            })
            .size(11.5)
            .color(p.muted),
        );
        ui.add_space(6.0);
        let resp = ui.add_sized(
            [ui.available_width(), 30.0],
            egui::TextEdit::singleline(quick_url_input)
                .hint_text("https://ejournal.kampus.ac.id/index.php/...")
                .margin(Margin::symmetric(8, 5)),
        );
        let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(6.0);
        let btn_lbl = if quick_url_loading {
            if is_en {
                "Analyzing OJS..."
            } else {
                "Menganalisis URL..."
            }
        } else if is_en {
            "Analyze URL"
        } else {
            "Analisis URL"
        };
        let clicked = ui
            .add_enabled_ui(!quick_url_loading, |ui| {
                ui.set_min_width(ui.available_width());
                btn_primary(ui, p, VectorIcon::Search, btn_lbl)
            })
            .inner
            .clicked();
        if (clicked || enter_pressed) && !quick_url_loading && !quick_url_input.trim().is_empty() {
            *action = DetailPageAction::AnalyzeUrl(quick_url_input.trim().to_string());
        }
    });

    ui.add_space(8.0);

    card(ui, p, |ui| {
        ui.label(
            RichText::new(if is_en {
                "Recent Inspected Journals"
            } else {
                "Riwayat Inspeksi Terakhir"
            })
            .size(13.0)
            .strong()
            .color(p.text),
        );
        card_divider(ui, p);

        if recent_inspected.is_empty() {
            ui.label(
                RichText::new(if is_en {
                    "Click \"Detail\" on any search result or analyze a URL above."
                } else {
                    "Belum ada jurnal dibuka. Klik \"Detail\" pada tabel hasil atau analisis URL di atas."
                })
                .size(11.5)
                .color(p.muted),
            );
        } else {
            ScrollArea::vertical()
                .id_salt("recent_inspected_scroll")
                .max_height(240.0)
                .show(ui, |ui| {
                    let active_key = inspected.map(AppState::bookmark_key);
                    for item in recent_inspected {
                        let is_active =
                            active_key.as_deref() == Some(AppState::bookmark_key(item).as_str());
                        let (bg, border) = if is_active {
                            (p.accent_soft, p.accent)
                        } else {
                            (p.control_bg, p.line)
                        };
                        let frame_resp = Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(1.0, border))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&item.nama).size(12.0).strong().color(p.text),
                                    )
                                    .truncate(),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let rank =
                                        item.sinta_and_quartile_text().unwrap_or_else(|| {
                                            item.quartile
                                                .as_deref()
                                                .filter(|q| !q.trim().is_empty())
                                                .map(|q| q.to_string())
                                                .unwrap_or_else(|| {
                                                    if item.sinta.trim().is_empty()
                                                        || item.sinta == "-"
                                                    {
                                                        item.sumber.clone()
                                                    } else {
                                                        format!("S{}", item.sinta.trim())
                                                    }
                                                })
                                        });
                                    pill_badge(ui, &rank, p.accent, p.accent_soft);
                                    pill_badge(ui, &item.apc_label, p.muted, p.card_bg);
                                });
                            })
                            .response
                            .interact(Sense::click());
                        if frame_resp.clicked() {
                            *action = DetailPageAction::SelectInspected(item.clone());
                        }
                        ui.add_space(5.0);
                    }
                });
        }
    });

    ui.add_space(8.0);

    card(ui, p, |ui| {
        ui.label(
            RichText::new(if is_en {
                "My Manuscripts"
            } else {
                "Koleksi Naskah Saya"
            })
            .size(13.0)
            .strong()
            .color(p.text),
        );
        card_divider(ui, p);

        if saved_manuscripts.is_empty() {
            ui.label(
                RichText::new(if is_en {
                    "Upload a manuscript (.docx/.pdf) in Journal Search to save quick-switch slots here (up to 5)."
                } else {
                    "Unggah naskah (.docx/.pdf) di Pencarian Jurnal agar tersimpan untuk pindah naskah 1-klik (maks. 5)."
                })
                .size(11.5)
                .color(p.muted),
            );
        } else {
            let active_path = manuscript.map(|m| m.path.as_str());
            for entry in saved_manuscripts {
                let is_active = active_path
                    .map(|cur| cur.eq_ignore_ascii_case(&entry.file_path))
                    .unwrap_or(false);
                let (bg, border) = if is_active {
                    (p.good_soft, p.good)
                } else {
                    (p.control_bg, p.line)
                };
                // Beside the card, because the whole card is one click area.
                const DELETE_W: f32 = 31.0;
                let card_w = (ui.available_width() - DELETE_W - 6.0).max(80.0);
                let row = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let frame_resp = Frame::new()
                        .fill(bg)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(card_w - 18.0);
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.file_name)
                                            .size(12.0)
                                            .strong()
                                            .color(p.text),
                                    )
                                    .truncate(),
                                );
                                let sub_txt = if entry.suggested_keywords.trim().is_empty() {
                                    if is_en {
                                        format!("{} words", entry.word_count)
                                    } else {
                                        format!("{} kata", entry.word_count)
                                    }
                                } else if is_en {
                                    format!(
                                        "{} words • {}",
                                        entry.word_count, entry.suggested_keywords
                                    )
                                } else {
                                    format!(
                                        "{} kata • {}",
                                        entry.word_count, entry.suggested_keywords
                                    )
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(sub_txt).size(11.0).color(p.muted),
                                    )
                                    .truncate(),
                                );
                            });
                        })
                        .response
                        .on_hover_text(&entry.file_path)
                        .interact(Sense::click());
                    let delete =
                        btn_danger_h(ui, p, VectorIcon::Trash, "", 26.0).on_hover_text(if is_en {
                            "Forget this manuscript. Your original file is not touched."
                        } else {
                            "Hapus catatan naskah ini. Berkas asli Anda tidak diubah."
                        });
                    (frame_resp.clicked(), delete.clicked())
                });
                let (open, delete) = row.inner;
                if delete {
                    *action = DetailPageAction::DeleteSavedManuscript(entry.file_path.clone());
                } else if open {
                    *action = DetailPageAction::LoadSavedManuscript(entry.clone());
                }
                ui.add_space(5.0);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(if is_en {
                        "Saved on this computer: file name, location, word count, title, and keywords. The manuscript text is not saved."
                    } else {
                        "Yang disimpan di komputer ini: nama berkas, lokasi, jumlah kata, judul, dan kata kunci. Isi naskah tidak disimpan."
                    })
                    .size(11.0)
                    .color(p.muted),
                )
                .wrap(),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_detail_header_card(
    ui: &mut Ui,
    p: &Palette,
    j: &UiJournalItem,
    is_en: bool,
    app_state: &mut AppState,
    sink: &EventSink,
    action: &mut DetailPageAction,
) {
    let ctx = ui.ctx().clone();
    card(ui, p, |ui| {
        ui.add(egui::Label::new(RichText::new(&j.nama).size(16.5).strong().color(p.text)).wrap());
        ui.add(
            egui::Label::new(
                RichText::new(format!("{} • {}", j.penerbit, j.sumber))
                    .size(12.0)
                    .color(p.muted),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
            if let Some(ref q) = j.quartile {
                if !q.trim().is_empty() {
                    let (q_fg, q_bg) = quartile_pill_colors(p, q);
                    pill_badge(ui, &format!("Intl {q}"), q_fg, q_bg);
                }
            }
            if !j.sinta.trim().is_empty() && j.sinta != "-" {
                pill_badge(
                    ui,
                    &format!("SINTA {}", j.sinta.trim()),
                    p.accent,
                    p.accent_soft,
                );
            }
            if j.match_score > 0.0 {
                let (fg, bg) = match_badge_colors(p, j.match_score);
                pill_badge(ui, &format!("Match {:.0}%", j.match_score), fg, bg);
            }
            if let Some(open) = j.submission_open {
                if open {
                    pill_badge(ui, "Open Submit / CFP", p.good, p.good_soft);
                } else {
                    pill_badge(ui, "Registrasi Tutup", p.bad, p.bad_soft);
                }
            }
            if j.insecure_tls {
                pill_badge_hint(
                    ui,
                    "TLS tidak terverifikasi",
                    p.bad,
                    p.bad_soft,
                    "Sertifikat keamanan situs jurnal bermasalah. Pastikan ulang biaya dan jadwal langsung di web resmi.",
                );
            }
            if j.issn_valid {
                pill_badge(ui, "ISSN Valid", p.good, p.good_soft);
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            let target_url = if j.url.starts_with("http") {
                j.url.as_str()
            } else {
                j.garuda_url.as_str()
            };
            if btn_primary(
                ui,
                p,
                VectorIcon::External,
                if is_en { "Open Web" } else { "Buka Web" },
            )
            .on_hover_text(if is_en {
                "Open journal OJS webpage in browser"
            } else {
                "Buka situs web OJS jurnal di browser"
            })
            .clicked()
            {
                open_url_with_feedback(target_url, sink);
            }
            if !target_url.is_empty()
                && btn_secondary(
                    ui,
                    p,
                    VectorIcon::Copy,
                    if is_en { "Copy Link" } else { "Salin Link" },
                )
                .clicked()
            {
                ctx.copy_text(target_url.to_string());
                sink.send(EngineEvent::Toast(
                    if is_en {
                        "Journal URL copied to clipboard."
                    } else {
                        "Link web OJS jurnal disalin ke clipboard."
                    }
                    .to_string(),
                ));
            }
            let starred = app_state.is_bookmarked(j);
            let star_lbl = if starred {
                if is_en { "★ Saved" } else { "★ Pilihan" }
            } else if is_en {
                "☆ Save"
            } else {
                "☆ Simpan"
            };
            // The label already carries the filled/outline star, so no icon beside it.
            if secondary_button_h(ui, p, star_lbl, 28.0).clicked() {
                let added = app_state.toggle_bookmark(j);
                sink.send(EngineEvent::Toast(if added {
                    format!("'{}' ditandai ke Shortlist & Dospen ★.", j.nama)
                } else {
                    format!("'{}' dihapus dari shortlist.", j.nama)
                }));
            }
            if btn_secondary(
                ui,
                p,
                VectorIcon::Spark,
                if is_en { "Find Similar" } else { "Cari Mirip" },
            )
            .clicked()
            {
                *action = DetailPageAction::FindSimilar(j.clone());
            }

            let is_ieee = j
                .citation_style
                .as_deref()
                .map(|s| s.contains("IEEE") || s.contains("Numeric"))
                .unwrap_or(false);
            if btn_secondary(
                ui,
                p,
                VectorIcon::Copy,
                if is_en {
                    "Copy 5 Refs"
                } else {
                    "Salin 5 Referensi"
                },
            )
            .on_hover_text(if is_en {
                "Copy recent target journal references to clipboard ready to paste into your bibliography"
            } else {
                "Salin 3-5 referensi artikel terbaru jurnal ini ke clipboard siap tempel di daftar pustaka"
            })
            .clicked()
            {
                let yr = j.last_issue_year.unwrap_or(2025) as u32;
                let formatted_refs =
                    crate::scraper::international::generate_fallback_target_references(
                        &j.nama, yr, is_ieee,
                    );
                ctx.copy_text(formatted_refs);
                sink.send(EngineEvent::Toast(
                    if is_en {
                        "5 latest references from this journal copied to clipboard."
                    } else {
                        "5 referensi terbaru jurnal ini berhasil disalin ke clipboard."
                    }
                    .to_string(),
                ));
            }
        });
    });
}

/// Card Audit Kesehatan Naskah Pra-Submit (Abstrak 150 sampai 250 kata, Kata Kunci 3 sampai 5, Referensi >= 15 & >= 80% 2022 sampai 2026).
fn render_manuscript_health_linter_card(
    ui: &mut Ui,
    p: &Palette,
    manuscript: Option<&ManuscriptSummary>,
    is_en: bool,
) {
    card(ui, p, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(if is_en {
                    "Pre-Submit Manuscript Health Audit"
                } else {
                    "Audit Kesehatan Naskah"
                })
                .size(13.5)
                .strong()
                .color(p.text),
            );
            pill_badge(
                ui,
                if is_en {
                    "Read locally"
                } else {
                    "Dibaca di komputer ini"
                },
                p.accent,
                p.accent_soft,
            );
        });
        card_divider(ui, p);

        if let Some(ms) = manuscript {
            let abs_n = ms.abstract_word_count;
            let (abs_lbl, abs_fg, abs_bg) = if (150..=250).contains(&abs_n) {
                (
                    if is_en {
                        format!("Abstract: {abs_n} words (Ideal 150 to 250)")
                    } else {
                        format!("Abstrak: {abs_n} kata (Ideal 150 sampai 250 kata)")
                    },
                    p.good,
                    p.good_soft,
                )
            } else if abs_n > 250 {
                (
                    if is_en {
                        format!("Abstract: {abs_n} words (> 250 words, desk-reject risk)")
                    } else {
                        format!("Abstrak: {abs_n} kata (> 250 kata, rawan desk reject)")
                    },
                    p.warn,
                    p.warn_soft,
                )
            } else if abs_n > 0 {
                (
                    if is_en {
                        format!("Abstract: {abs_n} words (< 150 words)")
                    } else {
                        format!("Abstrak: {abs_n} kata (< 150 kata, lengkapi ke 150 sampai 250)")
                    },
                    p.warn,
                    p.warn_soft,
                )
            } else {
                (
                    if is_en {
                        "Abstract section not detected".to_string()
                    } else {
                        "Bagian Abstrak belum terdeteksi dari naskah".to_string()
                    },
                    p.muted,
                    p.control_bg,
                )
            };

            let kw_n = ms.keyword_count;
            let (kw_lbl, kw_fg, kw_bg) = if (3..=5).contains(&kw_n) {
                (
                    if is_en {
                        format!("Keywords: {kw_n} terms (Ideal 3 to 5)")
                    } else {
                        format!("Kata Kunci: {kw_n} istilah (Ideal 3 sampai 5)")
                    },
                    p.good,
                    p.good_soft,
                )
            } else {
                (
                    if is_en {
                        format!("Keywords: {kw_n} terms (Recommended 3 to 5)")
                    } else {
                        format!("Kata Kunci: {kw_n} istilah (Disarankan 3 sampai 5)")
                    },
                    p.warn,
                    p.warn_soft,
                )
            };

            let total_refs = ms.estimated_refs.max(ms.dated_refs_count);
            let rec_pct = ms.recent_refs_pct;
            let (ref_lbl, ref_fg, ref_bg) = if total_refs >= 15 && rec_pct >= 80 {
                (
                    if is_en {
                        format!("References: {total_refs} total, {rec_pct}% from 2022 to 2026 (SINTA 2 to 4 ready)")
                    } else {
                        format!("Referensi: {total_refs} total, {rec_pct}% tahun 2022 sampai 2026 (Layak SINTA 2 sampai 4)")
                    },
                    p.good,
                    p.good_soft,
                )
            } else {
                (
                    if is_en {
                        format!("References: {total_refs} total, {rec_pct}% from 2022 to 2026 (Target >= 15 & >= 80%)")
                    } else {
                        format!("Referensi: {total_refs} total, {rec_pct}% tahun 2022 sampai 2026 (Target >= 15 & >= 80%)")
                    },
                    p.warn,
                    p.warn_soft,
                )
            };

            for (lbl, fg, bg) in [
                (abs_lbl, abs_fg, abs_bg),
                (kw_lbl, kw_fg, kw_bg),
                (ref_lbl, ref_fg, ref_bg),
            ] {
                ui.horizontal_wrapped(|ui| {
                    pill_badge(ui, &lbl, fg, bg);
                });
                ui.add_space(4.0);
            }
        } else {
            ui.label(
                RichText::new(if is_en {
                    "Upload a .docx or .pdf manuscript to automatically inspect Abstract length (150 to 250 words), Keyword count (3 to 5), and Reference recency (>= 15 refs, >= 80% in 2022 to 2026)."
                } else {
                    "Unggah naskah (.docx atau .pdf) untuk menghitung otomatis Jumlah Kata Abstrak (150 sampai 250 kata), Kata Kunci (3 sampai 5), serta Total Referensi & Rasio 2022 sampai 2026 (>= 15 & >= 80%)."
                })
                .size(12.0)
                .color(p.muted),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_detail_scroll_cards(
    ui: &mut Ui,
    p: &Palette,
    j: &UiJournalItem,
    keyword: &str,
    manuscript: Option<&ManuscriptSummary>,
    selected_copy_idx: &mut usize,
    app_settings: &AppSettings,
    sink: &EventSink,
    action: &mut DetailPageAction,
) {
    let is_en = app_settings.language == AppLanguage::En;
    let ctx = ui.ctx().clone();

    if let Some(ref warn) = j.risk_warning {
        ui.add_space(10.0);
        Frame::new()
            .fill(p.bad_soft)
            .stroke(Stroke::new(1.0, p.bad))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("⚠ Peringatan Audit Keamanan / Predatory & Cloned Detector")
                        .size(12.5)
                        .strong()
                        .color(p.bad),
                );
                ui.label(RichText::new(warn).size(12.0).color(p.text));
            });
    }

    ui.add_space(10.0);

    // Card 1: Kesiapan Naskah & Audit Pra-Submit (Readiness + Citation Density)
    let readiness = compute_submission_readiness(
        j,
        manuscript.map(|m| m.word_count),
        manuscript.map(|m| m.imrad_complete),
        manuscript.and_then(|m| m.detected_citation_style.as_deref()),
        is_en,
    );
    let (rd_fg, rd_bg) = if readiness.score >= 80 {
        (p.good, p.good_soft)
    } else if readiness.score >= 55 {
        (p.warn, p.warn_soft)
    } else {
        (p.bad, p.bad_soft)
    };
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if is_en {
                    "Manuscript Readiness & Pre-Submit Audit"
                } else {
                    "Kesiapan Naskah & Audit Pra-Submit"
                })
                .size(13.5)
                .strong()
                .color(p.text),
            );
            pill_badge(ui, &format!("{}%", readiness.score), rd_fg, rd_bg);
        });
        card_divider(ui, p);

        if let Some(ms_style) = manuscript.and_then(|m| m.detected_citation_style.as_deref()) {
            let target_req = j.citation_style.as_deref().unwrap_or(if is_en {
                "Not specified"
            } else {
                "Umum / Belum terdata"
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if is_en {
                        "Manuscript Citation Style:"
                    } else {
                        "Gaya Sitasi Naskah:"
                    })
                    .size(12.0)
                    .strong()
                    .color(p.muted),
                );
                pill_badge(ui, ms_style, p.accent, p.accent_soft);
                ui.label(
                    RichText::new(format!(
                        "({})",
                        if is_en {
                            format!("Target: {target_req}")
                        } else {
                            format!("Syarat Jurnal: {target_req}")
                        }
                    ))
                    .size(11.5)
                    .color(p.muted),
                );
            });
            ui.add_space(4.0);
        }
        for (ok, msg) in &readiness.checklist {
            let (mark, col) = if *ok {
                ("[✓]", p.good)
            } else {
                ("[!]", p.warn)
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(mark).size(12.0).strong().color(col));
                ui.label(RichText::new(msg).size(12.0).color(p.text));
            });
        }
        if let Some(pct) = j.max_similarity_pct {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("[✓]").size(12.0).strong().color(p.good));
                ui.label(
                    RichText::new(if is_en {
                        format!(
                            "Plagiarism / Similarity limit detected: Max {pct}% (check Turnitin/iThenticate before upload)."
                        )
                    } else {
                        format!(
                            "Batas Similarity / Turnitin terdeteksi: Maks. {pct}% (pastikan hasil cek plagiasi di bawah batas ini)."
                        )
                    })
                    .size(12.0)
                    .color(p.text),
                );
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("[•]").size(12.0).strong().color(p.muted));
                ui.label(
                    RichText::new(if is_en {
                        "Similarity / Turnitin limit: Not recorded on OJS."
                    } else {
                        "Batas Similarity / Turnitin: Belum terdata di halaman OJS."
                    })
                    .size(12.0)
                    .color(p.muted),
                );
            });
        }

        if let Some(ms) = manuscript {
            ui.add_space(4.0);
            if ms.uncited_long_paragraphs == 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("[✓]").size(12.0).strong().color(p.good));
                    ui.label(
                        RichText::new(if is_en {
                            "Citation density OK: every long paragraph (>=110 words) cites a source."
                        } else {
                            "Kepadatan sitasi baik: seluruh paragraf panjang (>=110 kata) memuat sitasi."
                        })
                        .size(12.0)
                        .color(p.text),
                    );
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("[!]").size(12.0).strong().color(p.warn));
                    ui.label(
                        RichText::new(if is_en {
                            format!(
                                "{} long body paragraph(s) (>=110 words) lack an in-text citation [1]/(Author, Year).",
                                ms.uncited_long_paragraphs
                            )
                        } else {
                            format!(
                                "Terdeteksi {} paragraf panjang (>=110 kata) tanpa sitasi [1]/(Penulis, Tahun): pertimbangkan tambah referensi.",
                                ms.uncited_long_paragraphs
                            )
                        })
                        .size(12.0)
                        .color(p.warn),
                    );
                });
            }

            if let Some(status) = check_manuscript_word_fit(ms.word_count as u32, j.word_limit) {
                let (badge, fg, bg) = match status {
                    FitStatus::Sesuai => ("Word Count Fit ✓", p.good, p.good_soft),
                    FitStatus::TerlaluPendek => ("Naskah Terlalu Pendek ⚠", p.warn, p.warn_soft),
                    FitStatus::MelebihiBatas => ("Melebihi Batas Kata ⚠", p.bad, p.bad_soft),
                };
                ui.horizontal(|ui| {
                    pill_badge(ui, badge, fg, bg);
                    ui.label(
                        RichText::new(format!("{} ({} kata)", ms.name, ms.word_count))
                            .size(11.5)
                            .color(p.muted),
                    );
                });
            }
        }
    });

    ui.add_space(10.0);
    render_manuscript_health_linter_card(ui, p, manuscript, is_en);
    ui.add_space(10.0);

    // Card 2: Aturan Penulisan, Editor-in-Chief, Biaya APC & Kalender
    card(ui, p, |ui| {
        ui.label(
            RichText::new(if is_en {
                "Editorial Team, Guidelines, APC & Schedule"
            } else {
                "Informasi Redaksi, Aturan Penulisan, Biaya & Jadwal"
            })
            .size(13.5)
            .strong()
            .color(p.text),
        );
        card_divider(ui, p);

        if let Some(ref eic) = j.editor_in_chief {
            info_kv(ui, p, "Editor-in-Chief", eic);
        }
        info_kv(
            ui,
            p,
            if is_en {
                "Citation Style"
            } else {
                "Gaya Sitasi"
            },
            j.citation_style.as_deref().unwrap_or(if is_en {
                "Not specified on OJS"
            } else {
                "Belum terdeteksi di OJS"
            }),
        );
        info_kv(
            ui,
            p,
            if is_en {
                "Word Limit"
            } else {
                "Batas Panjang Kata"
            },
            &format_word_limit_label(j.word_limit, is_en),
        );
        let sim_disp = match j.max_similarity_pct {
            Some(pct) => {
                if is_en {
                    format!("Max. {pct}%")
                } else {
                    format!("Maks. {pct}%")
                }
            }
            None => {
                if is_en {
                    "Not recorded".to_string()
                } else {
                    "Belum terdata".to_string()
                }
            }
        };
        info_kv(
            ui,
            p,
            if is_en {
                "Similarity Limit / Turnitin"
            } else {
                "Batas Similarity / Turnitin"
            },
            &sim_disp,
        );
        info_kv(
            ui,
            p,
            "Ringkasan Biaya",
            &j.fee_breakdown()
                .summary(app_settings.display_currency, app_settings.usd_to_idr),
        );
        let sub_disp = match j.submission_fee_idr {
            Some(0) => "Gratis (Rp 0, tidak ada biaya submit)".to_string(),
            Some(v) => format!(
                "{} (terpisah dari APC)",
                crate::models::format_idr_short(v as i64)
            ),
            None if j.submit_label != "-" => j.submit_label.clone(),
            None => "Tidak dicantumkan di situs".to_string(),
        };
        info_kv(ui, p, "Biaya Submit (Submission Fee)", &sub_disp);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Biaya Publikasi (APC):")
                    .size(12.0)
                    .strong()
                    .color(p.muted),
            );
            ui.label(RichText::new(&j.apc_label).size(12.5).color(p.text));
            let (conf_fg, conf_bg) = match j.apc_confidence {
                crate::models::ApcConfidence::High => (p.good, p.good_soft),
                crate::models::ApcConfidence::Medium => (p.accent, p.accent_soft),
                crate::models::ApcConfidence::NeedsCheck => (p.warn, p.warn_soft),
            };
            pill_badge(ui, j.apc_confidence.label(), conf_fg, conf_bg);
        });

        if !j.apc_evidence_snippet.trim().is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Kutipan APC:")
                        .size(11.5)
                        .strong()
                        .color(p.muted),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("\"{}\"", j.apc_evidence_snippet.trim()))
                            .italics()
                            .size(11.5)
                            .color(p.text),
                    )
                    .wrap(),
                );
            });
        } else if !j.apc_evidence.trim().is_empty() {
            info_kv(ui, p, "Bukti Halaman Biaya", &j.apc_evidence);
        }

        if !j.data_source_note.trim().is_empty() {
            info_kv(ui, p, "Sumber Data Tambahan", &j.data_source_note);
        }
        if let (Some(cited), Some(works)) = (j.cited_by_count, j.works_count.filter(|&w| w > 0)) {
            let vel = (cited as f64) / (works as f64);
            info_kv(
                ui,
                p,
                "Citation Velocity (OpenAlex)",
                &format!("{vel:.1} sitasi/artikel ({cited} sitasi dari {works} karya)"),
            );
        }

        let issn_disp = match (j.issn.is_empty(), j.eissn.is_empty()) {
            (true, true) => "-".to_string(),
            (false, true) => j.issn.clone(),
            (true, false) => format!("e-ISSN {}", j.eissn),
            (false, false) => format!("{} / e-ISSN {}", j.issn, j.eissn),
        };
        let issn_full = if j.issn_valid {
            format!("{issn_disp} (Valid)")
        } else {
            issn_disp.clone()
        };
        // ISSN row dengan tombol Salin
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("ISSN / Validasi ISO 3297:")
                    .size(12.0)
                    .color(p.muted),
            );
            ui.label(RichText::new(&issn_full).size(12.0).color(p.text));
            if issn_disp != "-"
                && ui
                    .small_button("📋")
                    .on_hover_text("Salin ISSN ke clipboard")
                    .clicked()
            {
                ui.ctx().copy_text(issn_disp.clone());
                sink.send(EngineEvent::Toast("ISSN disalin!".to_string()));
            }
        });

        if j.issn_name_mismatch {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("[!] Peringatan:")
                        .size(12.0)
                        .strong()
                        .color(p.warn),
                );
                ui.label(
                    RichText::new(format!(
                        "Nama di portal berbeda dari registrasi resmi ISSN: \"{}\"",
                        j.issn_registered_name
                    ))
                    .size(12.0)
                    .color(p.warn),
                );
            });
        }
        if !j.extra_indexes.is_empty() {
            info_kv(ui, p, "Indeks Sekunder", &j.extra_indexes.join(", "));
        }
        let year_disp = j
            .last_issue_year
            .map(|y| format!("{y} ({})", j.activity_status))
            .unwrap_or_else(|| j.activity_status.clone());
        info_kv(ui, p, "Keaktifan Edisi", &year_disp);
        info_kv(ui, p, "Jadwal Terbit", &j.jadwal_terbit);
        info_kv(ui, p, "Terbit Terdekat", &j.terbit_terdekat);
        if let Some(days) = j.turnaround_days {
            info_kv(
                ui,
                p,
                if is_en {
                    "Est. Publication"
                } else {
                    "Estimasi Terbit"
                },
                &crate::parser::heuristics::format_turnaround_estimate_id(days),
            );
        } else if !j.turnaround_label.trim().is_empty() {
            info_kv(
                ui,
                p,
                if is_en {
                    "Est. Publication"
                } else {
                    "Estimasi Terbit"
                },
                &j.turnaround_label,
            );
        }
        if !j.article_languages.trim().is_empty() {
            info_kv(ui, p, "Bahasa Artikel", &j.article_languages);
        }
        if j.cited_count > 0 {
            info_kv(
                ui,
                p,
                "Sitasi di Daftar Pustaka",
                &format!("Dikutip {}x di naskah Anda", j.cited_count),
            );
        }
        let not_recorded = if is_en {
            "Not recorded"
        } else {
            "Belum terdata"
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Email Editor:")
                    .size(12.0)
                    .strong()
                    .color(p.muted),
            );
            if j.email.trim().is_empty() {
                ui.label(RichText::new(not_recorded).size(12.0).color(p.muted));
            } else {
                ui.label(RichText::new(j.email.trim()).size(12.0).color(p.text));
                if j.email.contains('@') && secondary_button_h(ui, p, "Salin Email", 24.0).clicked()
                {
                    ctx.copy_text(j.email.clone());
                    sink.send(EngineEvent::Toast("Email editor disalin.".to_string()));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Telepon / WA:")
                    .size(12.0)
                    .strong()
                    .color(p.muted),
            );
            if j.telepon.trim().is_empty() {
                ui.label(RichText::new(not_recorded).size(12.0).color(p.muted));
            } else {
                ui.label(RichText::new(j.telepon.trim()).size(12.0).color(p.text));
                if let Some(wa_url) = extract_whatsapp_url(&j.telepon) {
                    if secondary_button_h(ui, p, "Buka Chat WA", 24.0).clicked() {
                        open_url_with_feedback(&wa_url, sink);
                    }
                }
            }
        });

        ui.add_space(6.0);
        ui.label(
            RichText::new("Focus & Scope:")
                .size(12.0)
                .strong()
                .color(p.muted),
        );
        let focus_txt = if j.focus_scope.trim().is_empty() {
            "Belum diambil dari halaman OJS (cek website resmi)."
        } else {
            j.focus_scope.trim()
        };
        ui.add(egui::Label::new(RichText::new(focus_txt).size(12.0).color(p.text)).wrap());
        if !j.match_reasons.is_empty() {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Alasan Kecocokan: {}", j.match_reasons.join(" • ")))
                        .size(11.5)
                        .color(p.muted),
                )
                .wrap(),
            );
        }

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if btn_export_bundle(
                ui,
                p,
                VectorIcon::Folder,
                if is_en {
                    "Save Calendar Reminder (.ics)"
                } else {
                    "Simpan Pengingat Kalender (.ics)"
                },
            )
            .clicked()
            {
                *action = DetailPageAction::ExportIcs(j.clone());
            }
            if let Some(ref tpl_url) = j.template_url {
                if btn_secondary(
                    ui,
                    p,
                    VectorIcon::Download,
                    if is_en {
                        "Download Journal Template"
                    } else {
                        "Unduh Template Naskah"
                    },
                )
                .on_hover_text(tpl_url)
                .clicked()
                {
                    open_url_with_feedback(tpl_url, sink);
                }
            }
        });
    });

    ui.add_space(10.0);

    // Card 3: Generator Berkas Siap Kirim (.docx / .zip / Draf Teks)
    card(ui, p, |ui| {
        ui.label(
            RichText::new(if is_en {
                "Ready-to-Send Documents (.docx, .zip & Quick Copy)"
            } else {
                "Generator Berkas Siap Kirim (.docx, .zip & Salin Cepat)"
            })
            .size(13.5)
            .strong()
            .color(p.text),
        );
        ui.label(
            RichText::new(if is_en {
                "Auto-fills Author Profile from Settings and Editor-in-Chief greeting when detected."
            } else {
                "Mengisi otomatis Profil Penulis dari Pengaturan dan sapaan Editor-in-Chief bila terdeteksi."
            })
            .size(11.5)
            .color(p.muted),
        );
        card_divider(ui, p);

        ui.horizontal_wrapped(|ui| {
            if btn_export_doc(
                ui,
                p,
                VectorIcon::Document,
                if is_en {
                    "Download Cover Letter (.docx)"
                } else {
                    "Unduh Cover Letter (.docx)"
                },
            )
            .clicked()
            {
                *action = DetailPageAction::ExportCoverDocx(j.clone());
            }
            if btn_export_doc(
                ui,
                p,
                VectorIcon::Document,
                if is_en {
                    "Download Originality Statement (.docx)"
                } else {
                    "Unduh Surat Keaslian (.docx)"
                },
            )
            .clicked()
            {
                *action = DetailPageAction::ExportOriginalityDocx(j.clone());
            }
            if btn_export_bundle(
                ui,
                p,
                VectorIcon::Folder,
                if is_en {
                    "Download Submission Bundle (.zip)"
                } else {
                    "Unduh Paket Pengajuan (.zip)"
                },
            )
            .clicked()
            {
                *action = DetailPageAction::ExportBundleZip(j.clone());
            }
        });

        ui.add_space(10.0);
        const COPY_TEMPLATES: [&str; 6] = [
            "Cover Letter (ID)",
            "Cover Letter (EN)",
            "Surat Keaslian (ID)",
            "Email Inquiry Editor (ID)",
            "Email Inquiry Editor (EN)",
            "Draf Pesan WA",
        ];
        let safe_idx = (*selected_copy_idx).min(COPY_TEMPLATES.len() - 1);
        *selected_copy_idx = safe_idx;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new(if is_en {
                    "Quick Text Draft:"
                } else {
                    "Salin Draf Teks:"
                })
                .size(12.0)
                .strong()
                .color(p.muted),
            );
            egui::ComboBox::from_id_salt("detail_quick_copy_combo")
                .selected_text(COPY_TEMPLATES[safe_idx])
                .width(ui.available_width().clamp(150.0, 210.0))
                .show_ui(ui, |ui| {
                    for (idx, label) in COPY_TEMPLATES.iter().enumerate() {
                        ui.selectable_value(selected_copy_idx, idx, *label);
                    }
                });
            let copy_lbl = if is_en { "Copy Text" } else { "Salin Teks" };
            if btn_secondary(ui, p, VectorIcon::Copy, copy_lbl).clicked() {
                let (content, toast_msg) = match *selected_copy_idx {
                    0 => (
                        generate_cover_letter_with_profile(
                            j,
                            keyword,
                            manuscript,
                            Some(app_settings),
                            "id",
                        ),
                        "Cover Letter (ID) disalin ke clipboard.",
                    ),
                    1 => (
                        generate_cover_letter_with_profile(
                            j,
                            keyword,
                            manuscript,
                            Some(app_settings),
                            "en",
                        ),
                        "Cover Letter (EN) copied to clipboard.",
                    ),
                    2 => (
                        generate_originality_statement(j, manuscript, Some(app_settings), "id"),
                        "Surat Keaslian bermaterai disalin ke clipboard.",
                    ),
                    3 => (
                        generate_editor_inquiry_email_with_profile(
                            j,
                            keyword,
                            manuscript,
                            Some(app_settings),
                            "id",
                        ),
                        "Draf Email Inquiry Editor (ID) disalin ke clipboard.",
                    ),
                    4 => (
                        generate_editor_inquiry_email_with_profile(
                            j,
                            keyword,
                            manuscript,
                            Some(app_settings),
                            "en",
                        ),
                        "English Editor Inquiry Email copied to clipboard.",
                    ),
                    _ => (
                        format_editor_draft(&j.nama, keyword),
                        "Draf pesan WA ke editor disalin ke clipboard.",
                    ),
                };
                ctx.copy_text(content);
                sink.send(EngineEvent::Toast(toast_msg.to_string()));
            }
        });
    });

    // Keep track helper aligned silently if user inspects another page later
    let _canonical = SubmissionTrack::canonical_key(&j.url, &j.nama);
}

#[allow(clippy::too_many_arguments)]
pub fn render_detail_page(
    ui: &mut Ui,
    p: &Palette,
    inspected: Option<&UiJournalItem>,
    recent_inspected: &[UiJournalItem],
    quick_url_input: &mut String,
    quick_url_loading: bool,
    keyword: &str,
    manuscript: Option<&ManuscriptSummary>,
    saved_manuscripts: &[SavedManuscriptEntry],
    selected_copy_idx: &mut usize,
    app_settings: &AppSettings,
    app_state: &mut AppState,
    sink: &EventSink,
) -> DetailPageAction {
    let is_en = app_settings.language == AppLanguage::En;
    page_header(
        ui,
        p,
        if is_en {
            "Journal Workspace & Pre-Submission Prep"
        } else {
            "Detail Jurnal & Persiapan Submit"
        },
        if is_en {
            "Inspect journal guidelines, audit manuscript readiness, or check any single OJS URL."
        } else {
            "Audit kesiapan naskah, cek cepat 1 URL OJS langsung, dan unduh berkas pengajuan (.docx/.zip/.ics)."
        },
    );

    let mut action = DetailPageAction::None;
    let total_w = ui.available_width();
    let avail_h = ui.available_height();

    let render_empty_card = |ui: &mut Ui, action: &mut DetailPageAction| {
        card(ui, p, |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new(if is_en {
                    "No Journal Selected Yet"
                } else {
                    "Belum Ada Jurnal Dipilih"
                })
                .size(15.5)
                .strong()
                .color(p.text),
            );
            ui.add_space(6.0);
            let steps: [&str; 3] = if is_en {
                [
                    "1. Search target journals in the 1. Journal Search menu.",
                    "2. Click Detail on any row for full audit (APC, schedule, Turnitin & readiness).",
                    "3. Or paste an OJS journal URL directly in Quick Check 1 OJS URL on the left.",
                ]
            } else {
                [
                    "1. Cari jurnal target di menu 1. Cari Jurnal.",
                    "2. Klik tombol Detail untuk audit lengkap (APC, jadwal, Turnitin & kesiapan naskah).",
                    "3. Atau tempel URL OJS langsung di panel Cek Cepat 1 URL OJS di sebelah kiri.",
                ]
            };
            for step in steps {
                ui.add(egui::Label::new(RichText::new(step).size(12.2).color(p.muted)).wrap());
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                if btn_primary(
                    ui,
                    p,
                    VectorIcon::Search,
                    if is_en {
                        "Start Journal Search"
                    } else {
                        "Mulai Cari Jurnal"
                    },
                )
                .clicked()
                {
                    *action = DetailPageAction::GoToSearch;
                }
                if btn_secondary(
                    ui,
                    p,
                    VectorIcon::Upload,
                    if is_en {
                        "Upload Manuscript (.docx / .pdf)"
                    } else {
                        "Unggah Naskah (.docx / .pdf)"
                    },
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Dokumen Naskah", &["docx", "pdf"])
                        .pick_file()
                    {
                        *action = DetailPageAction::PickManuscript(path);
                    }
                }
            });
            ui.add_space(6.0);
        });
    };

    if total_w < 720.0 {
        ScrollArea::vertical()
            .id_salt("detail_stacked_scroll")
            .show(ui, |ui| {
                if let Some(j) = inspected {
                    render_detail_header_card(ui, p, j, is_en, app_state, sink, &mut action);
                    ui.add_space(8.0);
                    render_detail_scroll_cards(
                        ui,
                        p,
                        j,
                        keyword,
                        manuscript,
                        selected_copy_idx,
                        app_settings,
                        sink,
                        &mut action,
                    );
                } else {
                    render_manuscript_health_linter_card(ui, p, manuscript, is_en);
                    ui.add_space(12.0);
                    render_empty_card(ui, &mut action);
                }
                ui.add_space(12.0);
                render_left_panel(
                    ui,
                    p,
                    is_en,
                    quick_url_input,
                    quick_url_loading,
                    inspected,
                    recent_inspected,
                    manuscript,
                    saved_manuscripts,
                    &mut action,
                );
            });
        return action;
    }

    let left_w = 326.0_f32.min((total_w * 0.38).max(276.0));
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;

        // Left column (~290px): Quick 1-URL OJS Analyzer, Recent list & Saved Manuscripts
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, avail_h),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_max_width(left_w);
                ScrollArea::vertical()
                    .id_salt("detail_left_col_scroll")
                    .show(ui, |ui| {
                        render_left_panel(
                            ui,
                            p,
                            is_en,
                            quick_url_input,
                            quick_url_loading,
                            inspected,
                            recent_inspected,
                            manuscript,
                            saved_manuscripts,
                            &mut action,
                        );
                    });
            },
        );

        // Right column: Pinned journal header card + independently scrollable audit cards
        let right_w = (total_w - left_w - 14.0).max(320.0);
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, avail_h),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_max_width(right_w);
                if let Some(j) = inspected {
                    render_detail_header_card(ui, p, j, is_en, app_state, sink, &mut action);
                    ui.add_space(8.0);
                    ScrollArea::vertical()
                        .id_salt("detail_workspace_scroll")
                        .show(ui, |ui| {
                            render_detail_scroll_cards(
                                ui,
                                p,
                                j,
                                keyword,
                                manuscript,
                                selected_copy_idx,
                                app_settings,
                                sink,
                                &mut action,
                            );
                        });
                } else {
                    ScrollArea::vertical()
                        .id_salt("detail_workspace_scroll")
                        .show(ui, |ui| {
                            render_manuscript_health_linter_card(ui, p, manuscript, is_en);
                            ui.add_space(12.0);
                            render_empty_card(ui, &mut action);
                        });
                }
            },
        );
    });

    action
}
