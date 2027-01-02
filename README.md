<div align="center">

<img src="assets/icon.png" alt="JSFS Logo" width="80" height="80" />

# JSFS & JSFS+ Workstation

**Cari jurnal ilmiah yang tepat untuk skripsi atau tesis Anda, cek biaya publikasi asli, dan ekspor daftar siap kirim ke dosen pembimbing, semuanya dalam satu aplikasi desktop gratis.**

[![Standard Release](https://img.shields.io/badge/JSFS_Standard-v4.18.8-2563eb?style=flat-square)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/v4.18.8)
[![Workstation Release](https://img.shields.io/badge/JSFS%2B_Workstation-plus_v5.2.8-7c3aed?style=flat-square)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/plus-v5.2.8)
[![Platforms](https://img.shields.io/badge/Platforms-Windows_x64%2Fx86_%7C_Linux_%7C_macOS-0284c7?style=flat-square)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases)
[![Pure Rust](https://img.shields.io/badge/Built_with-Pure_Rust_(egui)-f97316?style=flat-square&logo=rust&logoColor=white)](docs/ARCHITECTURE.md)
[![License: MIT](https://img.shields.io/badge/License-MIT-16a34a?style=flat-square)](LICENSE)

<br />

<a href="https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/v4.18.8">
  <img src="https://img.shields.io/badge/Unduh_JSFS_Standard-v4.18.8-2563eb?style=for-the-badge&logo=windows&logoColor=white" alt="Download JSFS Standard v4.18.8" />
</a>
<a href="https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/plus-v5.2.8">
  <img src="https://img.shields.io/badge/Unduh_JSFS%2B_Workstation-plus_v5.2.8-7c3aed?style=for-the-badge&logo=rust&logoColor=white" alt="Download JSFS+ Workstation plus-v5.2.8" />
</a>

<p>
  <a href="https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases">Semua Rilis</a> •
  <a href="docs/CHANGELOG.md">Changelog Standard</a> •
  <a href="docs/CHANGELOG-PLUS.md">Changelog JSFS+</a> •
  <a href="docs/ARCHITECTURE.md">Arsitektur Teknis</a>
</p>

</div>

## Tampilan Antarmuka Nyata

<table>
  <tr>
    <td align="center" width="50%" valign="top">
      <strong>1. Beranda &amp; 4 Kartu Mulai Cepat (JSFS Standard v4.18.8)</strong><br />
      <sub>Hero pencarian terpusat dengan 4 kartu aksi cepat termasuk preset Cepat Terbit / Garuda Non-SINTA.</sub><br /><br />
      <img src="assets/screenshots/jsfs-v4-beranda-dark.png" alt="Beranda JSFS Standard v4.18.8 Mode Dark" width="100%" />
    </td>
    <td align="center" width="50%" valign="top">
      <strong>2. Hasil Pencarian Aktif &amp; Akreditasi (JSFS Standard)</strong><br />
      <sub>4 kartu KPI, tabel akreditasi SINTA/Q1 hingga Q4, biaya APC, serta tombol Detail dan Web yang utuh.</sub><br /><br />
      <img src="assets/screenshots/jsfs-v4-cari-jurnal-hasil.png" alt="Hasil Pencarian JSFS Standard" width="100%" />
    </td>
  </tr>
  <tr>
    <td align="center" width="50%" valign="top">
      <strong>3. Match Engine &amp; Cloud AI API (Mode JSFS Dark)</strong><br />
      <sub>Pilihan Built-in Smart, Cloud AI API (disertai catatan penyimpanan teks biasa di <code>.cache/matcher_config.json</code>), dan Ollama Lokal.</sub><br /><br />
      <img src="assets/screenshots/jsfs-v4-match-cloud-dark.png" alt="Match Engine dan Cloud AI API JSFS Mode Dark" width="100%" />
    </td>
    <td align="center" width="50%" valign="top">
      <strong>4. Mode Terang Kontras Tinggi (JSFS Daylight)</strong><br />
      <sub>Tampilan Match Engine &amp; Cloud AI API dalam mode terang kontras tinggi yang nyaman dibaca di ruang terang.</sub><br /><br />
      <img src="assets/screenshots/jsfs-v4-match-cloud-daylight.png" alt="Match Engine dan Cloud AI API JSFS Mode Daylight" width="100%" />
    </td>
  </tr>
</table>

<details><summary>Lihat Tampilan JSFS+ Workstation</summary>

<table>
  <tr>
    <td align="center" width="50%" valign="top">
      <strong>Beranda JSFS+ Workstation</strong><br />
      <sub>Lencana edisi <code>PLUS</code> terintegrasi dengan alur pencarian cepat yang identik.</sub><br /><br />
      <img src="assets/screenshots/jsfs-plus-beranda-dark.png" alt="Beranda JSFS+ Workstation Mode Dark" width="100%" />
    </td>
    <td align="center" width="50%" valign="top">
      <strong>Hasil Pencarian JSFS+ Workstation (plus-v5.2.8)</strong><br />
      <sub>Pemindaian paralel kapasitas tinggi untuk laptop dan PC workstation.</sub><br /><br />
      <img src="assets/screenshots/jsfs-plus-cari-jurnal-hasil.png" alt="Hasil Pencarian JSFS+ Workstation plus-v5.2.8" width="100%" />
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2" valign="top">
      <strong>Match Engine &amp; Cloud AI API (JSFS+ Workstation plus-v5.2.8)</strong><br />
      <sub>Transparansi catatan penyimpanan API key lokal di <code>.cache/matcher_config.json</code> pada edisi Workstation.</sub><br /><br />
      <img src="assets/screenshots/jsfs-plus-match-cloud-dark.png" alt="Match Engine dan Cloud AI API JSFS+ Workstation plus-v5.2.8" width="65%" />
    </td>
  </tr>
</table>

</details>

## Pilih Edisi yang Sesuai Laptop Anda

<table>
  <tr>
    <th align="left" width="50%">JSFS Standard (v4.18.8): Ringan untuk Semua Laptop</th>
    <th align="left" width="50%">JSFS+ Workstation (plus-v5.2.8): Khusus Laptop Spek Tinggi</th>
  </tr>
  <tr>
    <td valign="top">
      Cocok untuk laptop perkuliahan apa pun (Windows 64/32-bit, Linux, maupun macOS Apple Silicon atau Intel). Ringan di memori, bersih secara visual, dan tetap nyaman dipakai seharian.
      <ul>
        <li>Ringan di laptop kuliah standar (terukur ~222 MB puncak pada 200 jurnal valid, stabil pasca-pencarian tanpa kebocoran memori)</li>
        <li>Mencari hingga <strong>1.000 jurnal per sesi</strong> dari SINTA, Garuda, dan internasional Q1 hingga Q4</li>
        <li>Tetap bisa mengakses website jurnal kampus meskipun sertifikat HTTPS-nya sudah kedaluwarsa, dan bisa membaca biaya publikasi langsung dari dokumen PDF</li>
        <li>Mengenali format daftar pustaka <strong>IEEE, APA, Vancouver, dan Chicago/Turabian</strong> secara otomatis</li>
        <li>Pembaruan otomatis tanpa perlu unduh ulang secara manual</li>
      </ul>
    </td>
    <td valign="top">
      Terukur ~298 MB puncak pada 192 jurnal valid (disarankan RAM 16 sampai 32 GB untuk kapasitas besar, OCR, dan sidecar headless), dan dapat dipasang berdampingan dengan JSFS Standard tanpa konflik.
      <ul>
        <li>Kapasitas hingga <strong>5.000 jurnal per sesi</strong> dengan kecepatan tinggi berkat banyak proses paralel</li>
        <li>Menembus halaman jurnal yang diproteksi anti-bot (misalnya Cloudflare) menggunakan browser bawaan aplikasi</li>
        <li>Membaca teks dari PDF hasil scan gambar (OCR) tanpa perlu pasang software tambahan</li>
        <li>Pencocokan makna abstrak lebih mendalam menggunakan AI lokal opsional</li>
        <li>Menampilkan tren sitasi jurnal berdasarkan data internasional terkini</li>
      </ul>
    </td>
  </tr>
</table>

## Unduhan Resmi

### JSFS Standard (v4.18.8)

| Platform &amp; Paket | Arsitektur | Keterangan |
| :--- | :---: | :--- |
| **[Windows Installer (`JSFS-windows-x64-setup.exe`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/JSFS-windows-x64-setup.exe)** | Windows x64 | **Direkomendasikan**: pasang dengan ikon Desktop &amp; Start Menu, tidak perlu hak Admin. Hasil simpan di `Documents\JSFS Output` |
| **[Windows Portable (`JSFS-windows-x64-portable.zip`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/JSFS-windows-x64-portable.zip)** | Windows x64 | Ekstrak lalu langsung jalankan, tanpa proses instalasi. Hasil simpan di folder `output\` di samping `jsfs.exe` |
| **[Windows 32-bit Portable (`JSFS-windows-x86-portable.zip`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/JSFS-windows-x86-portable.zip)** | Windows x86 | Khusus laptop atau PC Windows 10/11 32-bit. Hasil simpan di folder `output\` di samping `jsfs.exe` |
| **[Windows Single Binary (`jsfs.exe`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/jsfs.exe)** | Windows x64 | Satu file siap pakai tanpa perlu ekstrak |

<details><summary>Lihat Unduhan Linux, macOS &amp; Verifikasi SHA256SUMS</summary>

| Platform &amp; Paket | Arsitektur | Keterangan |
| :--- | :---: | :--- |
| **[Linux Desktop (`JSFS-linux-x64.tar.gz`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/JSFS-linux-x64.tar.gz)** | Linux x86_64 | Ekstrak arsip lalu jalankan `./jsfs` (mendukung X11 dan Wayland) |
| **[macOS Apple Silicon (`JSFS-macos-arm64-preview.tar.gz`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/JSFS-macos-arm64-preview.tar.gz)** | macOS arm64 | Build pratinjau native Apple Silicon (ekstrak lalu jalankan `./jsfs`) |
| **[macOS Intel (`JSFS-macos-x64-preview.tar.gz`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/JSFS-macos-x64-preview.tar.gz)** | macOS x86_64 | Build pratinjau native Mac Intel (ekstrak lalu jalankan `./jsfs`) |
| **[Verifikasi Integritas (`SHA256SUMS.txt`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/v4.18.8/SHA256SUMS.txt)** | Semua Platform | Daftar hash SHA-256 resmi untuk memverifikasi keaslian file unduhan |

</details>

### JSFS+ Workstation (plus-v5.2.8)

| Platform &amp; Paket | Arsitektur | Keterangan |
| :--- | :---: | :--- |
| **[Windows Plus Installer (`JSFS-Plus-windows-x64-setup.exe`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/JSFS-Plus-windows-x64-setup.exe)** | Windows x64 | Terpasang terpisah di folder `JSFS-Plus`, aman berdampingan dengan JSFS Standard |
| **[Windows Plus Portable (`JSFS-Plus-windows-x64-portable.zip`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/JSFS-Plus-windows-x64-portable.zip)** | Windows x64 | Ekstrak lalu langsung jalankan `jsfs-plus.exe` |
| **[Windows Plus Single Binary (`jsfs-plus.exe`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/jsfs-plus.exe)** | Windows x64 | Satu file biner mandiri edisi Workstation |

<details><summary>Lihat Unduhan Linux, macOS &amp; Verifikasi SHA256SUMS</summary>

| Platform &amp; Paket | Arsitektur | Keterangan |
| :--- | :---: | :--- |
| **[Linux Plus Desktop (`JSFS-Plus-linux-x64.tar.gz`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/JSFS-Plus-linux-x64.tar.gz)** | Linux x86_64 | Ekstrak arsip lalu jalankan `./jsfs-plus` |
| **[macOS Plus Apple Silicon (`JSFS-Plus-macos-arm64-preview.tar.gz`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/JSFS-Plus-macos-arm64-preview.tar.gz)** | macOS arm64 | Build pratinjau Apple Silicon edisi Workstation |
| **[macOS Plus Intel (`JSFS-Plus-macos-x64-preview.tar.gz`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/JSFS-Plus-macos-x64-preview.tar.gz)** | macOS x86_64 | Build pratinjau Mac Intel edisi Workstation |
| **[Verifikasi Integritas Plus (`SHA256SUMS.txt`)](https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download/plus-v5.2.8/SHA256SUMS.txt)** | Semua Platform | Daftar hash SHA-256 resmi untuk memverifikasi keaslian file unduhan |

</details>

## Apa Saja yang Bisa Dilakukan JSFS?

- **Cari sekaligus dari banyak sumber & Preset Cepat Terbit**: Satu klik mencari di SINTA (peringkat 1 hingga 6), Garuda (termasuk preset **Cepat Terbit / Garuda Non-SINTA** dengan urutan jadwal terbit terdekat), OpenAlex, DOAJ, dan Crossref secara bersamaan.
- **Pisahkan biaya nyata dari yang palsu**: Memindai `/about/submissions`, `/about/editorialPolicies`, hingga `/announcement` OJS untuk menampilkan biaya publikasi (APC) yang sesungguhnya, mengabaikan label "gratis submit" yang berbayar saat diterima, dan membaca biaya langsung dari dokumen PDF jurnal.
- **Audit Kesehatan Naskah `.docx` & `.pdf` dibaca di komputer sendiri, tanpa unggah**: Menghitung otomatis jumlah kata Abstrak (`150` sampai `250` kata), Kata Kunci (`3` sampai `5`), rasio referensi 5 tahun terakhir (`2022` sampai `2026`), struktur IMRAD, serta kesesuaian gaya sitasi (IEEE, APA, Vancouver, Chicago).
- **Pelacak Kiriman & Pengingat Follow-Up 35+ Hari**: Menandai kiriman `Submitted` atau `Under Review` berumur minimal 35 hari disertai tombol 1-klik salin email Follow-Up Editor (ID/EN).
- **Cek Pembaruan Non-Blocking Bebas Limitasi API**: Tombol **Cek Pembaruan** memakai jalur web GitHub ber-cache memori 15 menit (aman dari `HTTP 403`) disertai tombol cepat **Buka Rilis**, serta mendukung pembaruan otomatis per kanal (`v*` dan `plus-v*`).

## Keamanan, Privasi &amp; Keterbatasan yang Diketahui

- **Penyimpanan API Key Cloud AI**: Jika Anda memilih mode **Cloud AI API** (opsional), API Key disimpan secara lokal dalam format teks biasa di `.cache/matcher_config.json`. Jangan sertakan folder `.cache` saat membagikan paket aplikasi portabel.
- **Sanitasi Ekspor CSV &amp; Ketahanan Scraper**: Sel CSV berawalan `=`, `+`, `-`, `@`, `\t`, atau `\r` dinetralkan otomatis untuk mencegah *formula injection* di Excel/LibreOffice. Crawler juga mendukung *retry* `HTTP 429` sadar batas waktu serta deteksi perubahan struktur portal SINTA/Garuda.
- **Verifikasi Integritas**: Selalu cocokkan berkas unduhan dengan `SHA256SUMS.txt` resmi pada halaman rilis (`v4.18.8` atau `plus-v5.2.8`). Pembaruan dari dalam aplikasi juga memeriksa tanda tangan Ed25519 pada `SHA256SUMS.txt.sig` dan dibatalkan jika tanda tangan itu hilang atau tidak valid.
- **Keterbatasan yang Diketahui (Known Limitations)**:
  - `NI-3`: Crawler dan mode *browser sidecar* (JSFS+) menolak alamat lokal, privat, dan tercadang, termasuk lewat *redirect* dan DNS. Akibatnya, situs jurnal yang hanya beralamat intranet kampus tidak dapat dipindai dan perlu dibuka manual.
  - `NI-4`: Berkas `.docx` dan `.pdf` yang hasil dekompresinya melebihi batas aman (misalnya 16 MB untuk satu halaman PDF) ditolak dengan pesan yang jelas.
  - `NI-5`: Penutupan paksa (*force kill*) aplikasi saat *crawl* berjalan dapat menyisakan proses *sidecar* atau direktori sementara OCR. Profil *browser* sementara yang tertinggal dibersihkan pada pemakaian *sidecar* berikutnya.

## Panduan Singkat Keamanan OS (SmartScreen &amp; Gatekeeper)

> **Windows SmartScreen**: Karena JSFS adalah proyek open-source gratis tanpa sertifikat tanda tangan digital berbayar, Windows Defender SmartScreen mungkin menampilkan peringatan saat pertama kali dijalankan. Klik **More info** (Info lebih lanjut) lalu pilih **Run anyway** (Tetap jalankan).

> **macOS Gatekeeper (Build Pratinjau)**: Untuk build pratinjau macOS yang belum melalui proses notarisasi Apple, jalankan perintah berikut di Terminal pada folder hasil ekstrak sebelum membuka aplikasi:
> ```bash
> xattr -d com.apple.quarantine ./jsfs && chmod +x ./jsfs && ./jsfs
> ```

<details><summary>Untuk Pengembang: Kompilasi dari Kode Sumber (Rust)</summary>

Membutuhkan [Rust toolchain](https://rustup.rs/) versi stabil terbaru. Pada Linux Debian/Ubuntu, pasang paket desktop minimal terlebih dahulu:

```bash
sudo apt-get install -y libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev pkg-config
```

Bangun edisi yang diinginkan dari sumber:

```bash
git clone https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-.git
cd JSFS-Journal-Scraper-For-Students-

# Membangun JSFS Standard:
cargo build --release --locked --no-default-features --bin jsfs

# Membangun JSFS+ Workstation:
cargo build --release --locked --bin jsfs-plus --features plus
```

</details>

## Lisensi

Dirilis di bawah lisensi [MIT](LICENSE) oleh BakwanJagungg.
