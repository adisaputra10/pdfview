<p align="center"><img src="docs/logo.png" alt="Logo pdfview" width="96"></p>

<h1 align="center">pdfview</h1>

<p align="center"><b>PDF studio desktop dengan proteksi post-quantum (PQC), chat AI, dan server MCP. Ditulis dengan Rust.</b></p>

<p align="center"><a href="https://adisaputra10.github.io/pdfview/">Halaman web</a> · <a href="#proteksi-post-quantum-pqc">PQC</a> · <a href="#fitur">Fitur</a> · <a href="#pasang-di-windows">Pasang</a> · <a href="#server-mcp">MCP</a> · <a href="#cli">CLI</a></p>

![Halaman awal pdfview](docs/images/pdfview-home.png)

## Proteksi post-quantum (PQC)

Lindungi PDF untuk penerima tertentu dengan **ML-KEM-768** (FIPS 203) digabung **X25519**; isinya dienkripsi dengan **AES-256-GCM**.

1. Penerima membuka **Protect PDF (PQC)** lalu **Buat kunci**: `.pbqkey` (privat, dilindungi password) dan `.pbqpub` (boleh dibagikan).
2. Pengirim memilih PDF dan `.pbqpub` penerima, mencocokkan sidik jarinya, lalu menyimpan file `.pbq`.
3. Penerima membuka `.pbq` di pdfview dengan kunci privat dan passwordnya.

![Protect PDF (PQC)](docs/images/pdfview-pqc.png)

> Kunci atau password yang hilang tidak bisa dipulihkan. File `.pbq` hanya bisa dibuka pdfview. Implementasi ini belum diaudit pihak independen.

Proteksi PDF dengan password (AES-256) tetap tersedia.

## Fitur

- **Sunting PDF:** ubah teks dan gambar, komentar, sorot, stempel, watermark, redaksi.
- **Susun:** gabung, pisah, putar, urutkan, potong, kompres, nomor halaman dan Bates.
- **Ekspor:** Word, Markdown, HTML, PNG, JPEG.
- **Tanda tangan:** gambar atau ketik, simpan (maksimal 8), pakai lagi. Ini tanda tangan gambar, bukan tanda tangan digital, dan disimpan tanpa enkripsi.
- **Chat AI (opsional):** tanya jawab per file, banyak file, atau folder, dengan Claude, Codex, atau server yang kompatibel dengan OpenAI. Teks dokumen dikirim ke layanan yang Anda pilih. API key disimpan di Windows Credential Manager.
- **Bantuan riset:** latar belakang, metode, hasil, gap penelitian, serta draf SLR, scoping review, atau review. Periksa lagi hasilnya.

Alat PDF bekerja di komputer Anda. Hanya Chat AI dan bantuan riset yang mengirim teks ke luar.

| Document Studio | Chat AI |
| :---: | :---: |
| ![Document Studio](docs/images/pdfview-studio.png) | ![Chat AI](docs/images/pdfview-chat.png) |
| **Tanda tangan tersimpan** | **Susun halaman** |
| ![Tanda tangan](docs/images/pdfview-signature.png) | ![Susun halaman](docs/images/pdfview-organize.png) |

![Semua alat](docs/images/pdfview-alltools.png)

## Pasang di Windows

**[Unduh pdfview_1.2.0_x64-setup.exe](https://github.com/adisaputra10/pdfview/raw/main/installer/pdfview_1.2.0_x64-setup.exe)** (5.6 MB, Windows 10/11 64-bit)

1. Unduh file di atas.
2. Cek keasliannya di PowerShell (opsional). Hasilnya harus sama dengan `E68BA1995225CED571EFED9E7988E5E7F6B5973CDF9B7FC7F7AF6E13F280F729`:

   ```powershell
   Get-FileHash .\pdfview_1.2.0_x64-setup.exe -Algorithm SHA256
   ```

3. Klik dua kali file tersebut. Installer belum ditandatangani secara digital, jadi Windows SmartScreen bisa menampilkan "Windows protected your PC". Klik **More info**, lalu **Run anyway**.
4. Ikuti wizard. Aplikasi dipasang untuk akun Anda saja, tanpa perlu hak administrator.
5. Buka **pdfview** dari Start Menu.

Aplikasi memakai Microsoft Edge WebView2. Windows 11 sudah memilikinya; kalau belum ada, installer mengunduhnya (perlu internet).

**Mencopot:** Settings → Apps → Installed apps → **pdfview** → Uninstall.

## Bangun dari kode sumber

Perlu Perlu [Rust](https://rustup.rs) 1.92+ dan, di Windows, Visual Studio Build Tools.

```sh
git clone https://github.com/adisaputra10/pdfview
cd pdfview
rustup target add wasm32-unknown-unknown
cargo install tauri-cli trunk --locked
cd apps/desktop/src-tauri
cargo tauri build            # installer: target/release/bundle/
```

CLI dan server MCP saja (jalankan dari folder utama):

```sh
cargo build --release -p paperbat-cli    # hasil: target/release/pdfview
```

Chat dengan Claude memakai CLI [`ant`](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart) (perlu akun Claude Console dengan kredit API) atau API key. Codex memakai CLI `codex`.

## Server MCP

Berjalan lewat stdin/stdout saat dipanggil asisten AI Anda, tanpa membuka port.

```sh
claude mcp add --scope user pdfview -- /path/to/pdfview mcp --read-root /path/to/pdfs --write-root /path/to/pdfs/out
```

| Flag | Default | Purpose |
| :--- | :---: | :--- |
| `--read-root <DIR>` | *(optional, repeatable)* | Canonicalizes and jails every input read inside approved directories (blocks `../` and symlink escapes) |
| `--write-root <DIR>` | *(optional, repeatable)* | Canonicalizes and jails every output write inside approved directories |
| `--read-only` | `false` | Hides and blocks all 14 mutating/exporting tools (inspection only) |
| `--max-file-mb <N>` | `100` | Rejects oversized hostile files before parsing into memory |

| Group | Tool Names |
| :--- | :--- |
| **Read &amp; Inspect** | `pdf_inspect` `pdf_extract_text` `pdf_render_page` *(returns base64 PNG)* `pdf_bookmarks` `pdf_summary` `pdf_preflight` `pdf_compare` *(returns diff JSON + visual diff PNG)* |
| **Organize &amp; Edit** | `pdf_merge` `pdf_split` `pdf_burst` `pdf_compress` `pdf_crop` `pdf_bates` `pdf_insert_blank` `pdf_insert_image` |
| **Forms &amp; Privacy** | `pdf_list_forms` `pdf_fill_forms` `pdf_sanitize` |
| **Create &amp; Export** | `pdf_from_images` `pdf_export_docx` `pdf_export_md` `pdf_export_html` |

## CLI

```sh
pdfview sample -o demo.pdf --pages 10                     # Generate a test PDF
pdfview inspect demo.pdf --json                           # Metadata, pages, dimensions, encryption
pdfview text demo.pdf --pages "1-3, 5"                    # Extract text
pdfview search demo.pdf "invoice"                         # Search text across pages
pdfview preflight demo.pdf --json                         # 0-100 print & font preflight audit
pdfview summary demo.pdf --max-points 5                   # Offline extractive summary
pdfview export-docx demo.pdf -o demo.docx                 # PDF -> Word (.docx)
pdfview export-md demo.pdf -o demo.md                     # PDF -> Markdown (.md)
pdfview export-html demo.pdf -o demo.html                 # PDF -> standalone HTML5
pdfview to-images demo.pdf -o ./pages --dpi 150           # PDF -> PNG / JPEG (hayro)
pdfview from-images -o album.pdf a.png b.jpg              # Images -> PDF
pdfview merge -o combined.pdf a.pdf b.pdf                 # Merge multiple PDFs
pdfview split demo.pdf --pages "1-2, 5" -o subset.pdf     # Extract page ranges
pdfview burst demo.pdf --pages-per-chunk 2 -o ./chunks    # Split into N-page chunks
pdfview rotate demo.pdf --degrees 90 -o rotated.pdf       # Rotate pages
pdfview compress heavy.pdf -o small.pdf --preset balanced # Recompress images & streams
pdfview crop demo.pdf --top 0.05 --bottom 0.05 -o c.pdf   # Crop margins (/CropBox)
pdfview bates demo.pdf --prefix "EXH-" --page-numbers -o b.pdf
pdfview watermark demo.pdf -t "CONFIDENTIAL" -o wm.pdf    # Diagonal watermark
pdfview sign demo.pdf --signature sig.png -o signed.pdf   # Transparent /SMask PNG signature
pdfview insert-blank demo.pdf --after 1 -o plus.pdf       # Insert blank A4 page
pdfview insert-image demo.pdf --image logo.png -o img.pdf # Insert image onto page
pdfview protect demo.pdf -p secret -o locked.pdf          # PDF 2.0 AES-256 encrypt
pdfview unlock locked.pdf -p secret -o unlocked.pdf       # Decrypt PDF
pdfview sanitize demo.pdf -o clean.pdf                    # Strip /Info & XMP metadata
pdfview compare v1.pdf v2.pdf --page 1 --diff-output d.png
pdfview bookmarks demo.pdf --json                         # List outline bookmarks
pdfview forms demo.pdf --json                             # List AcroForm fields
pdfview fill-forms form.pdf --field Name=Alice -o out.pdf # Fill AcroForm fields
pdfview mcp                                               # Start JSON-RPC 2.0 stdio MCP server
```

## Keamanan

Lihat [SECURITY.md](SECURITY.md).

## Lisensi dan asal

MIT, lihat [LICENSE](LICENSE). pdfview adalah turunan dari [Paperbat](https://github.com/TargetZero1/paperbat) oleh Paperbat Contributors. Tidak berafiliasi dengan Adobe.
