# REA Static Analysis & Complete Port Report — `cmd.exe` (ARM64)

## 1. Identitas Binary Target
- **File**: `807D6E1B73E919936D8B7A7CA892574EB01E61ED42F5F3BEE95C41E9B7DFBE1600.blob`
- **Ukuran**: 570,368 byte
- **SHA-256**: `05edb647f15e9b197db8f13cc94daa871e69a5bae52dd786c1ad0f9584cd4189`
- **Format**: PE32+ executable (console), `Machine = 0xAA64` (ARM64 / AArch64), 10 sections
- **ImageBase**: `0x140000000`
- **EntryPoint RVA**: `0x234E0`
- **Version string (UTF-16LE)**: `10.0.28000.3614 (WinBuild.160101.0800)`
- **Internal Name**: `Windows Command Processor` (`cmd.exe`)

## 2. Bukti Tabel Perintah Internal (`.rdata` `0x71B00 – 0x71E58`)
Seluruh **45 perintah internal** sudah diimplementasikan **penuh** di `CmdInterpreter.kt` (tanpa `[TODO]` stub):

1. `ASSOC` — Tabel asosiasi ekstensi file (tersimpan di `SharedPreferences`)
2. `BREAK` — Toggle `ON`/`OFF`
3. `CALL` — Eksekusi `.bat`/`.cmd` dan subrutin `:label` (`%1..%9`, `%*`, `%~dp0`)
4. `CD` / `CHDIR` — Mendukung `/D`, `..`, `\`, drive `C:`/`D:`
5. `CLS` — Bersihkan layar konsol
6. `COLOR` — Palet 16 warna Windows (`00`–`FF`)
7. `COPY` — Salin file, wildcard `*`/`?`, dan penggabungan `a+b out`
8. `DATE` — Tanggal sistem (`/T`)
9. `DEL` / `ERASE` — Hapus file, wildcard, dan `/S`
10. `DIR` — `/B`, `/W`, `/S`, `/AD`, `/A-D`, `/O:N|-N|S|-S|D|-D`, wildcard
11. `DPATH` — Get/set data search path
12. `ECHO` — `ON`, `OFF`, `ECHO.`, `ECHO teks`
13. `ENDLOCAL` — Pulihkan snapshot env, folder, `delayedExpansion`, dan `echoOn`
14. `EXIT` — Mendukung `/B [kode]` atau keluar aplikasi
15. `FOR` — Mendukung daftar item, `/L`, `/D`, `/F`
16. `FTYPE` — Tabel perintah tipe file (tersimpan di `SharedPreferences`)
17. `GOTO` — Lompat ke `:label` atau `:EOF`
18. `IF` — `/I`, `NOT`, `EXIST`, `DEFINED`, `ERRORLEVEL`, `CMDEXTVERSION`, `==`, `EQU/NEQ/LSS/LEQ/GTR/GEQ`, `ELSE`
19. `KEYS` — Toggle `ON`/`OFF`
20. `MD` / `MKDIR` — Buat folder rekursif
21. `MKLINK` — Symbolic link POSIX via `Os.symlink`
22. `MOVE` — Pindah/ganti nama file & folder
23. `PATH` — Get/set `PATH`
24. `PAUSE` — Tunggu input tombol interaktif
25. `POPD` — Pulihkan direktori dari stack
26. `PROMPT` — `$P`, `$G`, `$L`, `$B`, `$N`, `$D`, `$T`, `$Q`, `$S`, `$V`, `$_`, `$$`
27. `PUSHD` — Simpan & pindah direktori
28. `RD` / `RMDIR` — Hapus folder (`/S`)
29. `REM` — Komentar batch (`REM /?`)
30. `REN` / `RENAME` — Ganti nama file/folder
31. `SET` — List, filter, set, hapus, **`SET /A`** parser aritmatika rekursif (`+ - * / % ( )`), dan **`SET /P`** input interaktif
32. `SETLOCAL` — Simpan snapshot environment & `ENABLEDELAYEDEXPANSION`
33. `SHIFT` — Geser parameter posisi batch
34. `START` — Buka URL atau file lokal via `FileProvider` Android Intent
35. `TIME` — Waktu sistem (`/T`)
36. `TITLE` — Ubah judul window bar
37. `TYPE` — Tampilkan satu atau beberapa file teks
38. `VER` — `Microsoft Windows [Version 10.0.28000.3614]`
39. `VERIFY` — Toggle `ON`/`OFF`
40. `VOL` — Label volume dan kapasitas storage C:/D:

Plus utilitas pipeline: `FIND`, `FINDSTR`, `SORT`, `MORE`, `CHCP`, `WHOAMI`, `HOSTNAME`, `ANDROID`, `HELP`, pipe (`|`), chaining (`&&`, `||`, `&`), redirection (`>`, `>>`), dan autocomplete `TAB`.
