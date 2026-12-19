# Panduan pengguna — Kitten Vault (Rust, 1.0.0)

![Kitten Vault](guide.svg)

Kitten Vault menyimpan akun, catatan, dan kode TOTP dalam brankas lokal terenkripsi. Pemeriksaan pembaruan tidak mengirimkan data brankas.

## Pasang dan buka

Jalankan `KittenVault-…-setup-x64.exe`. Pemasangan per pengguna secara bawaan; administrator dapat memilih semua pengguna atau `/ALLUSERS`. Brankas tetap di `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` setelah penghapusan. Berkas `.pmvault` dibuka dengan klik ganda atau sebagai argumen. `--data-dir FOLDER` memilih folder data.

## Buka kunci dan profil

Pilih profil, masukkan kata sandi induk lalu buka kunci. Menu Profil membuat profil, mengganti nama profil aktif, atau mengubah kata sandi induk. Mode baca-saja sementara mencegah perubahan tak sengaja.

## Akun, catatan, dan pencarian

Buat akun atau catatan dengan "Baru". Cari, saring berdasarkan kategori, tag, atau jenis, urutkan, sematkan, dan tandai favorit. Panel detail menampilkan akun, pembuat kata sandi, nama pengguna fiktif, beberapa kode TOTP dengan label dan ikon, templat catatan, penghitung karakter, dan pemeriksaan ejaan lokal offline.

## Pembuat dan impor CSV

Pembuat mengatur panjang, angka, simbol, dan frasa sandi (3 hingga 12 kata, Prancis atau Inggris) beserta perkiraan entropi. Riwayatnya hanya di memori dan hilang saat dikunci. Impor CSV memetakan kolom, mengingat pemetaan per berkas, menandai duplikat dan hampir duplikat, lalu menerapkan retensi cadangan. "Ekspor ke CSV…" meminta konfirmasi karena berkas berisi kata sandi teks biasa.

## Cadangan

Cadangan terenkripsi ada di `kitten-backups` dengan berkas penanda. Buat cadangan, uji pemulihannya di folder sementara, pulihkan dengan profil pilihan, atau urutkan daftar. Anda juga dapat menyimpan, mengekspor, atau menyinkronkan ke folder OneDrive, Nextcloud, USB, atau jaringan tanpa menimpa berkas. Retensi memakai jumlah salinan dan hari; penghapusan dicatat di `deleted-backups.log`. Cadangan otomatis dapat nonaktif, harian, atau mingguan.

## Laporan keamanan

Laporan lokal menunjukkan kata sandi kosong, lemah, dipakai ulang, atau lama dan situs dari daftar kebocoran offline. Saring berdasarkan alasan atau teks lalu ekspor laporan ke `.txt`.

## Pengaturan dan perawatan

Pengaturan mencakup tema, bahasa (30 bahasa), kunci otomatis, papan klip, cadangan, tempat sampah, animasi, dan mode ringkas. Pembaruan otomatis mencari versi stabil terbaru di GitHub. Edisi terpasang menerapkan pembaruan yang telah diverifikasi saat Kitten Vault ditutup.

## Keamanan dan batas

Brankas memakai AES-GCM, Argon2id, dan HKDF. Penguncian mengikuti waktu diam, kunci sesi Windows, dan bangun dari tidur. Tanda tangan Authenticode untuk executable dan pemasang memerlukan sertifikat yang tidak disediakan. Log diagnostik ada di `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs`. Uji mandiri: `kitten-vault.exe --self-test laporan.json`. Batas: tanpa audit keamanan independen, tanpa pemindaian QR TOTP, cadangan lama memakai kata sandi induk lamanya.
