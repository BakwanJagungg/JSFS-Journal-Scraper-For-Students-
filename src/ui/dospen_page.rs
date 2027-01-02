//! Dedicated "Shortlist & Dospen" workspace combining:
//! - Section A: Supervisor Consultation Brief (WA/Email copy & `.docx` report export)
//! - Section B: Side-by-Side Candidate Comparison (2..=4 starred journals)
//! - Section C: Persistent Submission Tracker & Advisor Revision Notes Board

use crate::cache::SubmissionTrack;
use crate::engine::manuscript::ManuscriptSummary;
use crate::engine::{EngineEvent, EventSink};
use crate::exporter::templates::{generate_dosbing_brief, generate_followup_email_with_profile};
use crate::models::{compute_submission_readiness, FitStatus, UiJournalItem};
use crate::parser::doc_matcher::check_manuscript_word_fit;
use crate::ui::detail_page::{format_word_limit_label, SUBMISSION_STATUS_OPTIONS};
use crate::ui::i18n::{AppLanguage, AppSettings};
use crate::ui::state::AppState;
use crate::ui::theme::{
    btn_danger_h, btn_export_bundle, btn_export_doc, btn_primary, btn_primary_h, btn_secondary_h,
    card, card_divider, match_badge_colors, page_header, pill_badge, pill_badge_hint,
    quartile_pill_colors, secondary_button_h, Palette, VectorIcon,
};
use egui::{
    Align, CornerRadius, Frame, Grid, Layout, Margin, RichText, ScrollArea, Stroke, Ui, Vec2,
};

/// Start a new row when the next button does not fit. A button inside `add_enabled_ui` cannot wrap
/// by itself and would run past the edge of the card.
fn wrap_before(ui: &mut Ui, width: f32) {
    if ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}

pub enum DospenPageAction {
    None,
    OpenDetail(UiJournalItem),
    ExportDosbingDocx(Vec<UiJournalItem>),
    ExportDospenApprovalDocx(Vec<UiJournalItem>),
    ExportRevisionMatrix(UiJournalItem),
    ExportBundleZip(UiJournalItem),
    SaveTrack(SubmissionTrack),
    GoToSearch,
}

fn render_compare_section(
    ui: &mut Ui,
    p: &Palette,
    shortlisted: &[UiJournalItem],
    manuscript: Option<&ManuscriptSummary>,
    app_state: &mut AppState,
    is_en: bool,
    action: &mut DospenPageAction,
) {
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if is_en {
                    "B. Side-by-Side Candidate Comparison (★)"
                } else {
                    "B. Perbandingan Berdampingan Kandidat ★"
                })
                .size(14.0)
                .strong()
                .color(p.text),
            );
            pill_badge(
                ui,
                &format!(
                    "{} {}",
                    shortlisted.len().min(4),
                    if is_en { "shown" } else { "ditampilkan" }
                ),
                p.accent,
                p.accent_soft,
            );
        });
        card_divider(ui, p);

        if shortlisted.is_empty() {
            ui.label(
                RichText::new(if is_en {
                    "Star 2 to 4 candidate journals (★) in Search Journals or Detail & Paper to compare them side by side."
                } else {
                    "Tandai 2–4 jurnal kandidat dengan ikon bintang ★ di Cari Jurnal atau Detail & Naskah untuk melihat perbandingan berdampingan."
                })
                .size(12.5)
                .color(p.muted),
            );
            return;
        }

        if shortlisted.len() == 1 {
            let j = &shortlisted[0];
            Frame::new()
                .fill(p.control_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&j.nama).size(14.0).strong().color(p.text));
                        pill_badge(
                            ui,
                            &j.accreditation_badge_text("Garuda Non-SINTA"),
                            p.accent,
                            p.accent_soft,
                        );
                    });
                    ui.label(
                        RichText::new(format!("{} • {}", j.penerbit, j.sumber))
                            .size(11.5)
                            .color(p.muted),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.label(
                            RichText::new(format!("Biaya Publikasi: {}", j.apc_label))
                                .size(12.0)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(format!("Jadwal Terbit: {}", j.jadwal_terbit))
                                .size(12.0)
                                .color(p.text),
                        );
                        let (match_fg, _) = match_badge_colors(p, j.match_score);
                        ui.label(
                            RichText::new(format!("Skor Kecocokan: {:.0}%", j.match_score))
                                .size(12.0)
                                .color(match_fg),
                        );
                        if !j.turnaround_label.trim().is_empty() {
                            ui.label(
                                RichText::new(format!("Lama Review: {}", j.turnaround_label))
                                    .size(12.0)
                                    .color(p.muted),
                            );
                        }
                    });
                });
            ui.add_space(10.0);
            Frame::new()
                .fill(p.accent_soft)
                .stroke(Stroke::new(1.0, p.accent))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(if is_en {
                            "💡 Star 1 to 3 more candidate journals with the ★ icon in Search Journals to compare them side by side."
                        } else {
                            "💡 Tandai 1–3 jurnal kandidat lagi dengan ikon ★ di Cari Jurnal untuk membandingkannya secara berdampingan."
                        })
                        .size(12.0)
                        .color(p.accent),
                    );
                });
            return;
        }

        let compared: Vec<&UiJournalItem> = shortlisted.iter().take(4).collect();
        let col_count = compared.len();
        let col_width =
            ((ui.available_width() - 150.0) / col_count as f32 - 12.0).clamp(150.0, 230.0);

        ScrollArea::horizontal()
            .id_salt("dospen_compare_hscroll")
            .show(ui, |ui| {
                Grid::new("dospen_compare_grid")
                    .num_columns(1 + col_count)
                    .spacing([12.0, 8.0])
                    .striped(true)
                    .show(ui, |ui| {
                        // Row 0: Journal Header
                        ui.label(
                            RichText::new(if is_en { "Journal" } else { "Nama Jurnal" })
                                .size(12.0)
                                .strong()
                                .color(p.muted),
                        );
                        for j in &compared {
                            ui.allocate_ui([col_width, 46.0].into(), |ui| {
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&j.nama)
                                                .size(12.5)
                                                .strong()
                                                .color(p.text),
                                        )
                                        .wrap(),
                                    );
                                    let publisher = RichText::new(&j.penerbit).size(11.0);
                                    ui.add(
                                        egui::Label::new(publisher.color(p.muted)).truncate(),
                                    );
                                });
                            });
                        }
                        ui.end_row();

                        // Row 1: Accreditation
                        ui.label(
                            RichText::new(if is_en { "Accreditation" } else { "Akreditasi" })
                                .size(12.0)
                                .strong()
                                .color(p.muted),
                        );
                        for j in &compared {
                            ui.allocate_ui([col_width, 24.0].into(), |ui| {
                                let lbl = j.accreditation_badge_text("Garuda Non-SINTA");
                                if let Some(q) = j
                                    .quartile
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                {
                                    let (fg, bg) = quartile_pill_colors(p, q);
                                    pill_badge(ui, &lbl, fg, bg);
                                } else {
                                    pill_badge(ui, &lbl, p.accent, p.accent_soft);
                                }
                            });
                        }
                        ui.end_row();

                        // Row 2: Match & Readiness
                        ui.label(
                            RichText::new(if is_en {
                                "Match & Readiness"
                            } else {
                                "Kecocokan & Siap"
                            })
                            .size(12.0)
                            .strong()
                            .color(p.muted),
                        );
                        for j in &compared {
                            let rd = compute_submission_readiness(
                                j,
                                manuscript.map(|m| m.word_count),
                                manuscript.map(|m| m.imrad_complete),
                                manuscript.and_then(|m| m.detected_citation_style.as_deref()),
                                is_en,
                            );
                            ui.allocate_ui([col_width, 28.0].into(), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if j.match_score > 0.0 {
                                        pill_badge(
                                            ui,
                                            &format!("Match {:.0}%", j.match_score),
                                            p.accent,
                                            p.accent_soft,
                                        );
                                    }
                                    let (rfg, rbg) = if rd.score >= 80 {
                                        (p.good, p.good_soft)
                                    } else {
                                        (p.warn, p.warn_soft)
                                    };
                                    pill_badge(ui, &format!("Siap {}%", rd.score), rfg, rbg);
                                });
                            });
                        }
                        ui.end_row();

                        // Row 3: Biaya Submit vs APC
                        ui.label(
                            RichText::new(if is_en {
                                "Submit vs APC Fee"
                            } else {
                                "Biaya Submit vs APC"
                            })
                            .size(12.0)
                            .strong()
                            .color(p.muted),
                        );
                        for j in &compared {
                            ui.allocate_ui([col_width, 32.0].into(), |ui| {
                                ui.vertical(|ui| {
                                    let (fg, bg) =
                                        crate::ui::theme::apc_badge_colors(p, &j.apc_category);
                                    if j.apc_label.contains("Proteksi Bot") {
                                        pill_badge_hint(
                                            ui,
                                            &j.apc_label,
                                            fg,
                                            bg,
                                            "Situs jurnal membatasi pengecekan otomatis. Klik tombol Web untuk cek langsung di browser.",
                                        );
                                    } else {
                                        pill_badge(ui, &j.apc_label, fg, bg);
                                    }
                                    if let Some(sf) = j.submission_fee_idr {
                                        let sf_txt = if sf == 0 {
                                            "Submit: Gratis".to_string()
                                        } else {
                                            format!(
                                                "Submit: {}",
                                                crate::models::format_idr_short(sf as i64)
                                            )
                                        };
                                        ui.label(RichText::new(sf_txt).size(11.0).color(p.muted));
                                    }
                                });
                            });
                        }
                        ui.end_row();

                        // Row 4: Review Speed & Publish Schedule
                        ui.label(
                            RichText::new(if is_en {
                                "Speed & Schedule"
                            } else {
                                "Kecepatan & Jadwal"
                            })
                            .size(12.0)
                            .strong()
                            .color(p.muted),
                        );
                        for j in &compared {
                            ui.allocate_ui([col_width, 36.0].into(), |ui| {
                                ui.vertical(|ui| {
                                    let spd = j.turnaround_label.trim();
                                    let next = j.terbit_terdekat.trim();
                                    let sched_line = match (
                                        !spd.is_empty() && spd != "-",
                                        !next.is_empty() && next != "-",
                                    ) {
                                        (true, true) => format!("{spd} • Next: {next}"),
                                        (true, false) => spd.to_string(),
                                        (false, true) => format!("Next: {next}"),
                                        (false, false) => if is_en {
                                            "Not detected"
                                        } else {
                                            "Belum terdeteksi"
                                        }
                                        .to_string(),
                                    };
                                    ui.label(RichText::new(sched_line).size(11.5).color(p.text));
                                    let sched_detail = j.jadwal_terbit.trim();
                                    if !sched_detail.is_empty()
                                        && sched_detail != "-"
                                        && sched_detail != "Belum terdeteksi"
                                        && sched_detail != "Not detected"
                                    {
                                        ui.label(
                                            RichText::new(sched_detail).size(11.0).color(p.muted),
                                        );
                                    }
                                });
                            });
                        }
                        ui.end_row();

                        // Row 5: Citation Style, Word Limit & Fit
                        ui.label(
                            RichText::new(if is_en {
                                "Citation & Word Fit"
                            } else {
                                "Sitasi & Batas Kata"
                            })
                            .size(12.0)
                            .strong()
                            .color(p.muted),
                        );
                        for j in &compared {
                            ui.allocate_ui_with_layout(
                                Vec2::new(col_width, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_max_width(col_width);
                                    let mut parts: Vec<String> = Vec::new();
                                    if let Some(sty) = j
                                        .citation_style
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty() && *s != "-")
                                    {
                                        parts.push(sty.to_string());
                                    }
                                    if j.word_limit.is_some() {
                                        parts.push(format_word_limit_label(j.word_limit, is_en));
                                    }
                                    if let Some(pct) = j.max_similarity_pct {
                                        parts.push(format!("Sim <= {pct}%"));
                                    }
                                    let (fit_text, fit_color) = if parts.is_empty() {
                                        (
                                            if is_en {
                                                "Not detected on OJS"
                                            } else {
                                                "Belum terdeteksi di OJS"
                                            }
                                            .to_string(),
                                            p.muted,
                                        )
                                    } else {
                                        (parts.join(" • "), p.text)
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(fit_text).size(11.5).color(fit_color),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(ms) = manuscript {
                                        if let Some(st) = check_manuscript_word_fit(
                                            ms.word_count as u32,
                                            j.word_limit,
                                        ) {
                                            let (lbl, fg, bg) = match st {
                                                FitStatus::Sesuai => {
                                                    ("Kata Sesuai ✓", p.good, p.good_soft)
                                                }
                                                FitStatus::TerlaluPendek => {
                                                    ("Terlalu Pendek ⚠", p.warn, p.warn_soft)
                                                }
                                                FitStatus::MelebihiBatas => {
                                                    ("Melebihi Batas ⚠", p.bad, p.bad_soft)
                                                }
                                            };
                                            pill_badge(ui, lbl, fg, bg);
                                        }
                                    }
                                },
                            );
                        }
                        ui.end_row();

                        // Row 6: Language & Actions
                        ui.label(
                            RichText::new(if is_en {
                                "Language & Action"
                            } else {
                                "Bahasa & Aksi"
                            })
                            .size(12.0)
                            .strong()
                            .color(p.muted),
                        );
                        for j in &compared {
                            ui.allocate_ui([col_width, 32.0].into(), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if btn_secondary_h(
                                        ui,
                                        p,
                                        VectorIcon::Document,
                                        if is_en { "Open Detail" } else { "Detail" },
                                        25.0,
                                    )
                                    .clicked()
                                    {
                                        *action = DospenPageAction::OpenDetail((*j).clone());
                                    }
                                    if btn_danger_h(ui, p, VectorIcon::Trash, "★ Hapus", 25.0)
                                        .clicked()
                                    {
                                        app_state.toggle_bookmark(j);
                                    }
                                });
                            });
                        }
                        ui.end_row();
                    });
            });
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_dospen_page(
    ui: &mut Ui,
    p: &Palette,
    results: &[UiJournalItem],
    recent_inspected: &[UiJournalItem],
    keyword: &str,
    manuscript: Option<&ManuscriptSummary>,
    app_settings: &AppSettings,
    app_state: &mut AppState,
    sink: &EventSink,
) -> DospenPageAction {
    let is_en = app_settings.language == AppLanguage::En;
    let ctx = ui.ctx().clone();
    let mut action = DospenPageAction::None;

    page_header(
        ui,
        p,
        if is_en {
            "Shortlist, Comparison & Advisor Workspace"
        } else {
            "Shortlist Kandidat, Konsultasi Dospen & Pelacak Kiriman"
        },
        if is_en {
            "Prepare supervisor consultation packages, compare starred journals, and track submission revisions."
        } else {
            "Siapkan paket konsultasi dosen pembimbing, bandingkan kandidat ★, dan catat status submit/revisi naskah."
        },
    );

    let shortlisted = app_state.collect_shortlisted_items(results, recent_inspected);

    ScrollArea::vertical().id_salt("dospen_page_scroll").show(ui, |ui| {
        // Section A: Paket Konsultasi Dosen Pembimbing (Dosbing Brief)
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if is_en {
                        "A. Supervisor Consultation Package (Dosbing Brief)"
                    } else {
                        "A. Paket Konsultasi Dosen Pembimbing (Dosbing Brief)"
                    })
                    .size(14.0)
                    .strong()
                    .color(p.text),
                );
                pill_badge(
                    ui,
                    &format!("{} ★ {}", shortlisted.len(), if is_en { "candidates" } else { "kandidat" }),
                    if shortlisted.is_empty() { p.muted } else { p.warn },
                    if shortlisted.is_empty() { p.control_bg } else { p.warn_soft },
                );
            });
            card_divider(ui, p);

            if shortlisted.is_empty() {
                ui.label(
                    RichText::new(if is_en {
                        "Shortlist keeps the journals you star (★) so you can consult your supervisor, compare candidates side by side, and track submission status in one place."
                    } else {
                        "Shortlist menyimpan jurnal yang Anda tandai bintang ★ agar mudah dikonsultasikan ke dosen pembimbing, dibandingkan berdampingan, dan dilacak status pengirimannya."
                    })
                    .size(12.5)
                    .color(p.muted),
                );
                ui.add_space(8.0);
                if btn_primary(
                    ui,
                    p,
                    VectorIcon::Search,
                    if is_en {
                        "Pick Journals from Search Results"
                    } else {
                        "Pilih Jurnal dari Hasil Pencarian"
                    },
                )
                .clicked()
                {
                    action = DospenPageAction::GoToSearch;
                }
                ui.add_space(8.0);
            }

            if let Some(ms) = manuscript {
                ui.label(
                    RichText::new(format!(
                        "Naskah aktif: {} ({} kata • {} sitasi tidak bertanda)",
                        if ms.extracted_title.trim().is_empty() {
                            &ms.name
                        } else {
                            &ms.extracted_title
                        },
                        ms.word_count,
                        ms.uncited_long_paragraphs
                    ))
                    .size(12.0)
                    .color(p.muted),
                );
                ui.add_space(4.0);
            }

            let has_items = !shortlisted.is_empty();
            /// Width of the widest button of this row.
            const ENABLED_BTN_W: f32 = 210.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                if ui
                    .add_enabled_ui(has_items, |ui| {
                        btn_primary(
                            ui,
                            p,
                            VectorIcon::Copy,
                            if is_en {
                                "Copy Brief (WA / Email)"
                            } else {
                                "Salin Brief WA / Email"
                            },
                        )
                    })
                    .inner
                    .clicked()
                {
                    let refs: Vec<&UiJournalItem> = shortlisted.iter().collect();
                    let brief = generate_dosbing_brief(&refs, app_settings.language);
                    ctx.copy_text(brief);
                    sink.send(EngineEvent::Toast(
                        if is_en {
                            "Supervisor brief copied to clipboard."
                        } else {
                            "Paket konsultasi Dospen (WA/Email) disalin ke clipboard."
                        }
                        .to_string(),
                    ));
                }

                wrap_before(ui, ENABLED_BTN_W);
                if ui
                    .add_enabled_ui(has_items, |ui| {
                        btn_export_doc(
                            ui,
                            p,
                            VectorIcon::Document,
                            if is_en {
                                "Export Report (.docx)"
                            } else {
                                "Ekspor Laporan (.docx)"
                            },
                        )
                    })
                    .inner
                    .clicked()
                {
                    action = DospenPageAction::ExportDosbingDocx(shortlisted.clone());
                }

                wrap_before(ui, ENABLED_BTN_W);
                if ui
                    .add_enabled_ui(has_items, |ui| {
                        btn_export_doc(
                            ui,
                            p,
                            VectorIcon::Document,
                            if is_en {
                                "Advisor Approval (.docx)"
                            } else {
                                "Persetujuan Dospen (.docx)"
                            },
                        )
                    })
                    .inner
                    .clicked()
                {
                    action = DospenPageAction::ExportDospenApprovalDocx(shortlisted.clone());
                }

                wrap_before(ui, ENABLED_BTN_W);
                if ui
                    .add_enabled_ui(has_items, |ui| {
                        btn_export_bundle(
                            ui,
                            p,
                            VectorIcon::Folder,
                            if is_en {
                                "Export Package (.jsfs-list)"
                            } else {
                                "Ekspor Paket (.jsfs-list)"
                            },
                        )
                    })
                    .inner
                    .clicked()
                {
                    let ms_title = manuscript
                        .map(|m| {
                            if m.extracted_title.trim().is_empty() {
                                m.name.clone()
                            } else {
                                m.extracted_title.clone()
                            }
                        })
                        .unwrap_or_default();
                    let pkg = crate::config::JsfsCurationPackage {
                        format: "jsfs-list-v1".to_string(),
                        exported_at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
                        manuscript_title: ms_title,
                        candidates: shortlisted.clone(),
                    };
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSFS Curation List", &["jsfs-list"])
                        .set_file_name("kurasi_jurnal.jsfs-list")
                        .save_file()
                    {
                        match crate::config::serialize_curation_package(&pkg)
                            .and_then(|json| {
                                std::fs::write(&path, json)
                                    .map_err(|e| format!("Gagal menyimpan berkas: {e}"))
                            }) {
                            Ok(()) => sink.send(EngineEvent::Toast(format!(
                                "Paket kurasi disimpan: {}",
                                path.display()
                            ))),
                            Err(err) => sink.send(EngineEvent::Toast(err)),
                        }
                    }
                }

                if btn_export_bundle(
                    ui,
                    p,
                    VectorIcon::Upload,
                    if is_en {
                        "Import Package"
                    } else {
                        "Impor Paket Kurasi"
                    },
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSFS Curation List", &["jsfs-list", "json"])
                        .pick_file()
                    {
                        match crate::config::read_text_file_limited(&path, crate::config::MAX_IMPORT_FILE_BYTES)
                            .map_err(|e| format!("Gagal membaca berkas: {e}"))
                            .and_then(|raw| crate::config::deserialize_curation_package(&raw))
                        {
                            Ok(pkg) => {
                                let total = pkg.candidates.len();
                                let newly_added = app_state.merge_imported_shortlist(pkg.candidates);
                                sink.send(EngineEvent::Toast(format!(
                                    "Impor berhasil: {total} kandidat ({newly_added} baru ditambahkan ke shortlist)."
                                )));
                            }
                            Err(err) => sink.send(EngineEvent::Toast(err)),
                        }
                    }
                }

                wrap_before(ui, ENABLED_BTN_W);
                if ui
                    .add_enabled_ui(has_items, |ui| {
                        btn_export_doc(
                            ui,
                            p,
                            VectorIcon::Document,
                            if is_en {
                                "Export HTML Summary"
                            } else {
                                "Ekspor HTML Dospen"
                            },
                        )
                    })
                    .inner
                    .on_hover_text(if is_en {
                        "Export standalone HTML summary ready to send via WA/Email"
                    } else {
                        "Ekspor ringkasan HTML siap kirim ke Dosen Pembimbing via WA atau Email"
                    })
                    .clicked()
                {
                    let ms_title = manuscript
                        .map(|m| {
                            if m.extracted_title.trim().is_empty() {
                                m.name.clone()
                            } else {
                                m.extracted_title.clone()
                            }
                        })
                        .unwrap_or_default();
                    let html = crate::config::generate_dospen_html_report(&shortlisted, &ms_title);
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("HTML Report", &["html"])
                        .set_file_name("Ringkasan_Kurasi_Dospen.html")
                        .save_file()
                    {
                        match std::fs::write(&path, html) {
                            Ok(()) => sink.send(EngineEvent::Toast(format!(
                                "Ringkasan HTML siap kirim WA/Email disimpan: {}",
                                path.display()
                            ))),
                            Err(e) => sink.send(EngineEvent::Toast(format!(
                                "Gagal menyimpan ringkasan HTML: {e}"
                            ))),
                        }
                    }
                }
            });
        });

        ui.add_space(12.0);

        // Section B: Side-by-Side Comparison of 2..=4 candidates
        render_compare_section(
            ui,
            p,
            &shortlisted,
            manuscript,
            app_state,
            is_en,
            &mut action,
        );

        ui.add_space(12.0);

        // Section C: Papan Pelacak Pengiriman & Catatan Bimbingan (Submission Tracker)
        card(ui, p, |ui| {
            ui.label(
                RichText::new(if is_en {
                    "C. Submission Tracker & Advisor Revision Notes"
                } else {
                    "C. Papan Pelacak Pengiriman & Catatan Revisi Dospen"
                })
                .size(14.0)
                .strong()
                .color(p.text),
            );
            ui.label(
                RichText::new(if is_en {
                    "Track submission statuses, sent dates, and advisor feedback saved locally in SQLite."
                } else {
                    "Catat progres submit ke jurnal, tanggal kirim, dan arahan revisi dosen pembimbing (tersimpan permanen di SQLite)."
                })
                .size(11.5)
                .color(p.muted),
            );
            card_divider(ui, p);

            // Build lookup of known items (shortlisted + results + recent) so tracked items stay reachable
            let mut item_by_track_key = std::collections::HashMap::<String, UiJournalItem>::new();
            for it in shortlisted
                .iter()
                .chain(recent_inspected.iter())
                .chain(results.iter())
            {
                let tk = SubmissionTrack::canonical_key(&it.url, &it.nama);
                item_by_track_key.entry(tk).or_insert_with(|| it.clone());
            }

            let mut tracker_keys: Vec<String> = Vec::new();
            for it in &shortlisted {
                let tk = SubmissionTrack::canonical_key(&it.url, &it.nama);
                if !tracker_keys.contains(&tk) {
                    tracker_keys.push(tk);
                }
            }
            for tk in app_state.submission_tracks.keys() {
                if !tracker_keys.contains(tk) {
                    tracker_keys.push(tk.clone());
                }
            }

            let active_sub_count = app_state.active_submissions_count();
            if active_sub_count >= 2 {
                Frame::new()
                    .fill(p.bad_soft)
                    .stroke(Stroke::new(1.2, p.bad))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(if is_en {
                                    format!("⚠️ Academic Ethics Warning: {active_sub_count} journals currently marked as active (Submitted / Under Review / Revision). Submitting the same manuscript to more than one journal simultaneously violates international academic publication ethics and risks editor blacklisting.")
                                } else {
                                    format!("⚠️ Peringatan Etika Akademik: Terdeteksi {active_sub_count} jurnal berstatus aktif (Submitted / Under Review / Revision). Mengirim 1 naskah yang sama ke lebih dari satu jurnal secara bersamaan melanggar etika publikasi ilmiah & sanksi blacklist redaksi.")
                                })
                                .size(12.0)
                                .strong()
                                .color(p.bad),
                            );
                        });
                    });
                ui.add_space(8.0);
            }

            if tracker_keys.is_empty() {
                ui.label(
                    RichText::new(if is_en {
                        "No shortlisted or tracked journals yet. Star candidate journals (★) to start tracking."
                    } else {
                        "Belum ada jurnal di shortlist atau pelacak. Tandai jurnal dengan bintang ★ terlebih dahulu."
                    })
                    .size(12.5)
                    .color(p.muted),
                );
            } else {
                for tk in tracker_keys {
                    let known_item = item_by_track_key.get(&tk).cloned();
                    let display_title = known_item
                        .as_ref()
                        .map(|j| j.nama.clone())
                        .unwrap_or_else(|| tk.clone());

                    let entry = app_state
                        .submission_tracks
                        .entry(tk.clone())
                        .or_insert_with(|| SubmissionTrack {
                            journal_key: tk.clone(),
                            status: "Belum Dikirim".to_string(),
                            submitted_date: String::new(),
                            notes: String::new(),
                            updated_at: String::new(),
                        });

                    let age_days = compute_submission_age_days(&entry.submitted_date, &entry.updated_at);
                    let needs_followup = matches!(entry.status.trim(), "Submitted" | "Under Review")
                        && age_days.is_some_and(|d| d >= 35);

                    let mut changed_now = false;
                    Frame::new()
                        .fill(p.control_bg)
                        .stroke(Stroke::new(1.0, p.line))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&display_title).size(13.0).strong().color(p.text));
                                if let Some(ref j) = known_item {
                                    pill_badge(ui, &j.apc_label, p.accent, p.accent_soft);
                                }
                                if needs_followup {
                                    pill_badge(
                                        ui,
                                        "Sudah 35+ hari: Waktunya Follow-Up",
                                        p.warn,
                                        p.warn_soft,
                                    );
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Status:").size(12.0).color(p.muted));
                                egui::ComboBox::from_id_salt(("dospen_track_status", &tk))
                                    .selected_text(&entry.status)
                                    .width(135.0)
                                    .show_ui(ui, |ui| {
                                        for opt in SUBMISSION_STATUS_OPTIONS {
                                            if ui
                                                .selectable_value(
                                                    &mut entry.status,
                                                    opt.to_string(),
                                                    opt,
                                                )
                                                .changed()
                                            {
                                                changed_now = true;
                                            }
                                        }
                                    });
                                ui.label(RichText::new("Tgl Kirim:").size(12.0).color(p.muted));
                                if ui
                                    .add_sized(
                                        [124.0, 26.0],
                                        egui::TextEdit::singleline(&mut entry.submitted_date)
                                            .hint_text("YYYY-MM-DD"),
                                    )
                                    .lost_focus()
                                {
                                    changed_now = true;
                                }
                                if secondary_button_h(ui, p, "Simpan", 26.0).clicked() {
                                    changed_now = true;
                                }
                                if let Some(ref j) = known_item {
                                    if needs_followup
                                        && btn_primary_h(
                                            ui,
                                            p,
                                            VectorIcon::Copy,
                                            "Salin Email Follow-Up Editor (ID/EN)",
                                            26.0,
                                        )
                                        .clicked()
                                    {
                                        let msg_id = generate_followup_email_with_profile(
                                            j,
                                            keyword,
                                            manuscript,
                                            &entry.submitted_date,
                                            Some(app_settings),
                                            "id",
                                        );
                                        let msg_en = generate_followup_email_with_profile(
                                            j,
                                            keyword,
                                            manuscript,
                                            &entry.submitted_date,
                                            Some(app_settings),
                                            "en",
                                        );
                                        ctx.copy_text(format!(
                                            "[BAHASA INDONESIA]\n{msg_id}\n\n[ENGLISH]\n{msg_en}"
                                        ));
                                        sink.send(EngineEvent::Toast(
                                            "Email Follow-Up Editor (ID/EN) disalin.".to_string(),
                                        ));
                                    }
                                    if secondary_button_h(ui, p, "Follow-Up (ID)", 26.0).clicked() {
                                        let msg = generate_followup_email_with_profile(
                                            j,
                                            keyword,
                                            manuscript,
                                            &entry.submitted_date,
                                            Some(app_settings),
                                            "id",
                                        );
                                        ctx.copy_text(msg);
                                        sink.send(EngineEvent::Toast(
                                            "Email Follow-Up (ID) disalin.".to_string(),
                                        ));
                                    }
                                    if secondary_button_h(ui, p, "Follow-Up (EN)", 26.0).clicked() {
                                        let msg = generate_followup_email_with_profile(
                                            j,
                                            keyword,
                                            manuscript,
                                            &entry.submitted_date,
                                            Some(app_settings),
                                            "en",
                                        );
                                        ctx.copy_text(msg);
                                        sink.send(EngineEvent::Toast(
                                            "English Follow-Up Email copied.".to_string(),
                                        ));
                                    }
                                    if entry.status == "Revision"
                                        && secondary_button_h(
                                            ui,
                                            p,
                                            if is_en {
                                                "Revision Matrix (.docx)"
                                            } else {
                                                "Unduh Matriks Revisi (.docx)"
                                            },
                                            26.0,
                                        )
                                        .on_hover_text(if is_en {
                                            "Generate 3-column academic Response to Reviewers Matrix (.docx)"
                                        } else {
                                            "Buat dokumen Word Matriks Revisi 3 kolom untuk respon reviewer"
                                        })
                                        .clicked()
                                    {
                                        action = DospenPageAction::ExportRevisionMatrix(j.clone());
                                    }
                                    if secondary_button_h(ui, p, "Buka di Detail", 26.0).clicked() {
                                        action = DospenPageAction::OpenDetail(j.clone());
                                    }
                                    if secondary_button_h(ui, p, "Paket (.zip)", 26.0).clicked() {
                                        action = DospenPageAction::ExportBundleZip(j.clone());
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Catatan Dospen:").size(12.0).color(p.muted));
                                let note_w = ui.available_width().max(220.0);
                                if ui
                                    .add_sized(
                                        [note_w, 26.0],
                                        egui::TextEdit::singleline(&mut entry.notes)
                                            .hint_text("Arahan revisi dosbing, komentar reviewer, link submit OJS..."),
                                    )
                                    .lost_focus()
                                {
                                    changed_now = true;
                                }
                            });
                        });

                    if changed_now {
                        if matches!(entry.status.trim(), "Submitted" | "Under Review" | "Revision")
                            && active_sub_count >= 1
                        {
                            sink.send(EngineEvent::Toast(if is_en {
                                "⚠️ Ethics Notice: Another journal is already active. Avoid simultaneous multiple submissions!".to_string()
                            } else {
                                "⚠️ Peringatan Etika: Terdeteksi jurnal aktif lain. Hindari pengiriman ganda (dual-submission)!".to_string()
                            }));
                        }
                        action = DospenPageAction::SaveTrack(entry.clone());
                    }
                    ui.add_space(8.0);
                }
            }
        });
    });

    action
}

fn compute_submission_age_days(submitted_date: &str, updated_at: &str) -> Option<i64> {
    let today = chrono::Local::now().date_naive();
    let parse_ymd = |raw: &str| -> Option<chrono::NaiveDate> {
        let prefix = raw.trim().get(..10)?;
        chrono::NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
    };
    let ref_date = parse_ymd(submitted_date).or_else(|| parse_ymd(updated_at))?;
    Some((today - ref_date).num_days().max(0))
}
