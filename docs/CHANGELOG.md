# Changelog

All notable changes to **JSFS (Journal Scraper For Students)** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [4.18.7] - 2027-01-02

### Security & Reliability (Patch 3)
- Memblokir akses ke alamat lokal dan jaringan privat (SSRF) pada pengambil data, termasuk saat redirect.
- Menambahkan batas dekompresi dan ukuran pada pembaca PDF agar berkas rusak atau berbahaya tidak menghabiskan memori.
- Pembaruan dari dalam aplikasi kini memeriksa tanda tangan Ed25519 pada `SHA256SUMS.txt.sig` beserta nama tag rilis di baris pertama `SHA256SUMS.txt`.
- Rilis `v4.18.6` tetap dapat memperbarui ke `v4.18.7`; setelah itu semua pembaruan wajib bertanda tangan.

## [4.18.6] - 2027-01-02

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

## [4.18.5] - 2027-01-02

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

## [4.18.4] - 2027-01-02

### Fixed & Improved
- **Tabel Hasil Pencarian di Layar Sempit (`src/ui/search_page.rs`, `src/ui/theme.rs`)**: Melebarkan kolom peringkat agar label seperti `S3 / Q2` tidak terpotong di resolusi `1366x768`, menyingkat label bulan jadwal terbit menjadi format ringkas (`Next: Sep`, `Next: bln ini`) dengan teks lengkap di tooltip, serta mengubah tombol `Detail` dan `Web` menjadi tombol ikon rata tengah dengan tooltip pada lebar tabel sempit agar ruang nama jurnal lebih lega.

## [4.18.3] - 2027-01-01

### Fixed & Improved
- **Prioritas Biaya Situs Resmi Jurnal (`src/models.rs`, `src/scraper/ojs_deep.rs`, `src/scraper/dedup.rs`, `src/cache.rs`)**: Biaya publikasi (APC) dari situs resmi jurnal kini selalu mengungguli data direktori DOAJ/OpenAlex dalam urutan merge apa pun; entri cache lama dengan bukti biaya direktori ditandai untuk dicek ulang satu kali saat online sambil tetap tersedia offline.
- **Persistensi Cache & Deteksi APC Lebih Aman (`src/cache.rs`, `src/parser/apc.rs`, `src/parser/doc_matcher.rs`)**: Seluruh jurnal hasil fetch disimpan untuk pencarian offline yang lebih akurat (termasuk ranking relevansi dan parsing peringkat Garuda), serta mencegah panic batas UTF-8 pada karakter khusus di detektor APC dan pencocok naskah.
- **Ketahanan & Kecepatan Crawl OJS (`src/scraper/ojs_deep.rs`, `src/scraper/mod.rs`, `src/scraper/sinta.rs`)**: Pembatasan maksimal 4 jurnal per host secara bersamaan, paralelisasi fetch independen di OJS, *backoff* pada host yang menolak koneksi, penghentian crawl (*Stop*) yang langsung efektif, dan filter SINTA ketat tanpa false-positive perubahan layout.
- **QA & Ekspor (`src/ui/search_page.rs`, `src/ui/detail_page.rs`, `src/parser/month.rs`)**: Menampilkan jumlah jurnal dengan biaya belum diketahui (*unknown fee*), peringatan relevansi rendah, dan pembersihan jadwal terbit pada hasil ekspor.

### Known Backlog
- Jurnal yang hanya ditemukan melalui direktori DOAJ/OpenAlex/Crossref situs webnya belum dibaca langsung pada tahap ini.

## [4.18.2] - 2026-12-20

### Fixed & Improved
- **Layout Responsif `1366x768` & `1090x614` (`src/ui/search_page.rs`)**:
  - Menulis ulang `preset_chip` sebagai widget atomik terukur agar 7+ chip **Rekomendasi Topik Naskah** turun baris rapi di dalam batas Card 1 tanpa memicu *horizontal overflow*.
  - Mengunci lebar maksimum kontainer utama, kartu pencarian, header naskah (pemotongan nama file >40 karakter), kartu progress bar (badge `Sisa ~X dtk` rata kanan terlebih dahulu), dan grid dinamis `Mulai Cepat` (`2x2` / `4-col` / `1-col`).
  - Memadatkan toolbar hasil pencarian sehingga tombol kepadatan `Lega` tetap pada baris pertama di `1366x768`.
- **Posisi Toast Notifikasi (`src/ui/mod.rs`)**: Memindahkan anchor toast dari kanan atas (`RIGHT_TOP`) ke kanan bawah (`RIGHT_BOTTOM`) agar tidak menutupi judul halaman sesaat setelah naskah dimuat.
- **Metadata Versi & Installer (`Cargo.toml`, `src/config.rs`, `build.rs`, `installer/jsfs.iss`)**: Seluruh metadata versi diselaraskan ke `4.18.2`.

## [4.18.1] - 2026-12-18

### Security & Reliability Hardening
- **Cloud API (`src/ai/cloud.rs`)**: `Base URL` OpenAI-compatible kini wajib `https://` (kecuali `localhost` / `127.0.0.1`); kunci API Gemini dikirim lewat header `x-goog-api-key`, bukan query string.
- **Konfigurasi (`src/config.rs`)**: `matcher_config.json` ditulis atomik (berkas `.tmp` lalu rename). Impor cadangan/shortlist dibatasi 16 MB.
- **Anti Zip-Bomb**: hasil dekompresi `.docx` dibatasi 32 MB (`src/parser/doc_matcher.rs`); ekstraksi biner pembaruan hanya menerima nama persis dan maksimal 64 MB (`src/engine/updater.rs`).
- **Installer Ollama (`src/engine/ai_ops.rs`)**: diunduh langsung ke disk, dibatalkan dan dihapus bila stream error / ukuran tidak cocok `Content-Length`; installer tidak dijalankan pada unduhan tidak utuh.
- **Parser terisolasi**: `panic = "unwind"` pada profil rilis; parsing PDF/DOCX dibungkus `catch_unwind` sehingga berkas rusak menghasilkan pesan galat, bukan menutup aplikasi.
- **Transparansi TLS (`src/scraper/ojs_deep.rs`, `src/ui/detail_page.rs`)**: jurnal yang diambil via fallback TLS tidak terverifikasi tidak lagi disimpan ke cache dan menampilkan lencana "TLS tidak terverifikasi".

## [4.18.0] - 2026-12-07

### Added & Improved
- **Audit Kesehatan Naskah Pra-Submit Lokal di RAM (`src/parser/doc_matcher.rs`, `src/ui/detail_page.rs`)**:
  - Menambahkan kartu **Audit Kesehatan Naskah** untuk memeriksa jumlah kata Abstrak (hijau `150` sampai `250` kata, peringatan kuning `> 250`), jumlah Kata Kunci (`3` sampai `5`), serta total referensi dan rasio referensi tahun `2022` sampai `2026` (`>= 15` dan `>= 80%`).
- **Peningkatan Deteksi OJS & Preset Cepat Terbit / Garuda Non-SINTA (`src/scraper/ojs_deep.rs`, `src/parser/apc.rs`, `src/ui/search_page.rs`, `src/engine/search.rs`)**:
  - Menambahkan pemindaian rute `/announcement`, perluasan kamus pola biaya Indonesia & Inggris, preset `Cepat Terbit / Garuda Non-SINTA` di kartu *Mulai Cepat* dan *Preset*, serta pengurutan berdasarkan jadwal terbit terdekat.
- **Pengingat Follow-Up Editor 35+ Hari (`src/ui/dospen_page.rs`)**:
  - Menampilkan lencana peringatan kuning `Sudah 35+ hari: Waktunya Follow-Up` serta tombol 1-klik **Salin Email Follow-Up Editor (ID/EN)** pada status `Submitted` dan `Under Review`.
- **Cek Pembaruan Bebas Rate Limit `HTTP 403` (`src/engine/updater.rs`, `src/ui/guide_page.rs`)**:
  - Mengutamakan pengecekan redirect web GitHub (`releases/latest` dan `releases.atom`) dengan cache memori 15 menit serta pesan ramah dan tombol **Buka Rilis**.
- **Perbaikan Detail Visual Minor**:
  - Penambahan cadangan jarak antarkolom tabel agar tombol **Web** pada kolom **Aksi** tampil utuh, pelebaran input filter (`186.0 px`), pelebaran panel kiri *Cek Cepat 1 URL OJS* ke `326.0 px`, dan penghapusan simbol `-` tunggal pada jadwal kosong di Shortlist.

## [4.17.1] - 2026-12-06

### Changed & Improved
- **Sistem Tombol Berhierarki dengan Ikon Vektor Kontekstual (`src/ui/theme.rs` dan seluruh halaman `src/ui/`)**:
  - Menambahkan 6 varian tombol terstandar (utama biru, ekspor dokumen biru, ekspor tabel hijau, ekspor paket indigo, sekunder netral, dan hapus yang berubah merah saat disorot) berikon `13 x 13 px` dengan jarak `6.0 px` dari teks, lalu menerapkannya pada halaman Cari Jurnal, Detail, Shortlist dan Dospen, Riwayat, Filter, Match Engine, Pengaturan, dan Panduan.
- **Perbaikan Presisi Tabel Hasil (`src/ui/search_page.rs`)**:
  - Bilah input pencarian tetap tampil di atas 4 kartu KPI saat hasil muncul, padding kiri kolom pertama dan jarak atas tabel ditambah agar huruf pertama tidak terpotong, tinggi baris diperlega ke `64.0 px` (`44.0 px` mode padat), kolom Aksi diperlebar, input filter nama diperlebar ke `168.0 px`, dan tabel otomatis kembali ke baris teratas saat hasil baru dimuat.
  - Menghilangkan duplikasi nama jurnal pada baris penerbit serta merapikan pemisah.
- **Perapian Halaman Shortlist dan Dospen (`src/ui/dospen_page.rs`)**:
  - Jadwal kosong kini tampil sebagai `Belum terdeteksi` tanpa simbol `- • Next: -`.
## [4.17.0] - 2026-12-06

### Changed & Improved
- **Pemolesan Visual UI Modern & Penghapusan Kotak Bersarang (`src/ui/search_page.rs`)**:
  - Menghilangkan kartu pembungkus luar di area *Mulai Cepat* sehingga judul dan ketiga kartu aksi berdiri langsung di atas kanvas utama dengan spasi antar-kartu `14.0 px`, sudut `12.0 px`, garis tepi halus `1.0 px`, serta badge ikon vektor kecil `32 x 32 px` di sudut kiri atas kartu.
- **Progressive Disclosure KPI & Fokus Pencarian Terpusat (`src/ui/search_page.rs`)**:
  - Menyembunyikan strip KPI saat daftar hasil masih kosong sambil memusatkan hero pencarian pada lebar optimal `max-width: 880 px`. Ketika hasil tersedia (`total_jurnal > 0`), statistik tampil sebagai **4 Kartu Metrik Ringkas (KPI Cards)** dengan angka `18.0 pt` tebal.
- **Ikon Sidebar Monokrom yang Tenang (`src/ui/sidebar.rs`)**:
  - Mengganti warna-warni solid ikon tidak aktif menjadi tampilan monokrom netral yang tenang, dan hanya menyalakan warna aksen utama pada menu yang aktif atau di-hover sambil menjaga proporsi presisi header `244 px` / `64 px`.
- **Tipografi & Ruang Bernapas Kartu Lebih Lapang (`src/ui/theme.rs`, `src/ui/filters_page.rs`)**:
  - Meningkatkan `inner_margin` kartu utama menjadi `16.0 px`, radius sudut `12.0 px`, dan jarak vertikal `10.0 px` di seluruh workspace (`detail_page.rs`, `dospen_page.rs`, `filters_page.rs`).

## [4.16.3] - 2026-11-26

### Fixed & Improved
- **Redesain Header Sidebar Terbuka (`244 px`) & Mode Terlipat (`64 px`) (`src/ui/sidebar.rs`, `src/ui/mod.rs`)**:
  - Merapatkan header mode terbuka menjadi 2 baris simetris (ikon `36 x 36 px` + versi `JSFS v4.16.3` + tombol lipat `«` `28 x 28 px` pada baris pertama, serta strip status engine penuh tanpa terpotong pada baris kedua di atas garis pemisah tipis).
  - Menetapkan lebar mode terlipat ke `64 px` dengan ikon `36 x 36 px` bersih di atas dan tombol ekspansi `»` berukuran `40 x 30 px` (`15 pt`) beserta footer tema ikon terpusat simetris.
- **Perbaikan Tata Letak Multi-Halaman Zero-Clipping (`src/ui/search_page.rs`, `src/ui/detail_page.rs`, `src/ui/dospen_page.rs`)**:
  - Merapatkan jarak dan lebar kontrol toolbar Cari Jurnal (`item_spacing [5, 6]`, tinggi seragam `26 px`) agar seluruh 12 tombol termasuk `↺ Reset` sejajar rapi dalam 1 baris pada layar `1366x768` ke atas.
  - Menyematkan (*pinned*) kartu header jurnal aktif dan tombol aksi cepat (`Buka Web`, `Salin Link`, `☆ Simpan`, `Cari Mirip`, `Salin 5 Referensi`) di bagian atas halaman Detail Jurnal & Persiapan Submit serta menambahkan panduan 3 langkah saat belum ada jurnal yang dipilih.
  - Mencegah penumpukan teks tombol secara vertikal pada Bagian A Shortlist & Dospen dengan `TextWrapMode::Extend` serta membersihkan kolom *Sitasi & Batas Kata* pada Bagian B agar menampilkan `Belum terdeteksi di OJS` tanpa simbol `- •`.

## [4.16.2] - 2026-11-26

### Added & Improved
- **Kapasitas Crawler 4 MB, TLS Adaptif & Ekstraksi Biaya PDF (`src/config.rs`, `src/scraper/mod.rs`, `src/scraper/ojs_deep.rs`, `src/parser/apc.rs`)**:
  - Perluasan batas baca HTML ke `4 MB` (`MAX_HTML_BYTES`) serta batas stream ke `5 MB` (`MAX_STREAM_CONTENT_LENGTH_BYTES`), cache SQLite WAL `16 MB` (`SQLITE_CACHE_SIZE_KIB = 16000`), dan paralelisasi sub-halaman kunci OJS (`join_all`).
  - Verifikasi sertifikat TLS ketat secara default dengan fallback otomatis satu kali pada sertifikat SSL kampus bermasalah beserta catatan transparansi di detail jurnal.
  - Rentang sanitasi APC diperluas (`Rp 25.000` hingga `Rp 25.000.000`) dengan ambang kepercayaan konteks minimal `Medium` di rentang ekstrem, serta ekstraksi teks biaya dari tautan dokumen `.pdf` OJS (< 3 MB).
- **Kamus Sinonim Akademik, Dedup Fuzzy & Deteksi Sitasi Lintas Gaya (`src/parser/doc_matcher.rs`, `src/scraper/dedup.rs`, `src/models.rs`)**:
  - Penambahan klaster istilah akademik dwibahasa ID-EN (*perancangan/design*, *tatalaksana/manajemen*, *sentimen/opini*, *keperawatan/nursing*, *akuntansi/accounting*, dll.) dan aturan normalisasi kata dasar tak beraturan.
  - Penggabungan *fuzzy cross-source* menggunakan kemiripan token judul (`>= 85%`) disertai transfer metadata lengkap antar-portal.
  - Deteksi gaya sitasi naskah diperluas mencakup **Vancouver (Numeric)** dan **Chicago / Turabian** selain **IEEE** dan **APA**.
- **Self-Updater Unix Penuh & Build macOS Intel (`src/engine/updater.rs`, `.github/workflows/release.yml`)**:
  - Dukungan penuh penggantian biner otomatis (`tar -xzf`, `chmod 0o755`, atomic `rename`, restart otomatis) di Linux & macOS dengan fallback browser aman, serta target rilis **macOS Intel (`x86_64`)** berdampingan dengan Apple Silicon.

## [4.16.1] - 2026-11-25

### Fixed
- **Responsivitas Adaptif Layar & Zero-Clipping UI (`src/main.rs`, `src/ui/`)**:
  - Penyesuaian ukuran jendela minimum ke `[820.0, 500.0]` dan batas area kerja monitor aktif (`DPI scaling` 125%/150% pada laptop 1366x768) dengan tata letak adaptif agar kontrol, header, dan sidebar tampil utuh tanpa terpotong.

## [4.16.0] - 2026-11-25

### Changed
- **Refaktorisasi Ringan & Optimasi Memori Startup (`src/config.rs`, `src/models.rs`, `src/engine/mod.rs`, `src/ui/theme.rs`)**:
  - Memusatkan helper JSON (`load_json_or_default`, `save_json_pretty`), utilitas `is_dir_writable`, fungsi warna badge UI bersama (`apc_badge_colors`, `match_badge_colors`, `activity_badge_colors`), serta batas karakter UTF-8 standar (`floor_char_boundary`, `ceil_char_boundary`).
  - Menghilangkan alokasi string berulang pada `apc_category`, `sinta_rank_num`, dan pemeriksaan gaya sitasi, serta membatasi worker thread Tokio startup (`2 hingga 4` thread) agar konsumsi RAM tetap hemat di bawah `120 MB`.
- **Dukungan Lintas Platform: Windows 64/32-bit, Linux & macOS (`Cargo.toml`, `build.rs`, `src/main.rs`, `src/engine/updater.rs`, `.github/workflows/release.yml`)**:
  - Mengisolasi `winres` di bawah `[target.'cfg(windows)'.build-dependencies]` dan menyematkan ikon/manifes Windows hanya saat target OS adalah Windows.
  - Mengisolasi subsistem Windows dan dialog error Win32 di `src/main.rs`, dengan fallback log `eprintln!` yang bersih di Linux/macOS.
  - Mengisolasi mekanisme pembaruan `.exe` / `.old` / `setup.exe` khusus Windows, serta menyediakan verifikasi `SHA256SUMS.txt` untuk arsip Linux/macOS dan fallback browser aman pada target Unix.
  - Memperbarui workflow GitHub Actions multi-platform (`build-windows`, `build-linux`, `build-macos`, dan `publish-release` dengan `SHA256SUMS.txt` terpadu).

## [4.15.0] - 2026-11-25

### Added
- **Turnaround Time & Jadwal Terbit Estimator (`src/scraper/ojs_deep.rs`, `src/parser/heuristics.rs`, `src/ui/detail_page.rs`)**:
  - Mengekstrak riwayat tanggal artikel (*Received/Submitted*, *Accepted*, *Published*) dari OJS dan Crossref untuk menghitung rata-rata durasi tunggu publikasi yang ramah mahasiswa (misal `Sekitar 2,5 Bulan (75 Hari)`).
- **In-App Self-Updater dengan Verifikasi SHA-256 (`src/engine/updater.rs`, `src/ui/mod.rs`)**:
  - Pembaruan 1-klik asinkron dari GitHub Releases dengan verifikasi hash SHA-256 pure-Rust terhadap `SHA256SUMS.txt` sebelum mengganti biner aktif atau menjalankan installer fallback.
- **Paket Kurasi Dospen `.jsfs-list` & Ringkasan HTML (`src/config.rs`, `src/ui/dospen_page.rs`, `src/ui/state.rs`)**:
  - Ekspor dan impor daftar kandidat kurasi portabel `.jsfs-list` serta pembuatan laporan ringkas HTML responsif siap kirim ke dosen pembimbing melalui WhatsApp atau email.

## [4.14.1] - 2026-11-19

### Added
- **Optimasi Performa Puncak dan Slow Host Deprioritization (`src/scraper/mod.rs`)**:
  - Pelacakan latensi respons per domain OJS untuk memprioritaskan server kampus yang responsif dan mendeprioritaskan domain lambat ke antrean sekunder.
- **Auto Query Expansion Saat Hasil Pencarian Minim (`src/parser/heuristics.rs`, `src/ui/search_page.rs`)**:
  - Rekomendasi kueri alternatif bilingual, penyesuaian kata dasar, dan perluasan bidang saat hasil pencarian kurang dari 5 jurnal dengan tombol aksi 1 klik.
- **Deteksi Gaya Sitasi Naskah Dominan APA vs IEEE (`src/parser/doc_matcher.rs`, `src/models.rs`, `src/ui/detail_page.rs`)**:
  - Pindai otomatis pola sitasi naskah (numerik IEEE vs nama tahun APA) dengan komparasi kesesuaian gaya penulisan pada jurnal target.
- **Salin 5 Referensi Terbaru Jurnal Target (`src/scraper/international.rs`, `src/ui/detail_page.rs`)**:
  - Tombol 1 klik untuk menyalin 5 referensi artikel terbaru jurnal sasaran ke clipboard dalam format sitasi standar untuk memperkuat daftar pustaka naskah.
- **Suite Pengujian Ekstrem 100 Skenario (`tests/stress_test_100x.rs`)**:
  - Uji otomatis 100 skenario mencakup 60 variasi 15 bidang keilmuan, 25 uji skala besar 10 hingga 1.000 jurnal, dan 15 skenario ketahanan parser OJS.

---

## [4.14.0] - 2026-11-19

### Added
- **Fallback XML OAI-PMH dan Web Feed Atom RSS (`src/scraper/ojs_deep.rs`)**:
  - Ekstraksi metadata artikel dan tahun aktif terbit melalui endpoint standar OAI-PMH dan Atom Feed saat HTML OJS kustom tidak menyediakan arsip standar.
- **Triangulasi Metadata ISSN Lintas Sumber (`src/scraper/international.rs`)**:
  - Validasi metadata jurnal berstatus Proteksi Bot menggunakan OpenAlex, DOAJ, dan Crossref untuk melengkapi data frekuensi, reputasi, dan status publikasi.
- **HTTP Conditional Caching ETag dan Last Modified (`src/cache.rs`)**:
  - Efisiensi bandwidth dan percepatan penelusuran ulang dengan pemanfaatan header HTTP 304 Not Modified.
- **Bilingual Stemmer ID EN dan Bigram BM25 Matcher (`src/parser/heuristics.rs`, `src/engine/search.rs`)**:
  - Pencocokan topik naskah dwibahasa (Indonesia dan Inggris) menggunakan analisis imbuhan kata dasar serta frasa 2 kata (*bigram*) untuk akurasi rekomendasi yang lebih tajam.
- **Skor Konfidensi APC Context Window (`src/parser/apc.rs`)**:
  - Penilaian tingkat keyakinan biaya publikasi berdasarkan konteks paragraf OJS dan pencegahan jebakan biaya cetak fisik (*print fee decoy*).
- **Deteksi Ketidaksinkronan Jurnal dan Potensi Hijacked (`src/models.rs`, `src/scraper/ojs_deep.rs`, `src/ui/detail_page.rs`)**:
  - Peringatan dini etika dan integritas jurnal apabila nama domain atau metadata terdaftar berbeda secara signifikan dari identitas resmi pangkalan data.

---

## [4.13.1] - 2026-11-18

### Added
- **Validasi PDF Scan Ramah Mahasiswa (`src/engine/manuscript.rs`, `src/parser/doc_matcher.rs`)**:
  - Deteksi otomatis berkas PDF tanpa lapisan teks (hasil scan foto atau halaman kosong) dengan pesan galat edukatif agar mahasiswa mengunggah berkas Word docx asli.
  - Penambahan unit test verifikasi penolakan PDF kosong atau scan di modul engine manuscript.

### Changed
- **Tinggi Jendela Minimum Fleksibel 1366x768 (`src/main.rs`)**:
  - Penyesuaian batas ukuran minimum jendela menjadi 900x520 piksel agar pas di atas Windows Taskbar pada laptop 14 inci beresolusi 1366x768 dengan Windows Display Scaling 125%.
- **Panduan Windows SmartScreen pada Dokumentasi (`README.md`)**:
  - Penambahan petunjuk praktis 2 baris bagi pengguna baru untuk melanjutkan pembukaan aplikasi saat dialog proteksi awal Windows Defender SmartScreen muncul.

---

## [4.13.0] - 2026-11-17

### Added
- **Dukungan Penuh Arsitektur Windows 32-bit (`.cargo/config.toml`, `.github/workflows/release.yml`)**:
  - Penambahan target resmi `i686-pc-windows-msvc` dengan kompilasi statis CRT `+crt-static` berdampingan dengan 64-bit `x86_64-pc-windows-msvc`.
  - Pembuatan paket portabel resmi `JSFS-windows-x86-portable.zip` lengkap dengan berkas panduan `README-32bit.txt` untuk pengguna Windows 10 dan 11 32-bit.
  - Alokasi memori sangat hemat pada perangkat 32-bit dengan penggunaan RAM sekitar 107 MB saat antarmuka aktif.

---

## [4.12.1] - 2026-11-17

### Fixed
- **Persistensi Permanen Favorit Shortlist (`src/config.rs`, `src/ui/state.rs`, `src/ui/mod.rs`, `src/ui/settings_page.rs`)**:
  - Menyimpan seluruh item jurnal bertanda bintang `★` ke `.cache/saved_shortlist.json` secara instan setiap kali bintang diklik di tabel pencarian, halaman detail, maupun pembanding shortlist.
  - Memuat otomatis data shortlist saat aplikasi pertama kali dibuka (*cold start*), sehingga badge menu `3. Shortlist & Dospen` dan daftar kandidat langsung terisi tanpa harus mengulang pencarian.
  - Mengintegrasikan item shortlist tersimpan ke dalam cadangan data lokal `JsfsBackupBundle` pada menu Pengaturan.

---

## [4.12.0] - 2026-11-17

### Added
- **Kartu Aksi Cepat Beranda Kosong (*Quick-Start Onboarding Cards*) (`src/ui/search_page.rs`)**:
  - Menampilkan 3 kartu panduan pemula saat hasil pencarian masih kosong: **Target Skripsi S1 (SINTA 3-5)**, **Cari Jurnal Gratis (Rp 0)**, dan **Unggah Naskah Word / PDF**.
- **Pemandu Lanjut Otomatis Setelah Unggah Naskah (*Post-Upload Action Bar*) (`src/ui/search_page.rs`)**:
  - Tombol 1-klik **Cari Jurnal Cocok Sekarang** di dalam kartu naskah untuk langsung mengisi kata kunci topik naskah teratas dan menjalankan pencarian instan.
- **Penanda Jurnal Pernah Dilihat (*Visited Indicator*) (`src/ui/search_page.rs`, `src/ui/state.rs`)**:
  - Menandai jurnal yang sudah pernah dibuka halaman detailnya dengan badge abu-abu halus `[Dilihat]` agar pengguna tidak mengulang evaluasi jurnal yang sama.
- **Toggle Kepadatan Baris Tabel (*Table Density Toggle*) (`src/ui/search_page.rs`, `src/ui/state.rs`)**:
  - Pilihan mode **Padat (Compact)** untuk efisiensi layar laptop dan **Lega (Spacious)** untuk kenyamanan membaca.
- **Pintasan Keyboard Global (*Productivity Shortcuts*) (`src/ui/mod.rs`, `src/ui/search_page.rs`)**:
  - `Ctrl+K`: Langsung fokus ke kolom input pencarian utama.
  - `Esc`: Membersihkan pencarian atau menutup dialog/modal yang aktif.
  - `Ctrl+E`: Membuka file ekspor Excel terakhir yang dihasilkan.
- **Pencegah Submisi Ganda (*Double-Submission Ethics Guard*) (`src/ui/dospen_page.rs`)**:
  - Banner peringatan etika publikasi COPE (*Committee on Publication Ethics*) jika terdeteksi lebih dari 1 jurnal berstatus *Submitted* atau *Under Review* secara bersamaan.
- **Generator Dokumen Word OOXML Resmi (.docx) (`src/exporter/docx_writer.rs`, `src/ui/dospen_page.rs`, `src/engine/file_ops.rs`)**:
  - **Matriks Revisi Reviewer (.docx)**: Template respon komentar reviewer dan revisi naskah yang muncul otomatis ketika jurnal berstatus *Revision*.
  - **Lembar Persetujuan Dosen Pembimbing (.docx)**: Dokumen formal pengajuan publikasi skripsi/tesis lengkap dengan tanda tangan persetujuan dosbing.
- **Filter Pencarian & Hapus Riwayat Sesi (`src/ui/history_page.rs`, `src/cache.rs`)**:
  - Kolom pencarian instan riwayat penelusuran dan tombol hapus per sesi riwayat.
- **Cadangan & Pemulihan Data Lokal (*Backup & Restore*) (`src/config.rs`, `src/ui/settings_page.rs`)**:
  - Fitur ekspor dan impor seluruh konfigurasi lokal, riwayat pencarian, submission tracker, dan shortlist favorit ke dalam satu berkas `.json`.

---

## [4.11.1] - 2026-11-17

### Improved
- **Alur Kerja Bernomor di Sidebar & Label Ramah Pemula (`src/ui/i18n.rs`, `src/ui/sidebar.rs`, `src/ui/search_page.rs`, `src/ui/detail_page.rs`)**:
  - Menomori 3 menu utama alur kerja di sidebar: **`1. Cari Jurnal`**, **`2. Detail & Naskah`**, dan **`3. Shortlist & Dospen`**.
  - Menyederhanakan istilah teknis: *Biaya Publikasi* menggantikan *APC*, *Kecocokan Topik Naskah* menggantikan istilah rumus teknis.
  - Menambahkan badge **`Otomatis Aktif`** pada Match Engine untuk memperjelas bahwa pencocokan BM25 berjalan langsung tanpa perlu konfigurasi AI eksternal.
  - Kartu panduan kandidat tunggal di tab Shortlist saat baru 1 jurnal yang ditandai bintang `★`.
  - Meringkas badge APC panjang pada tabel menjadi `Proteksi Bot` dan `Cek Web OJS` agar bebas terpotong pada resolusi kompak.

---

## [4.11.0] - 2026-11-16

### Added
- **Pemeriksa Pembaruan GitHub Otomatis di Latar Belakang (`src/engine/updater.rs`, `src/main.rs`, `src/ui/mod.rs`)**:
  - Pengecekan versi rilis terbaru GitHub secara aman dan asinkron di latar belakang (*panic-safe*) dengan notifikasi popup unobtrusive dan dialog native Windows jika terjadi kendala startup.
- **Menu Klik-Kanan Baris Tabel (*Context Menu*) (`src/ui/search_page.rs`)**:
  - Klik kanan pada baris jurnal mana saja untuk langsung menyalin Nama, URL, ISSN, atau membuka website OJS.
- **Tombol Reset Filter Cepat (`src/ui/search_page.rs`, `src/ui/state.rs`)**:
  - Tombol 1-klik untuk mengembalikan seluruh filter pencarian ke pengaturan standar.

### Improved
- **Lebar Kolom Adaptif & Horizontal Scroll Guard (`src/ui/search_page.rs`, `src/main.rs`)**:
  - Perhitungan lebar kolom adaptif berdasarkan lebar jendela yang tersedia (`table_w < 880.0 px`) untuk layar laptop 1366×768 dengan Windows scaling 125%.
  - Pembungkus `egui::ScrollArea::horizontal()` mencegah kolom aksi kanan terpotong pada ukuran layar sekecil apa pun.
  - Penyesuaian ukuran jendela minimum menjadi `860 × 600 px`.

---

## [4.10.0] - 2026-11-16

### Added
- **Bilingual Plagiarism / Similarity Threshold Extractor (`src/models.rs`, `src/parser/heuristics.rs`, `src/scraper/ojs_deep.rs`, `src/scraper/dedup.rs`, `src/ui/detail_page.rs`, `src/ui/dospen_page.rs`, `src/exporter/bundle.rs`)**:
  - Added `max_similarity_pct: Option<u8>` to `JournalRecord` and `UiJournalItem`, extracted via `extract_max_similarity_pct` (`1..=50%`, ignoring VAT/discount percentages) from already-fetched OJS pages.
  - Surfaced `Batas Similarity / Turnitin` in `Detail & Persiapan` (Readiness checklist & Guidelines card), `Shortlist & Dospen` comparison table, and `Ringkasan_Aturan_Jurnal_*.txt` inside `.zip` bundles.
- **Quick "Open Submit / CFP Only" Filter (`src/models.rs`, `src/ui/state.rs`, `src/engine/search.rs`, `src/ui/filters_page.rs`, `src/ui/search_page.rs`)**:
  - Added `only_open_submission: bool` to `FilterSettings` and `SearchParams`, enforced in `apply_strict_filters` (`submission_open == Some(true)`), live table filtering, `filters.summary_text()` count display, **Filter Lanjutan**, the **Preset** dropdown, and micro `Open Submit` / `Tutup` table badges.

---

## [4.9.1] - 2026-11-16

### Added
- **Multi-Manuscript Switcher (`src/config.rs`, `src/ui/detail_page.rs`, `src/ui/mod.rs`)**:
  - Persisted metadata for up to 5 recently loaded manuscripts in `.cache/saved_manuscripts.json` and added the **Koleksi Naskah Saya** card in `Detail & Persiapan` for one-click manuscript switching.

### Improved
- **Clean Toolbar, Left-Aligned Table Column 1 & Streamlined Export Card (`src/ui/search_page.rs`, `src/ui/detail_page.rs`)**:
  - Moved the local SQLite **Offline** toggle into the `Preset` dropdown and removed the standalone `Offline` pill button from row 2.
  - Adjusted `TableBuilder` width calculation (`available_width() - 16.0`) and switched column 1 (`Jurnal & Penerbit`) to left-aligned `ui.vertical` truncation so titles never clip on the left edge.
  - Consolidated the 6 template copy buttons in Card 3 into one template selector `ComboBox` + **Salin Teks** button, and showed muted `Belum terdata` / `Not recorded` fallbacks for empty editor email or phone fields.

---

## [4.9.0] - 2026-11-16

### Added
- **Dedicated Sidebar Workspaces (`src/ui/detail_page.rs`, `src/ui/dospen_page.rs`, `src/ui/sidebar.rs`, `src/ui/i18n.rs`)**:
  - Replaced modal popups with two spacious sidebar tabs below Search: **Detail & Persiapan** (with **Quick 1-URL OJS Analyzer** and Recent Inspected list) and **Shortlist & Dospen** (side-by-side comparison, Advisor Brief generator, and Submission Tracker).
- **Native OOXML `.docx` & Calendar `.ics` Generators (`src/exporter/docx_writer.rs`, `src/exporter/calendar.rs`, `src/exporter/bundle.rs`)**:
  - Generated editable Word `.docx` files for Cover Letters and Originality Statements (bundled inside the 1-click `.zip` package alongside rules summary), plus `.ics` submission calendar reminders.
- **Editor-in-Chief Extraction, Live USD/IDR Rate & Citation Density Check (`src/parser/heuristics.rs`, `src/parser/doc_matcher.rs`, `src/engine/file_ops.rs`, `src/ui/settings_page.rs`)**:
  - Extracted OJS `editor_in_chief` names for personalized Cover Letters/emails, flagged long manuscript paragraphs (`> 70` words) missing citations, and added on-demand live USD/IDR exchange rate fetching in Settings.

---

## [4.8.1] - 2026-11-15

### Improved
- **Compact Detail Modal & Left-Aligned Table Column 1 (`src/ui/detail_modal.rs`, `src/ui/search_page.rs`)**:
  - Shortened the header match badge to `"Match XX%"` so header badges remain neatly aligned on a single line.
  - Moved template letter/email buttons (`Cover Letter (ID/EN)`, `Surat Keaslian`, `Email Editor (ID/EN)`) into a dedicated card inside the modal `ScrollArea` and restored a clean 4-button footer (`Salin Draf WA`, `Paket Pengajuan (.zip)`, `Cari Jurnal Mirip`, `Buka Web OJS`).
  - Anchored column 1 (`Jurnal & Penerbit`) in `search_page.rs` strictly left-to-right (`allocate_ui_with_layout(..., Align::Min)` + explicit `inner_w`) to eliminate left-edge text clipping.

---

## [4.8.0] - 2026-11-15

### Added
- **Crossref Journals API Integration (`src/scraper/international.rs`, `src/engine/search.rs`)**:
  - Added concurrent **Crossref Journals API** search alongside OpenAlex and DOAJ using polite User-Agent `JSFS-Academic-Research-Tool/4.8.0 (mailto:research@jsfs.local)` and ISSN/title deduplication.

### Improved
- **Indonesian/International APC Accuracy & OJS Home Normalization (`src/parser/apc.rs`, `src/scraper/dedup.rs`, `src/scraper/ojs_deep.rs`)**:
  - Separated `Article Submission Charge: 0.00 (IDR)` from `Article Publication Charge`, parsed post-`=` tax totals (`IDR 2,000,000 (+tax 11%) = IDR 2,220,000,-`), and ignored withdrawal/retraction penalty fines (`US$1000`, `penarikan naskah`).
  - Enforced Paid OJS evidence priority over Free metadata (e.g., DOAJ `Rp 0`) during cross-source merge, normalized saved `website_url` values to the OJS home root via `normalize_journal_home_url`, and added automatic HTTP `404` root fallback.
- **Filter Cards Spacing (`src/ui/filters_page.rs`, `src/ui/detail_modal.rs`)**:
  - Increased filter card padding/spacing (`14.0 px`) with concise muted card descriptions and unified vertical spacing across sections.

---

## [4.7.0] - 2026-11-15

### Added
- **Anti-Block Shield & OJS 2->3 Redirect Detector (`src/scraper/mod.rs`, `src/scraper/ojs_deep.rs`, `src/parser/heuristics.rs`)**:
  - Added per-host rate limiting with random jitter, browser User-Agent rotation (*Mode Bot Akademik Sopan*), automatic OJS 2->3 redirect detection, Cloudflare `403`/`503` protection flagging, and `2 MB` streaming abort guards.
- **Academic Integrity & Extra Indexing (`src/parser/heuristics.rs`, `src/models.rs`)**:
  - Added pure ISO 3297 ISSN Modulo-11 checksum validation, cloned/suspicious domain checks, `Readiness` scoring (`0-100%`), and extra index detection (DOAJ, Scopus, Copernicus, Google Scholar, Crossref).
- **Smart Cache Hit, Author Profile & 1-Click Submission Bundle (`src/engine/search.rs`, `src/exporter/bundle.rs`, `src/ui/settings_page.rs`)**:
  - Reused fresh incomplete/cached metadata during Phase 2 deep crawl, added persistent **Profil Penulis** (`name`, `affiliation`, `email`, `orcid`, `study_program`), originality statement generator, and 1-click `.zip` submission bundle export.

---

## [4.6.0] - 2026-11-15

### Added
- **Multi-Topic Manuscript Chips (`src/models.rs`, `src/engine/manuscript.rs`, `src/parser/doc_matcher.rs`, `src/ui/search_page.rs`)**:
  - Added `recommended_topics: Vec<String>` extracted via `extract_recommended_topics` (and helper `push_topic_chip`) into clickable short 1-2 word topic chips alongside a **Gunakan Semua Topik / Use All Topics** action.
- **Submission Status (CFP), Follow-Up Editor & Graduation Target Lead-Time (`src/parser/heuristics.rs`, `src/scraper/ojs_deep.rs`, `src/exporter/templates.rs`, `src/ui/detail_modal.rs`)**:
  - Added `submission_open: Option<bool>` detected via `extract_submission_open` inside `ojs_deep::absorb_page`, surfaced as `Open Submit / CFP` or `Registrasi Tutup` badges and rows in `detail_modal.rs`.
  - Added `generate_followup_email` in `templates.rs` with one-click **Follow-Up (ID)** and **Follow-Up (EN)** copy actions in the Submission Tracker, plus **Saran Target Wisuda** lead-time guidance.

### Improved
- **Anti-Overflow Home Header & Dynamic Table Width (`src/ui/search_page.rs`)**:
  - Constrained KPI strip (`render_kpi_strip`) and card widths to `ui.available_width()`, switched Baris 1 to flexible `right_to_left` layout, moved **Preset** and saved **Profil** controls into compact dropdowns (`ComboBox`), and sized the primary table column dynamically (`col0_w = (table_w - fixed_w).max(220.0)`) so all 6 table columns stay visible without right-edge clipping.

---

## [4.5.0] - 2026-11-15

### Added
- **Author Guidelines, Pre-Flight Fit Check & Cite-to-Target (`src/parser/heuristics.rs`, `src/parser/doc_matcher.rs`, `src/scraper/ojs_deep.rs`, `src/models.rs`)**:
  - Extracted journal citation style (`APA`, `IEEE`, `Chicago`, `Vancouver`, `Harvard`, `MLA`) and manuscript word-count limits (`word_limit`) directly from crawled OJS pages without extra HTTP requests.
  - Added `check_manuscript_word_fit` (`FitStatus`) to validate uploaded manuscript length against each journal's requirements, plus Cite-to-Target matching against bibliography references.
- **Auto-Fill Submission Templates (`src/exporter/templates.rs`, `src/ui/detail_modal.rs`)**:
  - Added one-click generators for formal **Cover Letters**, **Pre-Submission Inquiry Emails**, and supervisor briefs (**Dosbing Brief**) auto-filled from loaded manuscript metadata.
- **Side-by-Side Shortlist Compare Modal (`src/ui/compare_modal.rs`, `src/ui/search_page.rs`)**:
  - Added an interactive comparison modal (`2..=4` ★ shortlisted journals) comparing accreditation tier, APC, match score, turnaround speed, activity year, citation style, word limit, and submission fit side-by-side.

---

## [4.4.2] - 2026-11-15

### Added
- **Unified Single Currency Display IDR / USD (`src/ui/i18n.rs`, `src/ui/settings_page.rs`, `src/parser/apc.rs`, `src/ui/search_page.rs`)**:
  - Added `DisplayCurrency { Id/Idr, Usd }` in `AppSettings` (defaulting to IDR) with live switching in **Settings** and unified IDR/USD conversion across the results table, detail modal, and exports.

### Improved
- **Clean Toolbar & Fixed-Width Table Columns (`src/ui/search_page.rs`, `src/ui/mod.rs`)**:
  - Hid verbose technical log bar clutter from the main search workspace and stabilized table column sizing.

---

## [4.4.1] - 2026-11-15

### Improved
- **Table Row Height, APC Badge Labels & Toast Clarity (`src/ui/search_page.rs`, `src/ui/mod.rs`)**:
  - Raised `TableBuilder` row height and vertical cell spacing so two-line journal/schedule text never clips at the bottom, shortened the free Diamond OA label to `"Gratis (Diamond $0)"`, simplified the top preset strip, and refined toast notifications.
  - Enhanced smart manuscript keyword extraction for cleaner initial search topic suggestions.

---

## [4.4.0] - 2026-11-15

### Added
- **Research Productivity Suite (Zero-Bloat / On-Demand)**:
  - **Turnaround & Risk Heuristics (`src/parser/heuristics.rs`, `src/scraper/ojs_deep.rs`)**: Added review turnaround estimation (`turnaround_weeks` / `turnaround_label`), article language & template URL detection, and predatory/hijacked journal risk evaluation (`evaluate_journal_risk`).
  - **Zotero & Mendeley Citation Exporter (`src/exporter/citation.rs`, `src/ui/history_page.rs`)**: Added standard RIS (`.ris`) and BibTeX (`.bib`) export (`format_ris` and BibTeX formatter).
  - **Submission Tracker, Search Profiles & Cache Offline Browser (`src/cache.rs`, `src/ui/state.rs`, `src/ui/detail_modal.rs`, `src/ui/history_page.rs`)**: Added local submission status tracking (`Belum Dikirim` -> `Submitted` -> `Review` -> `Accepted`), reusable search + filter profiles, and instant offline browsing of cached journals (`search_cached_journals`).

---

## [4.3.0] - 2026-11-15

### Added
- **Official International Q1-Q4 Discovery via OpenAlex & DOAJ (`src/scraper/international.rs`, `src/models.rs`, `src/engine/search.rs`)**:
  - Added open REST integrations for **OpenAlex Sources API** (with polite-pool `User-Agent`) and **DOAJ Journals API** with zero Cloudflare blocking.
  - Added `quartile` (`Q1`-`Q4` mapped from `2yr_mean_citedness`, `h_index`, and DOAJ status), `is_international`, Diamond OA detection (`Gratis (Diamond OA • $0)`), configurable USD-to-IDR conversion (`$150 (~Rp 2,5 jt)`), and color-coded `Q1`-`Q4` badges in the results table, detail modal, and `.xlsx`/`.md`/`.csv` exports.
- **Settings Page & Bilingual ID/EN UI (`src/ui/i18n.rs`, `src/ui/settings_page.rs`, `src/ui/sidebar.rs`, `src/ui/filters_page.rs`)**:
  - Added `AppLanguage { Id, En }` live UI localization across sidebar navigation, page headings, search toolbar, filters, history/export controls, and notifications.
  - Added **Pengaturan / Settings** sidebar view with instant language & theme toggles, default portal toggles (Garuda, SINTA, OpenAlex, DOAJ), custom USD-to-IDR exchange rate (default `16.500`), and automatic persistence in `.cache/app_settings.json`.
  - Added `Q1`-`Q4` quartile filter pills and the `Portal Internasional (OpenAlex & DOAJ)` toggle in `Filter Lanjutan`.

### Improved
- **Low-End Hardware & Portable Distribution**:
  - Deep-crawl concurrency now adapts to the CPU (`14` workers on <= 4 logical CPUs, `32` otherwise) and the SQLite page cache is capped at ~4 MB (`PRAGMA cache_size = -4000`).
  - Release binary is linked with static CRT (`+crt-static`, no `VCRUNTIME140.dll`), embeds an `asInvoker` manifest with Windows 10/11 compatibility, falls back to `%LOCALAPPDATA%\JSFS` when the executable folder is read-only, and ships with `SHA256SUMS.txt`.
  - Rewrote `README.md` as a concise quick-start guide for first-time users.
- **History & Export Layout Redesign (`src/ui/history_page.rs`)**:
  - Split targeted export controls into 3 clearly labeled vertical sub-sections (`1. Pilih Data...`, `2. Simpan & Buka File Laporan`, `3. Salin Cepat ke Clipboard`), reduced card spacing/padding (`10px` gap / `12px` padding), compacted recent Excel path display with hover tooltip, made the Activity Log card collapsible, and added bottom scroll clearance so no controls clip at window edges.

---

## [4.2.0] - 2026-11-15

### Added
- **Search & Filter Session History (`src/ui/state.rs`, `src/ui/history_page.rs`, `src/ui/mod.rs`)**:
  - Added `SearchHistoryEntry` auto-persisted to `.cache/search_history.json` (up to 15 most recent sessions) capturing keyword, timestamp, filter summary, `FilterSettings` snapshot, total/free counts, and result records.
  - Added **"Riwayat Pencarian & Filter"** card in `Riwayat & Ekspor` with **`Muat Hasil`** (restores results directly without re-scraping) and **`Terapkan Filter`** (restores historical filter settings).
- **Targeted Export & Bulk Editorial Email Copy (`src/ui/history_page.rs`, `src/engine/file_ops.rs`, `src/exporter/mod.rs`, `src/models.rs`)**:
  - Added `ExportScope` selector (`Semua Hasil`, `Hanya ★ Pilihan`, `Hanya Gratis (Rp 0)`, `Sesuai Filter Aktif di Tabel`) with direct **`Ekspor Excel (.xlsx)`**, **`Ekspor Markdown (.md)`**, **`Ekspor CSV (.csv)`**, and **`Salin Email Redaksi`** actions.

### Improved
- **Spacious Results Table & Fixed `Aksi` Column (`src/ui/search_page.rs`)**:
  - Adjusted `TableBuilder` columns (`Column::remainder().at_least(280.0)`, `SINTA 84`, `Match 68`, `Biaya APC 132`, `Keaktifan & Terbit 168`, `Aksi 154`) and compact button padding so `☆`, `Detail`, and `Web` render unclipped.
  - Added auto-compact 1-line progress summary once searches finish and raised table scroll bounds (`min_scrolled_height(460.0)`, `max_scroll_height` up to `780.0`) so more journal rows fit on screen.

---

## [4.1.0] - 2026-11-15

### Added
- **Shortlist Bookmark (`★` / `☆`) & Filter Pilihan (`src/ui/state.rs`, `src/ui/search_page.rs`, `src/ui/mod.rs`)**:
  - Added `AppState` (`bookmarked_ids: HashSet<String>`, `only_bookmarked: bool`) with deterministic canonical key matching (`AppState::bookmark_key`) and `FilterSettings::summary_text()`.
  - Added compact star toggle buttons (`★` / `☆`) in the table **Aksi** column alongside a toolbar filter button **`★ Pilihan (N)`** to isolate shortlisted journals in one click.
  - Added **`Segoe UI Symbol`** (`seguisym.ttf`) font fallback in `src/ui/theme.rs` so Unicode star icons render sharply on Windows.
- **Quick Export Toolbar (`Salin WA` & `Excel`) (`src/ui/search_page.rs`, `src/ui/mod.rs`)**:
  - Added **`Salin WA`** (copies visible or shortlisted table rows to clipboard in WhatsApp list format via `format_wa_share_from_ui`) and **`Excel`** (opens the latest exported `.xlsx` workbook via `open_excel_async`) directly in the `Hasil Pencarian` toolbar.

### Improved
- **Compact Preset Bar & Live Active-Filter Summary (`src/ui/search_page.rs`, `src/ui/state.rs`)**:
  - Grouped the 4 quick presets with `8.0 px` spacing behind a `Preset:` label, enhanced `accent_soft` active tinting, and added a right-aligned live summary (e.g. `Filter: SINTA 2-6 • Gratis Rp 0 • Semua Bulan`).
- **Top-Right Toast Placement (`src/ui/mod.rs`)**:
  - Anchored floating toast notifications to `Align2::RIGHT_TOP` (`(-20.0, 16.0)`) so table `Detail` and `Web` action buttons in lower rows remain unobstructed.

---

## [4.0.2] - 2026-11-15

### Improved
- **Scrollable Search Workspace & Compact Hero/KPI Layout (`src/ui/search_page.rs`)**:
  - Wrapped `render_search_page()` in a full-page vertical `ScrollArea` (`search_page_scroll`) and increased the results `TableBuilder` minimum scrolled height to `360.0 px` so both long workspaces and result rows remain smoothly accessible without bottom clipping.
  - Replaced stacked preset boxes with compact 1-line 32 px preset chips (`preset_chip`, full criteria in hover tooltips), merged the 4 separate KPI cards into a single 44 px horizontal KPI strip (`render_kpi_strip`), and removed the idle manuscript helper caption and subtitle clutter.
- **High-Contrast JSFS Daylight Theme (`src/ui/theme.rs`)**:
  - Refined `ThemeMode::Light` with cool slate surfaces (`#eef2f6` canvas, `#f8fafc` sidebar, `#ffffff` cards, `#f1f5f9` inputs, `#cbd5e1` borders), crisp slate foregrounds (`#0f172a` / `#475569`), and high-contrast dark-on-pastel status badge pairs.
- **UI Copy & Version Synchronization (`src/config.rs`, `Cargo.toml`, `build.rs`, `src/main.rs`, `src/ui/guide_page.rs`, `src/ui/mod.rs`)**:
  - Replaced decorative em-dash separators in window/header/toast labels with concise single hyphens and bumped `APP_VERSION`, `CACHE_VERSION`, and Win32 `VersionInfo` to `4.0.2`.

---

## [4.0.1] - 2026-11-15

### Improved
- **Rebranding & Native Windows Segoe UI Typography (`src/ui/theme.rs`, `src/ui/sidebar.rs`, `src/exporter/markdown.rs`)**:
  - Removed all leftover legacy prototype theme/brand references and standardized theme names to **`JSFS Dark`** and **`JSFS Daylight`**.
  - Loaded Windows native **`Segoe UI`** regular system font (`C:\Windows\Fonts\segoeui.ttf`) with proportional typography scale (`Heading: 21px`, `Subheading: 15px`, `Body/Button: 13.5px`, `Small: 11.5px`) and generous `item_spacing`.
  - Replaced hardcoded `"JSFS v3.1.0"` in Markdown export headers with `crate::config::APP_VERSION`.
- **Search Toolbar & Results Table Alignment (`src/ui/search_page.rs`, `src/ui/filters_page.rs`, `src/ui/match_engine_page.rs`, `src/ui/state.rs`)**:
  - Unified height (`36.0 px`) and vertical alignment across the hero search row (`Keyword`, `Target`, `Unggah Naskah`, `Mulai Cari Jurnal`, `Filter`).
  - Added consistent `8.0 px` horizontal cell/header padding, `52.0 px` row height, and bottom viewport padding on `egui_extras::TableBuilder` so bottom rows never clip.
  - Added `4.0 px` vertical field spacing on budget inputs in `filters_page.rs`, updated the default **`Target Skripsi S1`** preset (`target_count: 40`, `Rp 0 - Rp 1.500.000`, `include_na = true`, `only_free = false`) for broader varied results, and synchronized the live mode badge beside `Simpan Pengaturan Match Engine`.

### Fixed
- **Strict Landline Phone Area-Code Validation (`src/parser/contact.rs`)**:
  - Exposed `is_valid_phone()` and tightened landline rules to require standard office separators (`(024) 8449610`, `021-7863456`) or explicit immediate phone cues while rejecting unspaced 8+ digit internal extension/ISSN patterns such as `+6221117123` and `+6224196207` (verified via `test_reject_internal_extension_like_21117123`).

---

## [4.0.0] - 2026-11-15

### Added
- **Pure Rust Native GPU-Rendered GUI (`src/ui/`, `eframe` + `egui` 0.37 + `glow`)**:
  - Replaced the WebView2 / HTML / CSS / JavaScript frontend with a 100% pure Rust OpenGL desktop interface featuring a modern solid sidebar (`src/ui/sidebar.rs`), instant **Dark / Daylight** theme toggle (`src/ui/theme.rs`), and 5 dedicated views: `Pencarian Jurnal`, `Filter Lanjutan`, `Match Engine & AI`, `Riwayat & Ekspor`, and `Panduan & Tentang`.
  - Built native virtualized results table (`egui_extras::TableBuilder`), interactive detail modal (`src/ui/detail_modal.rs`) with `apc_evidence`, `last_issue_year`, full Focus & Scope, Cloudflare-decoded editor email/WhatsApp links, and one-click polite WhatsApp draft copy.
  - Added native OS file pickers (`rfd`) for manuscript uploads (`.docx` / `.pdf`) and custom folder/file opening.
- **Decoupled Async Engine (`src/engine/`)**:
  - Replaced Tauri IPC (`commands/*.rs`, `AppHandle`) with pure Rust `Arc<EngineState>` and lock-free `EventSink` channel (`src/engine/{mod,search,manuscript,ai_ops,file_ops,cache_ops}.rs`), keeping UI frames smooth while preserving 100% of v3.1.0 scraping, Zero-Trap APC scanning, strict filter gates, SQLite WAL caching, and 4-format exporters.
- **Windows High-DPI & Resource Integration (`build.rs`, `src/main.rs`)**:
  - Embedded multi-resolution `assets/icon.ico`, `PerMonitorV2` DPI awareness manifest, Common Controls v6, and Win32 `VersionInfo` (`4.0.0.0`) directly via `winres` without requiring external WebView2 installers.

### Changed
- **Zero-Web / Single-Binary Repository Layout**:
  - Removed `ui/`, `src-tauri/`, `package.json`, and `package-lock.json`; promoted pure Rust `Cargo.toml`, `Cargo.lock`, `build.rs`, `src/`, and `assets/` directly to the repository root.
  - Updated `.github/workflows/release.yml` to test (`cargo test --locked`), lint (`cargo clippy --all-targets --locked -- -D warnings`), and publish standalone `jsfs.exe` + portable Windows `.zip` releases cleanly.
  - Bumped `APP_VERSION` and `CACHE_VERSION` in `src/config.rs` to `"4.0.0"`.

---

## [3.1.0] - 2026-11-15

### Added
- **Journal Activity & Recency Audit (`models.rs`, `parser/month.rs`, `scraper/ojs_deep.rs`)**:
  - Scans homepage Current Issue blocks, announcement dates, metadata dates, and `/issue/archive` headings to extract `last_issue_year`, compute `activity_status` (`Aktif (2026)`, `Aktif (2025)`, `Kurang Aktif (Terakhir 2024)`, `Dorman / Tidak Terurus (<2024)`), and flag dormant/abandoned OJS sites (`is_dormant`, including broken `navigation.archives` templates without recent issues).
  - Automatically exposes APC verification snippets (`apc_evidence`, max 140 chars) in the Journal Detail modal.
- **Strict SINTA Gate & Dormancy Exclusion (`commands/search.rs`, `models.rs`)**:
  - Added `include_non_sinta_garuda` (default `false`) and `exclude_dormant` (default `true`) filter controls so SINTA-filtered searches no longer leak unranked Garuda-only journals or dormant (>2-year inactive) journals unless explicitly enabled.
- **UI & Filter Modal Polish (`ui/index.html`, `ui/style.css`, `ui/app.js`)**:
  - Widened `.target-wrap` / `.target-input` (`min-width: 132px`, `width: 68px`, `tabular-nums`, hidden spin overlay) so 4-digit targets such as `1000` render without clipping.
  - Added color-coded activity status pills (`Aktif`, `Terakhir 2024`, `Dorman`) in the results table, sticky modal footer (`Reset Default` & `Terapkan Filter`), and new detail modal fields.

### Fixed
- **Privacy-Statement Contamination Cleaner (`parser/focus.rs`)**:
  - Rejected OJS standard *Privacy Statement* sentences (`"The names and email addresses entered in this journal site..."` / Indonesian variants) with immediate boilerplate guards and automatic fallback synthesis (`synthesize_focus_scope`).
- **Publisher Prefix Hygiene (`scraper/mod.rs`, `scraper/garuda.rs`, `scraper/sinta.rs`, `scraper/ojs_deep.rs`)**:
  - Unified publisher sanitization across all portals to strip `"Published by"`, `"Diterbitkan oleh"`, and link-bar noise.
- **Cache Version Invalidation (`config.rs`)**:
  - Bumped `CACHE_VERSION` to `"3.1.0"` to refresh cached records with recency metadata cleanly.

---

## [3.0.1] - 2026-11-15

### Fixed
- **Zero-Trap Global APC Scanner (`parser/apc.rs`, `scraper/ojs_deep.rs`)**:
  - Added sanitizers to strip historical fee ranges (e.g., `from 2008 to 2018 was free of charge`) and Open-Access reader phrases (`readers can read and download any full-text articles for free of charge`) before checking free publication cues.
  - Enforced **Paid Always Beats Free** globally across all crawled OJS pages and DOM fee blocks (`#custom-0`, `#custom-1`, `/about/editorialPolicies`, `/about/submissions`), preventing early `"IDR 0"` / `"No charge"` clauses from masking downstream publication charges.
  - Normalized mixed Indonesian/US currency formats (`3.000.000,00 (IDR)`, `Rp. 400.000,-`, `1.000,000`) and separated **Regular Fees** from optional **Fast-Track Fees** so regular fees take precedence.
- **Post-Enrichment Strict Budget & Filter Gate (`commands/search.rs`)**:
  - Added `apply_strict_filters` and re-ran strict `only_free`, `min_rp..=max_rp`, `include_na`, publish-month, and SINTA filters *after* Phase 3 AI/BM25 enrichment so no over-budget or paid journal escapes when `only_free` or budget caps are active.
- **SINTA Publisher Hygiene (`scraper/sinta.rs`)**:
  - Filtered SINTA navigation link-bar text (`Google Scholar`, `Website`, `Editor URL`, `Published by`) via `sanitize_sinta_publisher` so publisher columns remain clean or fall back to OJS `citation_publisher` metadata.
- **AI APC Prompt Sync (`ai/mod.rs`)**:
  - Updated `PROMPT_APC_TPL` (shared by Cloud AI and Ollama) to ignore historical years and prioritize downstream Regular fees over earlier `"IDR 0"` or Fast-Track numbers.
- **Cache Version Invalidation (`config.rs`)**:
  - Bumped `CACHE_VERSION` to `"3.0.1"` to purge stale `"3.0.0"` cached APC entries automatically.

---

## [3.0.0] - 2026-11-14

### Added
- **Native Rust + Tauri v2 Architecture**: Full migration to an asynchronous Rust backend (`tokio`, `reqwest`, `scraper`, `rusqlite`, `rust_xlsxwriter`) paired with a lightweight WebView2 desktop shell.
- **Dual-Source Concurrent Scraper**: Asynchronous discovery across **SINTA (S1-S6)** and **Garuda Kemdikbud** with `Semaphore(32)` concurrency, per-host `DomainBreaker`, and `1.5 MB` HTML stream caps.
- **Filter-Before-Deep & Pre-Deep Deduplication**: Filters target SINTA ranks and deduplicates cross-source ISSN/URL entries before executing the 5-point OJS deep crawler (`5.5s` hard per-journal timeout).
- **Domain Parsers**:
  - Publication month and schedule extraction (`month.rs`).
  - APC / publication fee detection in IDR and USD (`apc.rs`).
  - Editor contact, WhatsApp, and Cloudflare XOR email decoding (`contact.rs`).
  - Focus & Scope extraction (`focus.rs`).
  - Pure-Rust `.docx` and `.pdf` manuscript parsing with bilingual lexical match scoring (`doc_matcher.rs`).
- **Local SQLite WAL Cache**: 14-day TTL cache (`cache.rs`) with automatic version-bump purging and clean shutdown checkpointing.
- **Multi-Provider Smart Matcher (Zero-Setup Default)**: Built-in **Bilingual BM25 + Academic Synonym Matcher (ID-EN)** (`doc_matcher.rs`) works out-of-the-box without external software, alongside optional free **Cloud AI API** (**Groq**, **Google Gemini**, **OpenAI-Compatible** via `ai/cloud.rs`) and local **Ollama** (`ai/ollama.rs`), configurable via the interactive header settings modal and persisted in `.cache/matcher_config.json`.
- **Multi-Format Export Engine**: Pure-Rust generators for 3-sheet styled Excel (`.xlsx`), Markdown (`.md`), UTF-8 BOM CSV (`.csv`), and shareable editor drafts (`.txt`).
- **Event-Driven Frontend & Windows Installers**: Real-time Tauri event streaming (`scrape-progress`, `result-batch`, `autosave-done`, `scrape-complete`), NSIS/MSI setup installers, and automated GitHub Actions Windows release workflow.

### Changed
- Reduced binary footprint to ~9.2 MB and idle memory usage to ~37 MB while eliminating UI thread freezes during large-scale scraping (up to 1,000 journals).

---

## [2.x] - Legacy Python Era (Archived)
- **2.4.0**: Introduced Filter-Before-Deep pipeline, 8-item AI cap with 45s hard budget, and live ETA telemetry.
- **2.3.0**: Process-isolated local HTTP + Chromium App-Mode architecture eliminating UI freezes during batch scoring and exports.
- **2.2.0**: Zero-freeze thread-pool limits, lazy SQLite initialization, and forensic freeze watchdog.
- **2.1.0 - 2.1.1**: Pre-deep deduplication, delta-IPC payloads, paginated DOM rendering, and concurrent Garuda page fetching.
- **2.0.0 - 2.0.2**: Desktop WebView2 UI redesign with custom 1-1,000 journal targets and real-time progress telemetry.
