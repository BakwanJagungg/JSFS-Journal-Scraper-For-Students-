# Changelog JSFS+ Workstation

Seluruh perubahan dan fitur khusus pada edisi perangkat spesifikasi tinggi **JSFS+ (Workstation Edition)** dicatat di berkas ini secara terpisah dari edisi Standard (`CHANGELOG.md`).

Format mengacu pada standar Keep a Changelog dengan Semantic Versioning pada kanal rilis `plus-v*`.

## [plus-v5.2.7] - 2027-01-02

### Security & Reliability (Patch 3)
- Memblokir akses ke alamat lokal dan jaringan privat (SSRF) pada pengambil data, termasuk saat redirect dan melalui proxy lokal untuk browser headless.
- Menambahkan batas dekompresi dan ukuran pada pembaca PDF agar berkas rusak atau berbahaya tidak menghabiskan memori.
- Pembaruan dari dalam aplikasi kini memeriksa tanda tangan Ed25519 pada `SHA256SUMS.txt.sig` beserta nama tag rilis di baris pertama `SHA256SUMS.txt`.
- Rilis `plus-v5.2.6` tetap dapat memperbarui ke `plus-v5.2.7`; setelah itu semua pembaruan wajib bertanda tangan.

## [plus-v5.2.6] - 2027-01-02

### Fixed & Improved
- **Patch 2 (Data, Privasi, Tampilan, Riwayat, dan SQLite)**:
  - Buka Web tetap membawa query string lengkap pada URL.
  - Shortlist disimpan secara atomik dan dipulihkan jika berkas rusak.
  - Naskah tersimpan dapat dihapus dari aplikasi.
  - Cache yang kedaluwarsa dibersihkan otomatis dan angka di halaman Riwayat diselaraskan.
  - Operasi SQLite dipindahkan ke luar loop async agar tidak memblokir antarmuka.
  - Perbaikan tampilan pada resolusi 1366px.
  - **Perubahan perilaku**: Mode offline tidak lagi menampilkan jurnal yang tersimpan lebih dari 14 hari, karena data tersebut sekarang dihapus.
  - **Perubahan perilaku**: Tombol Hapus Naskah juga menghapus catatan di Koleksi Naskah Saya. Berkas asli pengguna tidak diubah.

## [plus-v5.2.5] - 2027-01-02

### Fixed & Improved
- **Keamanan, Data CSV, dan Tampilan Hasil Pencarian (Patch 1)**:
  - Buka tautan lewat `ShellExecuteW` di Windows, bukan `cmd /C start`, agar karakter `&` di URL tidak dijalankan sebagai perintah lain.
  - Cek Cepat URL menolak input yang bukan alamat web (misalnya `bukan-url`).
  - Teks `"Informasi tidak ditemukan"` tidak lagi dihitung sebagai ruang lingkup jurnal.
  - CSV: ISSN kosong dikosongkan dan nomor `+62` ditulis sebagai teks agar tidak rusak di Excel.
  - Stop di tahap awal tidak lagi menghapus hasil pencarian sebelumnya.
  - Tombol Detail hanya menampilkan satu bintang.
  - Teks progres menyebut halaman untuk SINTA dan Garuda, bukan jurnal.
  - `Rp 1.5` tidak lagi terbaca sebagai `Rp 1`.
  - Perhitungan biaya AI memakai kurs dari pengaturan pengguna.
  - Label `"Tidak diketahui / Perlu cek"` dan tombol Salin WA tidak lagi terpotong.

## [plus-v5.2.4] - 2027-01-02

### Fixed & Improved
- **Tabel Hasil Pencarian di Layar Sempit (`src/ui/search_page.rs`, `src/ui/theme.rs`)**: Melebarkan kolom peringkat agar label seperti `S3 / Q2` tidak terpotong di resolusi `1366x768`, menyingkat label bulan jadwal terbit menjadi format ringkas (`Next: Sep`, `Next: bln ini`) dengan teks lengkap di tooltip, serta mengubah tombol `Detail` dan `Web` menjadi tombol ikon rata tengah dengan tooltip pada lebar tabel sempit agar ruang nama jurnal lebih lega.

## [plus-v5.2.3] - 2027-01-01

### Fixed & Improved
- **Prioritas Biaya Situs Resmi Jurnal (`src/models.rs`, `src/scraper/ojs_deep.rs`, `src/scraper/dedup.rs`, `src/cache.rs`)**: Biaya publikasi (APC) dari situs resmi jurnal kini selalu mengungguli data direktori DOAJ/OpenAlex dalam urutan merge apa pun; entri cache lama dengan bukti biaya direktori ditandai untuk dicek ulang satu kali saat online sambil tetap tersedia offline.
- **Persistensi Cache & Deteksi APC Lebih Aman (`src/cache.rs`, `src/parser/apc.rs`, `src/parser/doc_matcher.rs`)**: Seluruh jurnal hasil fetch disimpan untuk pencarian offline yang lebih akurat (termasuk ranking relevansi dan parsing peringkat Garuda), serta mencegah panic batas UTF-8 pada karakter khusus di detektor APC dan pencocok naskah.
- **Ketahanan & Kecepatan Crawl OJS (`src/scraper/ojs_deep.rs`, `src/scraper/mod.rs`, `src/scraper/sinta.rs`)**: Pembatasan maksimal 4 jurnal per host secara bersamaan, paralelisasi fetch independen di OJS, *backoff* pada host yang menolak koneksi, penghentian crawl (*Stop*) yang langsung efektif, dan filter SINTA ketat tanpa false-positive perubahan layout.
- **QA & Ekspor (`src/ui/search_page.rs`, `src/ui/detail_page.rs`, `src/parser/month.rs`)**: Menampilkan jumlah jurnal dengan biaya belum diketahui (*unknown fee*), peringatan relevansi rendah, dan pembersihan jadwal terbit pada hasil ekspor.

### Known Backlog
- Jurnal yang hanya ditemukan melalui direktori DOAJ/OpenAlex/Crossref situs webnya belum dibaca langsung pada tahap ini.

## [plus-v5.2.2] - 2026-12-20

### Fixed & Improved
- **Layout Responsif `1366x768` & `1090x614` (`src/ui/search_page.rs`)**:
  - Menulis ulang `preset_chip` sebagai widget atomik terukur agar 7+ chip **Rekomendasi Topik Naskah** turun baris rapi di dalam batas Card 1 tanpa memicu *horizontal overflow*.
  - Mengunci lebar maksimum kontainer utama, kartu pencarian, header naskah (pemotongan nama file >40 karakter), kartu progress bar (badge `Sisa ~X dtk` rata kanan terlebih dahulu), dan grid dinamis `Mulai Cepat` (`2x2` / `4-col` / `1-col`).
  - Memadatkan toolbar hasil pencarian sehingga tombol kepadatan `Lega` tetap pada baris pertama di `1366x768`.
- **Posisi Toast Notifikasi (`src/ui/mod.rs`)**: Memindahkan anchor toast dari kanan atas (`RIGHT_TOP`) ke kanan bawah (`RIGHT_BOTTOM`) agar tidak menutupi judul halaman sesaat setelah naskah dimuat.
- **Metadata Versi & Installer (`Cargo.toml`, `src/config.rs`, `build.rs`, `installer/jsfs-plus.iss`)**: Seluruh metadata versi diselaraskan ke `5.2.2` / `5.2.2-plus`.

## [plus-v5.2.1] - 2026-12-18

### Security & Reliability Hardening
- **Cloud API (`src/ai/cloud.rs`)**: `Base URL` OpenAI-compatible kini wajib `https://` (kecuali `localhost` / `127.0.0.1`); kunci API Gemini dikirim lewat header `x-goog-api-key`, bukan query string.
- **Konfigurasi (`src/config.rs`)**: `matcher_config.json` ditulis atomik (berkas `.tmp` lalu rename). Impor cadangan/shortlist dibatasi 16 MB.
- **Anti Zip-Bomb**: hasil dekompresi `.docx` dibatasi 32 MB (`src/parser/doc_matcher.rs`); ekstraksi biner pembaruan hanya menerima nama persis dan maksimal 64 MB (`src/engine/updater.rs`).
- **Installer Ollama (`src/engine/ai_ops.rs`)**: diunduh langsung ke disk, dibatalkan dan dihapus bila stream error / ukuran tidak cocok `Content-Length`; installer tidak dijalankan pada unduhan tidak utuh.
- **Parser terisolasi**: `panic = "unwind"` pada profil rilis; parsing PDF/DOCX dibungkus `catch_unwind` sehingga berkas rusak menghasilkan pesan galat, bukan menutup aplikasi.
- **Transparansi TLS (`src/scraper/ojs_deep.rs`, `src/ui/detail_page.rs`)**: jurnal yang diambil via fallback TLS tidak terverifikasi tidak lagi disimpan ke cache dan menampilkan lencana "TLS tidak terverifikasi".

## [plus-v5.2.0] - 2026-12-07

### Added & Improved
- **Audit Kesehatan Naskah Pra-Submit Lokal di RAM (`src/parser/doc_matcher.rs`, `src/ui/detail_page.rs`)**:
  - Menambahkan kartu **Audit Kesehatan Naskah** untuk memeriksa jumlah kata Abstrak (`150` sampai `250` kata), Kata Kunci (`3` sampai `5`), serta total referensi dan rasio referensi tahun `2022` sampai `2026` (`>= 15` dan `>= 80%`).
- **Deteksi APC OJS Diperluas & Preset Cepat Terbit / Garuda Non-SINTA**:
  - Memindai rute `/announcement`, memperluas kamus pola gratis/submission fee, serta menghadirkan preset `Cepat Terbit / Garuda Non-SINTA` dengan pengurutan jadwal terbit terdekat.
- **Pengingat Follow-Up Editor 35+ Hari (`src/ui/dospen_page.rs`)**:
  - Lencana peringatan kuning dan tombol 1-klik **Salin Email Follow-Up Editor (ID/EN)** pada pelacak kiriman berstatus aktif minimal 35 hari.
- **Cek Pembaruan Anti `HTTP 403` & Banner Status (`src/engine/updater.rs`, `src/ui/guide_page.rs`)**:
  - Jalur utama redirect web GitHub & feed `releases.atom` ber-cache memori 15 menit tanpa kuota `api.github.com`, lengkap dengan banner ramah pengguna dan tombol **Buka Rilis**.
- **Perbaikan Visual Minor**:
  - Kolom **Aksi** (termasuk tombol **Web**) kini utuh 100%, input filter lebih lebar (`186.0 px`), panel *Cek Cepat 1 URL OJS* diperlebar ke `326.0 px`, dan jadwal kosong tampil bersih sebagai `Belum terdeteksi`.

## [plus-v5.1.1] - 2026-12-06

### Changed & Improved
- **Sistem Tombol Berhierarki dengan Ikon Vektor (`src/ui/theme.rs` dan seluruh halaman `src/ui/`)**:
  - Tombol utama, ekspor dokumen, ekspor tabel, ekspor paket, sekunder, dan hapus kini dibedakan warna serta ikonnya di seluruh halaman edisi Workstation.
- **Perbaikan Presisi Tabel Hasil hingga 5.000 Jurnal (`src/ui/search_page.rs`)**:
  - Bilah pencarian atas tetap tampil saat hasil muncul, huruf pertama kolom jurnal tidak lagi terpotong, baris tabel lebih lega (`64.0 px`), kolom Aksi diperlebar, input filter `168.0 px`, dan tabel kembali ke baris teratas saat hasil baru dimuat.
- **Jadwal Kosong Lebih Rapi (`src/ui/dospen_page.rs`)**:
  - Perbandingan kandidat menampilkan `Belum terdeteksi` tanpa simbol `- • Next: -`.
## [plus-v5.1.0] - 2026-12-06

### Changed & Improved
- **Pemolesan Estetika UI Modern Tanpa Kotak Bersarang (`src/ui/search_page.rs`)**:
  - Kartu *Mulai Cepat* berdiri langsung di atas kanvas utama dengan spasi `14.0 px`, radius `12.0 px`, garis tepi halus `1.0 px`, serta badge ikon kecil `32 x 32 px` tanpa pita warna tebal.
- **Progressive Disclosure KPI & Fokus Hero Pencarian (`src/ui/search_page.rs`)**:
  - Menyembunyikan baris metrik saat hasil masih kosong agar hero pencarian terpusat di lebar maksimal `880 px`, lalu menampilkan **4 Kartu Metrik Ringkas (KPI Cards)** berukuran angka `18.0 pt` tebal begitu hasil pencarian muncul.
- **Ikon Sidebar Monokrom & Identitas Workstation Presisi (`src/ui/sidebar.rs`)**:
  - Mengubah ikon menu tidak aktif menjadi monokrom netral yang tenang dengan aksen menyala khusus saat aktif atau di-hover, tetap mempertahankan judul `JSFS+ v5.1.0`, titik aksen oranye, dan pill `PLUS` pada header `244 px` / `64 px`.
- **Padding Kartu Konten Lebih Lapang (`src/ui/theme.rs`, `src/ui/filters_page.rs`)**:
  - Menstandarkan `inner_margin` `16.0 px`, sudut membulat `12.0 px`, dan `item_spacing.y = 10.0 px` pada kartu halaman Detail, Shortlist & Dospen, serta Filter Pencarian.

## [plus-v5.0.1] - 2026-11-26

### Fixed & Improved
- **Header Sidebar Padat 2 Baris & Mode Terlipat `64 px` (`src/ui/sidebar.rs`, `src/ui/mod.rs`)**:
  - Baris pertama menampilkan ikon `36 x 36 px` (dengan titik aksen oranye Workstation), judul `JSFS+ v5.0.1`, dan tombol lipat `«` `28 x 28 px` sejajar di tengah vertikal.
  - Baris kedua membentang selebar sidebar menampilkan pill kompak `PLUS` bersanding dengan indikator dan teks status engine utuh (`Built-in Smart` / `Ollama AI`) tanpa terpotong.
  - Mode terlipat (`64 px`) kini menampilkan ikon bersih di atas tombol tile ekspansi `»` `40 x 30 px` (`15 pt`) serta tombol tema footer terpusat.
- **Perbaikan Presisi Multi-Halaman (`src/ui/search_page.rs`, `src/ui/detail_page.rs`, `src/ui/dospen_page.rs`)**:
  - Toolbar Cari Jurnal (`1366x768+`) kini menempatkan 12 kontrol termasuk `↺ Reset` pada 1 baris seragam `26 px`.
  - Header detail jurnal aktif tetap tersemat di atas saat kartu audit digulir, disertai panduan 3 langkah saat kosong.
  - Tombol aksi Bagian A Shortlist & Dospen memakai `TextWrapMode::Extend` agar label tidak pernah tergencet vertikal, dan kolom *Sitasi & Batas Kata* Bagian B bersih tanpa artefak `- •`.

## [plus-v5.0.0] - 2026-11-26

### Added
- **Arsitektur Dual-Track Feature Flag `plus` (`Cargo.toml`, `src/config.rs`, `src/engine/mod.rs`)**:
  - Ruang kerja terisolasi `02-active-dev-plus/` dengan feature `plus` aktif default dan binary `jsfs-plus.exe` (`APP_EDITION = "JSFS+ Workstation"`, `APP_VERSION = "5.0.0-plus"`).
  - Skalabilitas workstation: `MAX_TARGET_COUNT = 5000`, `MAX_HTML_BYTES = 12 MB`, `MAX_STREAM_CONTENT_LENGTH_BYTES = 15 MB`, `SQLITE_CACHE_SIZE_KIB = 131072` (~128 MB), runtime Tokio `4 hingga 16` worker thread, dan hingga `64` worker paralel.
- **Headless Browser Sidecar Anti-Cloudflare & SPA (`src/plus/browser_sidecar.rs`)**:
  - Deteksi otomatis `msedge.exe` / `chrome.exe` / `chromium` terpasang untuk fallback DOM dump saat portal OJS mengembalikan blokir bot `403`/`503` atau halaman SPA kosong berbasis JavaScript, dibatasi maksimal 2 proses paralel.
- **Jembatan OCR PDF Hasil Scan (`src/plus/ocr.rs`)**:
  - Pemulihan otomatis naskah `.pdf` dan PDF kebijakan biaya OJS yang teksnya kurang dari 80 karakter melalui `tesseract` CLI (`PATH`) atau Windows Native WinRT OCR (`Windows.Data.Pdf` + `Windows.Media.Ocr`) dengan degradasi halus tanpa error fatal.
- **Hybrid Semantic Reranker & Citation Velocity (`src/plus/semantic.rs`, `src/models.rs`, `src/ui/detail_page.rs`)**:
  - Proyeksi vektor semantik 256-D Pure Rust (unigram, bigram kata, 3-gram karakter dengan normalisasi L2 + cosine similarity), integrasi opsional Ollama `/api/embeddings` (`nomic-embed-text`, `bge-m3`), serta metrik dampak `cited_by_count` / `works_count` dari OpenAlex.
- **Identitas UI Workstation, Kanal Updater `plus-v*`, Installer & CI/CD Terpisah (`src/ui/`, `src/engine/updater.rs`, `installer/jsfs-plus.iss`, `.github/workflows/release.yml`)**:
  - Badge `Workstation` di sidebar, kartu status fitur Plus pada halaman Pengaturan, pemisahan kanal update `plus-v*` vs `v*`, installer Windows terpisah `JSFS-Plus-windows-x64-setup.exe`, dan workflow GitHub Actions jalur ganda.
