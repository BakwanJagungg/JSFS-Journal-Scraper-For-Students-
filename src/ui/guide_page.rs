//! Student 3-step quick guide and About card for JSFS.

use crate::config::APP_VERSION;
use crate::engine::file_ops::open_url_with_feedback;
use crate::engine::updater::spawn_manual_about_update_check;
use crate::engine::{EventSink, ManualUpdateResult};
use crate::ui::i18n::{t, AppLanguage};
use crate::ui::theme::{
    btn_primary, btn_secondary, card, card_divider, page_header, pill_badge, Palette, VectorIcon,
};
use egui::{CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, Ui};

const REPO_URL: &str = "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-";

pub fn render_guide_page(
    ui: &mut Ui,
    p: &Palette,
    lang: AppLanguage,
    sink: &EventSink,
    update_status: Option<&ManualUpdateResult>,
) {
    let txt = t(lang);
    let is_en = lang == AppLanguage::En;
    page_header(ui, p, txt.guide_title, txt.guide_subtitle);

    ScrollArea::vertical().show(ui, |ui| {
        card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("JSFS v{APP_VERSION} - Pure Rust Native Edition"))
                        .size(15.5)
                        .strong()
                        .color(p.text),
                );
                pill_badge(ui, "Pure Rust", p.accent, p.accent_soft);
                pill_badge(ui, "Zero WebView2", p.good, p.good_soft);
                pill_badge(ui, "GPU Rendered", p.warn, p.warn_soft);
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "JSFS memadukan mesin perayap paralel asinkron (SINTA + Garuda + Deep OJS Crawler) dengan antarmuka desktop GPU native yang ringan, cepat, dan siap langsung dipakai.",
                )
                .size(12.5)
                .color(p.muted),
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if btn_primary(
                    ui,
                    p,
                    VectorIcon::External,
                    if is_en {
                        "Open GitHub Repository"
                    } else {
                        "Buka Repositori GitHub JSFS"
                    },
                )
                .clicked()
                {
                    open_url_with_feedback(REPO_URL, sink);
                }

                let checking = matches!(update_status, Some(ManualUpdateResult::Checking));
                let check_lbl = if checking {
                    if is_en {
                        "Checking GitHub..."
                    } else {
                        "Memeriksa Pembaruan..."
                    }
                } else if is_en {
                    "Check Updates"
                } else {
                    "Cek Pembaruan"
                };
                if ui
                    .add_enabled_ui(!checking, |ui| {
                        btn_secondary(ui, p, VectorIcon::Refresh, check_lbl)
                    })
                    .inner
                    .clicked()
                {
                    spawn_manual_about_update_check(sink.clone());
                }
            });

            if let Some(status) = update_status {
                ui.add_space(10.0);
                let (bg, border, fg, headline, detail, url_opt) = match status {
                    ManualUpdateResult::Checking => (
                        p.accent_soft,
                        p.accent,
                        p.accent,
                        if is_en {
                            "Checking latest release on GitHub Releases API...".to_string()
                        } else {
                            "Sedang memeriksa rilis terbaru dari GitHub Releases API...".to_string()
                        },
                        String::new(),
                        None,
                    ),
                    ManualUpdateResult::UpToDate {
                        latest_tag,
                        html_url,
                    } => (
                        p.good_soft,
                        p.good,
                        p.good,
                        if is_en {
                            format!(
                                "You are up to date (active v{APP_VERSION}, latest release {latest_tag})."
                            )
                        } else {
                            format!(
                                "Aplikasi sudah versi terbaru (aktif v{APP_VERSION}, rilis terbaru {latest_tag})."
                            )
                        },
                        String::new(),
                        Some(html_url.as_str()),
                    ),
                    ManualUpdateResult::UpdateAvailable {
                        latest_tag,
                        body,
                        html_url,
                    } => (
                        p.warn_soft,
                        p.warn,
                        p.warn,
                        if is_en {
                            format!(
                                "New release {latest_tag} is available on GitHub (active v{APP_VERSION})."
                            )
                        } else {
                            format!(
                                "Pembaruan {latest_tag} tersedia di GitHub Releases (aktif v{APP_VERSION})."
                            )
                        },
                        body.clone(),
                        Some(html_url.as_str()),
                    ),
                    ManualUpdateResult::Error(err) => (
                        p.warn_soft,
                        p.warn,
                        p.warn,
                        err.clone(),
                        String::new(),
                        Some(
                            "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/latest",
                        ),
                    ),
                };

                Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(headline).size(12.5).strong().color(fg));
                            if let Some(u) = url_opt {
                                if btn_secondary(
                                    ui,
                                    p,
                                    VectorIcon::External,
                                    if is_en { "View Release" } else { "Buka Rilis" },
                                )
                                .clicked()
                                {
                                    open_url_with_feedback(u, sink);
                                }
                            }
                        });
                        if !detail.trim().is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(detail).size(11.5).color(p.text));
                        }
                    });
            }
        });

        ui.add_space(12.0);

        card(ui, p, |ui| {
            ui.label(
                RichText::new("3 Langkah Cepat Mencari Jurnal Mahasiswa")
                    .size(14.0)
                    .strong()
                    .color(p.text),
            );

            for (num, title, body) in [
                (
                    "1",
                    "Masukkan Topik Skripsi atau Unggah Naskah (.docx / .pdf)",
                    "Tulis kata kunci spesifik (pisahkan dengan koma bila lebih dari satu), atur target antara 1 sampai 1.000 jurnal, atau unggah draf naskah agar JSFS menghitung Match Score secara bilingual otomatis.",
                ),
                (
                    "2",
                    "Pilih Preset Mahasiswa & Atur Filter Akurasi",
                    "Gunakan 4 preset instan (Skripsi S1, Jurnal Gratis Rp 0, Terbit Terdekat, Reputasi Tinggi). Aktifkan filter Sembunyikan Jurnal Dorman agar jurnal yang sudah vakum >2 tahun otomatis disaring.",
                ),
                (
                    "3",
                    "Tinjau Bukti APC & Hubungi Redaksi Editor",
                    "Klik baris jurnal untuk memeriksa kutipan teks APC (Bukti APC), tahun edisi terakhir, Focus & Scope bersih, serta gunakan tombol 1-klik Buka Web OJS atau Salin Draf Pesan WA.",
                ),
            ] {
                card_divider(ui, p);
                ui.horizontal_wrapped(|ui| {
                    pill_badge(ui, &format!("Langkah {num}"), p.accent, p.accent_soft);
                    ui.label(RichText::new(title).size(13.0).strong().color(p.text));
                });
                ui.add_space(2.0);
                ui.label(RichText::new(body).size(12.0).color(p.muted));
            }
        });
    });
}
