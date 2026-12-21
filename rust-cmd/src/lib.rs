use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jstring, JNI_TRUE};
use jni::JNIEnv;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static ENGINE: Mutex<Option<CmdEngine>> = Mutex::new(None);

#[derive(Clone)]
struct EnvSnapshot {
    env: BTreeMap<String, String>,
    dir: PathBuf,
    delayed_expansion: bool,
    echo_on: bool,
}

struct CmdEngine {
    env: BTreeMap<String, String>,
    assoc: BTreeMap<String, String>,
    ftype: BTreeMap<String, String>,
    local_stack: Vec<EnvSnapshot>,
    dir_stack: Vec<PathBuf>,
    history: Vec<String>,
    subst_drives: BTreeMap<char, PathBuf>,
    reg: BTreeMap<String, String>,
    vol_label: String,
    current_dir: PathBuf,
    c_root: PathBuf,
    d_root: PathBuf,
    model: String,
    android_ver: String,
    echo_on: bool,
    delayed_expansion: bool,
    verify_on: bool,
    break_on: bool,
    keys_on: bool,
    dpath_value: String,
    code_page: u32,
    error_level: i32,
    actions: Vec<String>,
    rand_state: u64,
}

impl CmdEngine {
    fn new(c_root: &str, d_root: &str, model: &str, android_ver: &str, has_storage: bool) -> Self {
        let c_path = PathBuf::from(c_root);
        let d_path = PathBuf::from(d_root);
        let start_dir = if has_storage && c_path.exists() {
            c_path.clone()
        } else if d_path.exists() {
            d_path.clone()
        } else {
            PathBuf::from("/")
        };

        let mut env = BTreeMap::new();
        env.insert("COMSPEC".to_string(), "C:\\Windows\\system32\\cmd.exe".to_string());
        env.insert("PATHEXT".to_string(), ".COM;.EXE;.BAT;.CMD".to_string());
        env.insert("PATH".to_string(), "C:\\Windows\\system32;C:\\Windows;/system/bin".to_string());
        env.insert("PROMPT".to_string(), "$P$G".to_string());
        env.insert("CMDEXTVERSION".to_string(), "2".to_string());
        env.insert("OS".to_string(), "Windows_NT".to_string());
        env.insert("USERPROFILE".to_string(), "C:\\Users\\Android".to_string());
        env.insert("USERNAME".to_string(), "Android".to_string());
        env.insert("COMPUTERNAME".to_string(), model.replace(' ', "_").to_uppercase());
        env.insert("SYSTEMROOT".to_string(), "C:\\Windows".to_string());
        env.insert("WINDIR".to_string(), "C:\\Windows".to_string());
        env.insert("HOME".to_string(), start_dir.to_string_lossy().to_string());

        let mut assoc = BTreeMap::new();
        assoc.insert(".txt".to_string(), "txtfile".to_string());
        assoc.insert(".log".to_string(), "txtfile".to_string());
        assoc.insert(".bat".to_string(), "batfile".to_string());
        assoc.insert(".cmd".to_string(), "cmdfile".to_string());
        assoc.insert(".jpg".to_string(), "jpegfile".to_string());
        assoc.insert(".jpeg".to_string(), "jpegfile".to_string());
        assoc.insert(".png".to_string(), "pngfile".to_string());
        assoc.insert(".pdf".to_string(), "pdffile".to_string());
        assoc.insert(".apk".to_string(), "apkfile".to_string());

        let mut ftype = BTreeMap::new();
        ftype.insert("txtfile".to_string(), "android.intent.action.VIEW \"%1\"".to_string());
        ftype.insert("batfile".to_string(), "C:\\Windows\\system32\\cmd.exe /c \"%1\" %*".to_string());
        ftype.insert("cmdfile".to_string(), "C:\\Windows\\system32\\cmd.exe /c \"%1\" %*".to_string());
        ftype.insert("jpegfile".to_string(), "android.intent.action.VIEW \"%1\"".to_string());
        ftype.insert("pngfile".to_string(), "android.intent.action.VIEW \"%1\"".to_string());
        ftype.insert("pdffile".to_string(), "android.intent.action.VIEW \"%1\"".to_string());
        ftype.insert("apkfile".to_string(), "android.intent.action.VIEW \"%1\"".to_string());

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B97F4A7C15);

        let mut eng = Self {
            env,
            assoc,
            ftype,
            local_stack: Vec::new(),
            dir_stack: Vec::new(),
            history: Vec::new(),
            subst_drives: BTreeMap::new(),
            reg: BTreeMap::new(),
            vol_label: "ANDROID_STORAGE".to_string(),
            current_dir: start_dir,
            c_root: c_path,
            d_root: d_path,
            model: model.to_string(),
            android_ver: android_ver.to_string(),
            echo_on: true,
            delayed_expansion: false,
            verify_on: false,
            break_on: false,
            keys_on: false,
            dpath_value: String::new(),
            code_page: 65001,
            error_level: 0,
            actions: Vec::new(),
            rand_state: seed,
        };
        eng.load_persisted_maps();
        eng
    }

    fn assoc_file(&self) -> PathBuf {
        self.d_root.join(".cmd_assoc.ini")
    }

    fn ftype_file(&self) -> PathBuf {
        self.d_root.join(".cmd_ftype.ini")
    }

    fn load_persisted_maps(&mut self) {
        if let Ok(text) = fs::read_to_string(self.assoc_file()) {
            for line in text.lines() {
                if let Some(eq) = line.find('=') {
                    let k = line[..eq].trim().to_lowercase();
                    let v = line[eq + 1..].trim().to_string();
                    if !k.is_empty() && !v.is_empty() {
                        self.assoc.insert(k, v);
                    }
                }
            }
        }
        if let Ok(text) = fs::read_to_string(self.d_root.join(".cmd_env.ini")) {
            for line in text.lines() {
                if let Some(eq) = line.find('=') {
                    let k = line[..eq].trim().to_string();
                    let v = line[eq + 1..].to_string();
                    if !k.is_empty() {
                        self.env.insert(k, v);
                    }
                }
            }
        }
        if let Ok(text) = fs::read_to_string(self.d_root.join(".cmd_reg.ini")) {
            for line in text.lines() {
                if let Some(eq) = line.find('=') {
                    let k = line[..eq].trim().to_string();
                    let v = line[eq + 1..].to_string();
                    if !k.is_empty() {
                        self.reg.insert(k, v);
                    }
                }
            }
        }
        if let Ok(text) = fs::read_to_string(self.ftype_file()) {
            for line in text.lines() {
                if let Some(eq) = line.find('=') {
                    let k = line[..eq].trim().to_string();
                    let v = line[eq + 1..].trim().to_string();
                    if !k.is_empty() && !v.is_empty() {
                        self.ftype.insert(k, v);
                    }
                }
            }
        }
    }

    fn save_assoc(&self) {
        let _ = fs::create_dir_all(&self.d_root);
        let body = self
            .assoc
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<String>>()
            .join("\n");
        let _ = fs::write(self.assoc_file(), body);
    }

    fn save_ftype(&self) {
        let _ = fs::create_dir_all(&self.d_root);
        let body = self
            .ftype
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<String>>()
            .join("\n");
        let _ = fs::write(self.ftype_file(), body);
    }

    fn next_rand(&mut self) -> u32 {
        self.rand_state = self
            .rand_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.rand_state >> 32) & 0x7FFF) as u32
    }

    fn current_epoch_parts() -> (u64, u64, u64, u64, u64, u64) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let tod = secs % 86400;
        let hour = tod / 3600;
        let min = (tod % 3600) / 60;
        let sec = tod % 60;

        let z = (secs / 86400) as i64 + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = (z - era * 146097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if m <= 2 { y + 1 } else { y };
        (year as u64, m, d, hour, min, sec)
    }

    fn format_date() -> String {
        let (y, m, d, _, _, _) = Self::current_epoch_parts();
        format!("{:02}/{:02}/{:04}", m, d, y)
    }

    fn format_time() -> String {
        let (_, _, _, h, min, s) = Self::current_epoch_parts();
        format!("{:02}:{:02}:{:02}.00", h, min, s)
    }

    fn to_virtual_path(&self, path: &Path) -> String {
        let abs = path.to_string_lossy();
        let c_str = self.c_root.to_string_lossy();
        let d_str = self.d_root.to_string_lossy();
        if abs.starts_with(c_str.as_ref()) {
            let rel = abs[c_str.len()..].replace('/', "\\");
            if rel.is_empty() {
                "C:\\".to_string()
            } else {
                format!("C:{}", rel)
            }
        } else if abs.starts_with(d_str.as_ref()) {
            let rel = abs[d_str.len()..].replace('/', "\\");
            if rel.is_empty() {
                "D:\\".to_string()
            } else {
                format!("D:{}", rel)
            }
        } else {
            abs.replace('/', "\\")
        }
    }

    fn resolve_path(&self, input: &str) -> PathBuf {
        let clean = input.trim().trim_matches('"');
        if clean.starts_with('/') {
            return normalize_path(Path::new(clean));
        }
        let bytes = clean.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
            let drive = (bytes[0] as char).to_ascii_uppercase();
            let rest = clean[2..].replace('\\', "/");
            let trimmed = rest.trim_start_matches('/');
            let base = match drive {
                'C' => &self.c_root,
                'D' => &self.d_root,
                other => self.subst_drives.get(&other).unwrap_or(&self.current_dir),
            };
            return if trimmed.is_empty() {
                base.clone()
            } else {
                normalize_path(&base.join(trimmed))
            };
        }
        if clean == "\\" {
            return self.c_root.clone();
        }
        let rel = clean.replace('\\', "/");
        normalize_path(&self.current_dir.join(rel))
    }

    fn get_prompt(&self) -> String {
        let tpl = self.env.get("PROMPT").map(|s| s.as_str()).unwrap_or("$P$G");
        let vp = self.to_virtual_path(&self.current_dir);
        let drive: String = vp.chars().take(2).collect();
        let date = Self::format_date();
        let time = Self::format_time();
        tpl.replace("$P", &vp)
            .replace("$p", &vp)
            .replace("$G", ">")
            .replace("$g", ">")
            .replace("$L", "<")
            .replace("$l", "<")
            .replace("$B", "|")
            .replace("$b", "|")
            .replace("$N", &drive)
            .replace("$n", &drive)
            .replace("$D", &date)
            .replace("$d", &date)
            .replace("$T", &time)
            .replace("$t", &time)
            .replace("$Q", "=")
            .replace("$S", " ")
            .replace("$V", "Microsoft Windows [Version 10.0.28000.3614]")
            .replace("$_", "\n")
            .replace("$$", "$")
    }

    fn resolve_var_expr(&mut self, expr: &str) -> Option<String> {
        let (name_part, mod_part) = match expr.split_once(':') {
            Some((n, m)) => (n, Some(m)),
            None => (expr, None),
        };
        let upper = name_part.to_uppercase();
        let base = match upper.as_str() {
            "CD" => Some(self.to_virtual_path(&self.current_dir)),
            "ERRORLEVEL" => Some(self.error_level.to_string()),
            "RANDOM" => Some(self.next_rand().to_string()),
            "DATE" => Some(Self::format_date()),
            "TIME" => Some(Self::format_time()),
            _ => self.get_env_ci(name_part),
        }?;
        let Some(m) = mod_part else {
            return Some(base);
        };
        // Substring modifier: %VAR:~start,len%
        if let Some(slice_spec) = m.strip_prefix('~') {
            let cs: Vec<char> = base.chars().collect();
            let total = cs.len() as isize;
            let (s_str, l_str) = match slice_spec.split_once(',') {
                Some((a, b)) => (a.trim(), Some(b.trim())),
                None => (slice_spec.trim(), None),
            };
            let start_raw = s_str.parse::<isize>().unwrap_or(0);
            let start = if start_raw < 0 { (total + start_raw).max(0) } else { start_raw.min(total) } as usize;
            let end = if let Some(ls) = l_str {
                let len_raw = ls.parse::<isize>().unwrap_or(0);
                if len_raw < 0 {
                    (total + len_raw).max(start as isize) as usize
                } else {
                    (start + len_raw as usize).min(cs.len())
                }
            } else {
                cs.len()
            };
            return Some(cs[start..end].iter().collect());
        }
        // Replace modifier: %VAR:old=new%
        if let Some((old, new_s)) = m.split_once('=') {
            if !old.is_empty() {
                let low_base = base.to_lowercase();
                let low_old = old.to_lowercase();
                let mut res = String::new();
                let mut pos = 0;
                while let Some(rel) = low_base[pos..].find(&low_old) {
                    res.push_str(&base[pos..pos + rel]);
                    res.push_str(new_s);
                    pos += rel + old.len();
                }
                res.push_str(&base[pos..]);
                return Some(res);
            }
        }
        Some(base)
    }

    fn expand_vars(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '%' {
                if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                    if rel_end > 0 {
                        let expr: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                        if let Some(v) = self.resolve_var_expr(&expr) {
                            out.push_str(&v);
                            i += rel_end + 2;
                            continue;
                        }
                    }
                }
            }
            if self.delayed_expansion && chars[i] == '!' {
                if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '!') {
                    if rel_end > 0 {
                        let expr: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                        let v = self.resolve_var_expr(&expr).unwrap_or_default();
                        out.push_str(&v);
                        i += rel_end + 2;
                        continue;
                    }
                }
            }
            out.push(chars[i]);
            i += 1;
        }
        out
    }

    fn get_env_ci(&self, key: &str) -> Option<String> {
        self.env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
    }

    fn set_env(&mut self, key: &str, value: &str) {
        if value.is_empty() {
            self.env.retain(|k, _| !k.eq_ignore_ascii_case(key));
        } else {
            self.env.insert(key.to_string(), value.to_string());
        }
    }

    fn run_line(&mut self, raw_line: &str, from_batch: bool) -> String {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if !from_batch {
            self.history.push(trimmed.to_string());
        }

        // Direct Linux shell escape: !command
        if let Some(sh_cmd) = trimmed.strip_prefix('!') {
            return self.run_android_shell(sh_cmd.trim());
        }

        let segments = split_chained(trimmed);
        let mut out = String::new();
        for (idx, (op, seg)) in segments.into_iter().enumerate() {
            if idx > 0 {
                if op == "&&" && self.error_level != 0 {
                    continue;
                }
                if op == "||" && self.error_level == 0 {
                    continue;
                }
            }
            let res = self.run_pipeline(seg.trim());
            if !res.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&res);
            }
        }
        out
    }

    fn run_pipeline(&mut self, cmd_line: &str) -> String {
        let stages = split_pipe(cmd_line);
        let mut stdin: Option<String> = None;
        let mut output = String::new();
        for stage in stages {
            output = self.run_single_redirect(stage.trim(), stdin.as_deref());
            stdin = Some(output.clone());
        }
        output
    }

    fn run_single_redirect(&mut self, line: &str, stdin: Option<&str>) -> String {
        if line.is_empty() {
            return String::new();
        }
        let redir = parse_redirects(line);
        let effective_stdin: Option<String> = match &redir.in_file {
            Some(in_path) => match fs::read_to_string(self.resolve_path(in_path)) {
                Ok(c) => Some(c),
                Err(_) => {
                    self.error_level = 1;
                    return format!("The system cannot find the file specified: {}", in_path);
                }
            },
            None => stdin.map(|s| s.to_string()),
        };

        let expanded = self.expand_vars(redir.cmd.trim());
        let output = self.run_single(&expanded, effective_stdin.as_deref());

        if let Some(err_path) = redir.err_file {
            let p = self.resolve_path(&err_path);
            if let Some(parent) = p.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let content = if self.error_level != 0 {
                format!("{}\n", output)
            } else {
                String::new()
            };
            let _ = if redir.err_append {
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&p)
                    .and_then(|mut f| f.write_all(content.as_bytes()))
            } else {
                fs::write(&p, content)
            };
            if self.error_level != 0 && redir.out_file.is_none() {
                return String::new();
            }
        }

        if let Some(t) = redir.out_file {
            let path = self.resolve_path(&t);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let res = if redir.out_append {
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .and_then(|mut f| writeln!(f, "{}", output))
            } else {
                fs::write(&path, format!("{}\n", output))
            };
            return match res {
                Ok(_) => String::new(),
                Err(e) => {
                    self.error_level = 1;
                    format!("Access is denied: {}", e)
                }
            };
        }
        output
    }

    fn run_single(&mut self, line: &str, stdin: Option<&str>) -> String {
        if line.is_empty() {
            return String::new();
        }
        if let Some(rest) = line.strip_prefix('@') {
            return self.run_single(rest.trim_start(), stdin);
        }
        if line.starts_with(':') {
            return String::new();
        }

        let (cmd_name, args_raw) = if let Some(pos) = line.find(char::is_whitespace) {
            (&line[..pos], line[pos + 1..].trim_start())
        } else if line.eq_ignore_ascii_case("CD..") || line.eq_ignore_ascii_case("CHDIR..") {
            ("CD", "..")
        } else if line.eq_ignore_ascii_case("CD\\") {
            ("CD", "\\")
        } else {
            (line, "")
        };

        let upper = cmd_name.to_uppercase();
        match upper.as_str() {
            "ECHO" | "ECHO." => self.cmd_echo(cmd_name, args_raw),
            "CLS" => {
                self.actions.push("CLS".to_string());
                self.error_level = 0;
                String::new()
            }
            "DIR" => self.cmd_dir(args_raw),
            "TREE" => self.cmd_tree(args_raw),
            "WHERE" => self.cmd_where(args_raw),
            "ATTRIB" => self.cmd_attrib(args_raw),
            "CD" | "CHDIR" => self.cmd_cd(args_raw),
            "MD" | "MKDIR" => self.cmd_mkdir(args_raw),
            "RD" | "RMDIR" => self.cmd_rmdir(args_raw),
            "TYPE" => self.cmd_type(args_raw),
            "COPY" => self.cmd_copy(args_raw),
            "MOVE" => self.cmd_move(args_raw),
            "REN" | "RENAME" => self.cmd_rename(args_raw),
            "DEL" | "ERASE" => self.cmd_del(args_raw),
            "FC" | "COMP" => self.cmd_fc(args_raw),
            "SET" => self.cmd_set(args_raw),
            "SETLOCAL" => {
                self.local_stack.push(EnvSnapshot {
                    env: self.env.clone(),
                    dir: self.current_dir.clone(),
                    delayed_expansion: self.delayed_expansion,
                    echo_on: self.echo_on,
                });
                let au = args_raw.to_uppercase();
                if au.contains("ENABLEDELAYEDEXPANSION") {
                    self.delayed_expansion = true;
                } else if au.contains("DISABLEDELAYEDEXPANSION") {
                    self.delayed_expansion = false;
                }
                self.error_level = 0;
                String::new()
            }
            "ENDLOCAL" => {
                if let Some(snap) = self.local_stack.pop() {
                    self.env = snap.env;
                    self.delayed_expansion = snap.delayed_expansion;
                    self.echo_on = snap.echo_on;
                    if snap.dir.exists() {
                        self.current_dir = snap.dir;
                    }
                }
                self.error_level = 0;
                String::new()
            }
            "PUSHD" => {
                self.dir_stack.push(self.current_dir.clone());
                self.cmd_cd(args_raw)
            }
            "POPD" => {
                if let Some(prev) = self.dir_stack.pop() {
                    if prev.exists() {
                        self.current_dir = prev;
                    }
                    self.error_level = 0;
                } else {
                    self.error_level = 1;
                }
                String::new()
            }
            "PATH" => {
                if args_raw.is_empty() {
                    format!("PATH={}", self.env.get("PATH").cloned().unwrap_or_default())
                } else {
                    self.set_env("PATH", args_raw);
                    self.error_level = 0;
                    String::new()
                }
            }
            "DPATH" => {
                if args_raw.is_empty() {
                    if self.dpath_value.is_empty() {
                        "No data search path specified.".to_string()
                    } else {
                        format!("DPATH={}", self.dpath_value)
                    }
                } else {
                    self.dpath_value = args_raw.to_string();
                    self.error_level = 0;
                    String::new()
                }
            }
            "PROMPT" => {
                let p = if args_raw.is_empty() { "$P$G" } else { args_raw };
                self.set_env("PROMPT", p);
                self.error_level = 0;
                String::new()
            }
            "TITLE" => {
                let t = if args_raw.is_empty() {
                    "C:\\Windows\\system32\\cmd.exe"
                } else {
                    args_raw
                };
                self.actions.push(format!("TITLE:{}", t));
                self.error_level = 0;
                String::new()
            }
            "COLOR" => self.cmd_color(args_raw),
            "VER" => {
                self.error_level = 0;
                "Microsoft Windows [Version 10.0.28000.3614]".to_string()
            }
            "VOL" => self.cmd_vol(args_raw),
            "DATE" => {
                self.error_level = 0;
                let d = Self::format_date();
                if args_raw.to_uppercase().contains("/T") {
                    d
                } else {
                    format!("The current date is: {}", d)
                }
            }
            "TIME" => {
                self.error_level = 0;
                let t = Self::format_time();
                if args_raw.to_uppercase().contains("/T") {
                    t
                } else {
                    format!("The current time is: {}", t)
                }
            }
            "TIMEOUT" | "SLEEP" => {
                let secs = tokenize(args_raw)
                    .into_iter()
                    .find_map(|tok| tok.parse::<u64>().ok())
                    .unwrap_or(1)
                    .min(30);
                thread::sleep(Duration::from_secs(secs));
                self.error_level = 0;
                String::new()
            }
            "PAUSE" => {
                self.error_level = 0;
                self.actions
                    .push("PAUSE:Press any key to continue . . . ".to_string());
                String::new()
            }
            "REM" => {
                if args_raw.trim() == "/?" {
                    "Records comments (remarks) in a batch file.\n\n  REM [comment]".to_string()
                } else {
                    self.error_level = 0;
                    String::new()
                }
            }
            "VERIFY" => self.toggle_flag("VERIFY", args_raw, 'V'),
            "BREAK" => self.toggle_flag("BREAK", args_raw, 'B'),
            "KEYS" => self.toggle_flag("KEYS", args_raw, 'K'),
            "ASSOC" => self.cmd_assoc(args_raw),
            "FTYPE" => self.cmd_ftype(args_raw),
            "IF" => self.cmd_if(args_raw),
            "FOR" => self.cmd_for(args_raw),
            "CALL" => self.cmd_call(args_raw),
            "GOTO" => {
                self.error_level = 1;
                "GOTO is valid only inside batch scripts (.bat/.cmd).".to_string()
            }
            "SHIFT" => {
                self.error_level = 0;
                String::new()
            }
            "START" => {
                let target = args_raw.trim().trim_matches('"');
                if target.is_empty() {
                    "Usage: START <url or existing file path>".to_string()
                } else if target.starts_with("http://") || target.starts_with("https://") {
                    self.actions.push(format!("START:{}", target));
                    self.error_level = 0;
                    String::new()
                } else if target.starts_with("www.") {
                    self.actions.push(format!("START:https://{}", target));
                    self.error_level = 0;
                    String::new()
                } else {
                    let p = self.resolve_path(target);
                    if !p.exists() {
                        self.error_level = 1;
                        format!(
                            "The system cannot find the file specified: {}\nTip: untuk download URL pakai CURL -O https://contoh.com/file",
                            target
                        )
                    } else {
                        self.actions
                            .push(format!("START:{}", p.to_string_lossy()));
                        self.error_level = 0;
                        String::new()
                    }
                }
            }
            "MKLINK" => self.cmd_mklink(args_raw),
            "EXIT" => {
                let clean = args_raw.replace("/B", "").replace("/b", "");
                self.error_level = clean.trim().parse::<i32>().unwrap_or(0);
                if !args_raw.to_uppercase().contains("/B") {
                    self.actions.push("EXIT".to_string());
                }
                String::new()
            }
            "FIND" | "FINDSTR" => self.cmd_find(args_raw, stdin),
            "SORT" => self.cmd_sort(args_raw, stdin),
            "MORE" => self.cmd_more(args_raw, stdin),
            "CHCP" => self.cmd_chcp(args_raw),
            "WHOAMI" => {
                self.error_level = 0;
                format!(
                    "{}\\{}",
                    self.env.get("COMPUTERNAME").cloned().unwrap_or_default(),
                    self.env.get("USERNAME").cloned().unwrap_or_default()
                )
            }
            "HOSTNAME" => {
                self.error_level = 0;
                self.env
                    .get("COMPUTERNAME")
                    .cloned()
                    .unwrap_or_else(|| "ANDROID".to_string())
            }
            // Non-.exe Windows system utilities bridged natively to Android
            "PING" => self.cmd_ping(args_raw),
            "IPCONFIG" => self.cmd_ipconfig(args_raw),
            "TASKLIST" => self.run_android_shell("ps -A"),
            "SYSTEMINFO" => self.cmd_systeminfo(),
            "WINVER" => {
                self.error_level = 0;
                format!("CMD Rust Native Engine (target spec: cmd.exe 10.0.28000.3614)\nHost OS: Android {} ({})", self.android_ver, self.model)
            }
            "NSLOOKUP" => self.cmd_nslookup(args_raw),
            "CURL" | "WGET" => self.cmd_curl(args_raw),
            "TRACERT" => self.cmd_tracert(args_raw),
            "PATHPING" => {
                let target = tokenize(args_raw).into_iter().find(|t| !t.starts_with('-')).unwrap_or_default();
                if target.is_empty() {
                    self.error_level = 1;
                    "Usage: PATHPING <host>".to_string()
                } else {
                    self.run_android_shell(&format!("ip route 2>/dev/null; echo ---; ping -c 4 {}", shell_escape(&target)))
                }
            }
            "NETSTAT" => self.cmd_netstat(args_raw),
            "ARP" => fs::read_to_string("/proc/net/arp").unwrap_or_else(|_| self.run_android_shell("ip neigh")),
            "ROUTE" => self.run_android_shell("ip route 2>/dev/null || cat /proc/net/route"),
            "GETMAC" => self.cmd_getmac(),
            "TELNET" => self.cmd_telnet(args_raw),
            "NETSH" => self.run_android_shell("ip addr show 2>/dev/null; echo ---; ip route 2>/dev/null"),
            "TASKKILL" => self.cmd_taskkill(args_raw),
            "POWERCFG" => self.cmd_powercfg(),
            "TZUTIL" => self.run_android_shell("getprop persist.sys.timezone"),
            "XCOPY" | "ROBOCOPY" => self.cmd_xcopy(args_raw),
            "SUBST" => self.cmd_subst(args_raw),
            "LABEL" => {
                let lbl = args_raw.trim();
                if lbl.is_empty() {
                    format!("Volume in drive C is {}", self.vol_label)
                } else {
                    self.vol_label = lbl.to_string();
                    self.error_level = 0;
                    String::new()
                }
            }
            "FSUTIL" => self.cmd_fsutil(args_raw),
            "CHKDSK" | "DISKPART" => {
                self.error_level = 1;
                format!("'{}' is not supported on Android (no raw block device access without root). Use 'FSUTIL' or 'SH df -h' to view free space.", upper)
            }
            "ICACLS" | "CACLS" => self.cmd_icacls(args_raw),
            "REPLACE" => {
                self.error_level = 1;
                "REPLACE is not implemented separately. Use COPY /Y <src> <dst> or XCOPY.".to_string()
            }
            "TAR" | "EXPAND" => self.run_android_shell(&format!("tar {}", args_raw)),
            "CLIP" => {
                let text = stdin.unwrap_or(args_raw);
                self.actions.push(format!("CLIP:{}", text.replace('\u{0002}', " ")));
                self.error_level = 0;
                String::new()
            }
            "SETX" => self.cmd_setx(args_raw),
            "CHOICE" => self.cmd_choice(args_raw),
            "DOSKEY" => {
                if args_raw.to_uppercase().contains("/HISTORY") {
                    self.error_level = 0;
                    self.history.join("\n")
                } else {
                    self.error_level = 0;
                    "DOSKEY active. Use DOSKEY /HISTORY to view command history.".to_string()
                }
            }
            "MODE" => {
                self.error_level = 1;
                "MODE is not supported on Android (no Win32 console/COM/LPT device driver). Font size can be adjusted in Settings.".to_string()
            }
            "REG" => self.cmd_reg(args_raw),
            "PKG" => self.cmd_pkg(args_raw),
            "DISPLAY" | "VIEWER" => self.cmd_display(args_raw),
            "FORMAT" => {
                self.error_level = 1;
                "FORMAT is disabled for safety on Android storage.".to_string()
            }
            "SHUTDOWN" => {
                self.error_level = 1;
                "SHUTDOWN requires Android system/root privileges.".to_string()
            }
            "COMPACT" | "CIPHER" | "TAKEOWN" | "SC" | "SCHTASKS" => {
                self.error_level = 1;
                format!("'{}' is a Windows-only OS tool and is not available on Android.", upper)
            }
            // Direct Linux shell gateway
            "SH" | "BASH" => {
                if args_raw.is_empty() {
                    "Usage: SH <perintah Linux Android> (contoh: SH ls -la, SH getprop)".to_string()
                } else {
                    self.run_android_shell(args_raw)
                }
            }
            "ANDROID" => self.cmd_android(),
            "HELP" => self.cmd_help(),
            _ => {
                let ub = upper.as_bytes();
                if ub.len() == 2 && ub[1] == b':' && ub[0].is_ascii_alphabetic() {
                    return self.switch_drive(ub[0] as char);
                }
                if let Some(script) = self.resolve_script(cmd_name) {
                    let ext = script
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if ext == "bat" || ext == "cmd" {
                        let args = tokenize(args_raw);
                        return self.run_batch_file(&script, &args);
                    } else if ext == "sh" {
                        let escaped = shell_escape(&script.to_string_lossy());
                        let rest = args_raw;
                        return self.run_android_shell(&format!("sh {} {}", escaped, rest));
                    } else if ext == "ps1" || ext == "vbs" {
                        self.error_level = 1;
                        return format!(
                            "File .{} terdeteksi, tetapi runtime PowerShell/VBScript Windows tidak tersedia di Android.",
                            ext
                        );
                    }
                }
                // Automatic fallback to Android /system/bin commands (ls, cat, uname, df, etc.)
                if is_android_bin_exists(cmd_name) {
                    return self.run_android_shell(line);
                }
                if cmd_name.to_lowercase().ends_with(".exe") {
                    self.error_level = 9009;
                    return format!(
                        "'{}' is a Windows PE executable (.exe) and cannot run natively on Android.",
                        cmd_name
                    );
                }
                self.error_level = 9009;
                format!(
                    "'{}' is not recognized as an internal or external command,\noperable program or batch file.",
                    cmd_name
                )
            }
        }
    }

    fn run_android_shell(&mut self, cmd: &str) -> String {
        match Command::new("/system/bin/sh")
            .arg("-c")
            .arg(cmd)
            .current_dir(&self.current_dir)
            .output()
        {
            Ok(out) => {
                self.error_level = out.status.code().unwrap_or(1);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let mut combined = String::new();
                if !stdout.is_empty() {
                    combined.push_str(&stdout);
                }
                if !stderr.is_empty() {
                    if !combined.is_empty() && !combined.ends_with('\n') {
                        combined.push('\n');
                    }
                    combined.push_str(&stderr);
                }
                combined.trim_end().to_string()
            }
            Err(e) => {
                self.error_level = 1;
                format!("Shell error: {}", e)
            }
        }
    }

    fn toggle_flag(&mut self, name: &str, args: &str, which: char) -> String {
        let state = match which {
            'V' => &mut self.verify_on,
            'B' => &mut self.break_on,
            _ => &mut self.keys_on,
        };
        match args.trim().to_uppercase().as_str() {
            "" => {
                self.error_level = 0;
                format!("{} is {}.", name, if *state { "on" } else { "off" })
            }
            "ON" => {
                *state = true;
                self.error_level = 0;
                String::new()
            }
            "OFF" => {
                *state = false;
                self.error_level = 0;
                String::new()
            }
            _ => {
                self.error_level = 1;
                "The syntax of the command is incorrect.".to_string()
            }
        }
    }

    fn cmd_echo(&mut self, cmd_name: &str, args: &str) -> String {
        if cmd_name.eq_ignore_ascii_case("ECHO.") {
            return String::new();
        }
        if args.is_empty() {
            return format!("ECHO is {}.", if self.echo_on { "on" } else { "off" });
        }
        if args.eq_ignore_ascii_case("ON") {
            self.echo_on = true;
            return String::new();
        }
        if args.eq_ignore_ascii_case("OFF") {
            self.echo_on = false;
            return String::new();
        }
        self.error_level = 0;
        args.to_string()
    }

    fn cmd_assoc(&mut self, args: &str) -> String {
        let t = args.trim();
        self.error_level = 0;
        if t.is_empty() {
            return self
                .assoc
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect::<Vec<String>>()
                .join("\n");
        }
        if let Some(eq) = t.find('=') {
            let ext = t[..eq].trim().to_lowercase();
            let ft = t[eq + 1..].trim();
            if ft.is_empty() {
                self.assoc.remove(&ext);
                self.save_assoc();
                String::new()
            } else {
                self.assoc.insert(ext.clone(), ft.to_string());
                self.save_assoc();
                format!("{}={}", ext, ft)
            }
        } else {
            let k = t.to_lowercase();
            match self.assoc.get(&k) {
                Some(v) => format!("{}={}", t, v),
                None => {
                    self.error_level = 1;
                    format!("File association not found for extension {}", t)
                }
            }
        }
    }

    fn cmd_ftype(&mut self, args: &str) -> String {
        let t = args.trim();
        self.error_level = 0;
        if t.is_empty() {
            return self
                .ftype
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect::<Vec<String>>()
                .join("\n");
        }
        if let Some(eq) = t.find('=') {
            let ft = t[..eq].trim().to_string();
            let cmd = t[eq + 1..].trim();
            if cmd.is_empty() {
                self.ftype.remove(&ft);
                self.save_ftype();
                String::new()
            } else {
                self.ftype.insert(ft.clone(), cmd.to_string());
                self.save_ftype();
                format!("{}={}", ft, cmd)
            }
        } else {
            match self.ftype.get(t) {
                Some(v) => format!("{}={}", t, v),
                None => {
                    self.error_level = 1;
                    format!(
                        "File type '{}' not found or no open command associated with it.",
                        t
                    )
                }
            }
        }
    }

    fn cmd_vol(&mut self, args: &str) -> String {
        self.error_level = 0;
        let drive = args
            .trim()
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .unwrap_or('C');
        format!(
            " Volume in drive {} is {}\n Volume Serial Number is 1000-2800",
            drive,
            self.vol_label
        )
    }

    fn cmd_color(&mut self, args: &str) -> String {
        let code = args.trim().to_uppercase();
        if code.is_empty() {
            self.actions.push("COLOR:#0C0C0C:#CCCCCC".to_string());
            self.error_level = 0;
            return String::new();
        }
        let chars: Vec<char> = code.chars().collect();
        if chars.len() != 2 || chars[0] == chars[1] {
            self.error_level = 1;
            return "Invalid color attribute. Example: COLOR 0A, COLOR 1F, COLOR 07.".to_string();
        }
        match (win_color(chars[0]), win_color(chars[1])) {
            (Some(bg), Some(fg)) => {
                self.actions.push(format!("COLOR:{}:{}", bg, fg));
                self.error_level = 0;
                String::new()
            }
            _ => {
                self.error_level = 1;
                "Invalid color attribute. Example: COLOR 0A, COLOR 1F, COLOR 07.".to_string()
            }
        }
    }

    fn cmd_dir(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        let bare = tokens.iter().any(|t| t.eq_ignore_ascii_case("/B"));
        let wide = tokens.iter().any(|t| t.eq_ignore_ascii_case("/W"));
        let recursive = tokens.iter().any(|t| t.eq_ignore_ascii_case("/S"));
        let dirs_only = tokens.iter().any(|t| t.eq_ignore_ascii_case("/AD"));
        let files_only = tokens.iter().any(|t| t.eq_ignore_ascii_case("/A-D"));
        let sort_opt = tokens
            .iter()
            .find(|t| t.to_uppercase().starts_with("/O"))
            .map(|t| t.to_uppercase());
        let path_arg = tokens.iter().find(|t| !t.starts_with('/'));

        let mut target = self.current_dir.clone();
        let mut pattern: Option<String> = None;
        if let Some(pa) = path_arg {
            if pa.contains('*') || pa.contains('?') {
                let r = self.resolve_path(pa);
                if let Some(p) = r.parent() {
                    if !p.as_os_str().is_empty() {
                        target = p.to_path_buf();
                    }
                }
                pattern = r.file_name().map(|n| n.to_string_lossy().to_string());
            } else {
                target = self.resolve_path(pa);
            }
        }

        if !target.exists() {
            self.error_level = 1;
            return "File Not Found".to_string();
        }
        let mut out = String::new();
        if !bare {
            out.push_str(" Volume in drive C is ANDROID_STORAGE\n");
            out.push_str(&format!(" Directory of {}\n\n", self.to_virtual_path(&target)));
        }

        let mut file_count = 0usize;
        let mut dir_count = 0usize;
        let mut total_bytes = 0u64;

        self.list_dir_rec(
            &target,
            0,
            bare,
            wide,
            recursive,
            dirs_only,
            files_only,
            sort_opt.as_deref(),
            pattern.as_deref(),
            &mut out,
            &mut file_count,
            &mut dir_count,
            &mut total_bytes,
        );

        if !bare {
            out.push_str(&format!(
                "{:16} File(s) {:15} bytes\n",
                file_count, total_bytes
            ));
            out.push_str(&format!("{:16} Dir(s)", dir_count));
        }
        self.error_level = 0;
        out.trim_end().to_string()
    }

    #[allow(clippy::too_many_arguments)]
    fn list_dir_rec(
        &self,
        dir: &Path,
        depth: usize,
        bare: bool,
        wide: bool,
        recursive: bool,
        dirs_only: bool,
        files_only: bool,
        sort_opt: Option<&str>,
        pattern: Option<&str>,
        out: &mut String,
        file_count: &mut usize,
        dir_count: &mut usize,
        total_bytes: &mut u64,
    ) {
        if depth > 4 {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else {
            if depth == 0 {
                out.push_str("Access is denied.\n");
            }
            return;
        };
        let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entries.sort_by(|a, b| {
            let ma = a.metadata().ok();
            let mb = b.metadata().ok();
            let da = ma.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let db = mb.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            match sort_opt {
                Some("/O:S") | Some("/OS") => ma
                    .map(|m| m.len())
                    .unwrap_or(0)
                    .cmp(&mb.map(|m| m.len()).unwrap_or(0)),
                Some("/O:-S") => mb
                    .map(|m| m.len())
                    .unwrap_or(0)
                    .cmp(&ma.map(|m| m.len()).unwrap_or(0)),
                Some("/O:D") | Some("/OD") => {
                    let ta = ma.and_then(|m| m.modified().ok()).unwrap_or(UNIX_EPOCH);
                    let tb = mb.and_then(|m| m.modified().ok()).unwrap_or(UNIX_EPOCH);
                    ta.cmp(&tb)
                }
                Some("/O:-D") => {
                    let ta = ma.and_then(|m| m.modified().ok()).unwrap_or(UNIX_EPOCH);
                    let tb = mb.and_then(|m| m.modified().ok()).unwrap_or(UNIX_EPOCH);
                    tb.cmp(&ta)
                }
                Some("/O:-N") => b
                    .file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .cmp(&a.file_name().to_string_lossy().to_lowercase()),
                _ => db.cmp(&da).then_with(|| {
                    a.file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .cmp(&b.file_name().to_string_lossy().to_lowercase())
                }),
            }
        });

        let mut wide_items = Vec::new();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let meta = entry.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            if dirs_only && !is_dir {
                continue;
            }
            if files_only && is_dir {
                continue;
            }
            if let Some(pat) = pattern {
                if !wildcard_match(pat, &name) {
                    continue;
                }
            }
            if wide && !bare {
                if is_dir {
                    *dir_count += 1;
                    wide_items.push(format!("[{}]", name));
                } else {
                    *file_count += 1;
                    *total_bytes += meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    wide_items.push(name.clone());
                }
            } else if bare {
                if recursive {
                    out.push_str(&format!("{}\n", self.to_virtual_path(&path)));
                } else {
                    out.push_str(&format!("{}\n", name));
                }
            } else if is_dir {
                *dir_count += 1;
                out.push_str(&format!("    <DIR>          {}\n", name));
            } else {
                let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                *file_count += 1;
                *total_bytes += len;
                out.push_str(&format!("{:18} {}\n", len, name));
            }

            if recursive && is_dir && !wide {
                self.list_dir_rec(
                    &path,
                    depth + 1,
                    bare,
                    wide,
                    recursive,
                    dirs_only,
                    files_only,
                    sort_opt,
                    pattern,
                    out,
                    file_count,
                    dir_count,
                    total_bytes,
                );
            }
        }
        if wide && !wide_items.is_empty() {
            for chunk in wide_items.chunks(3) {
                let row = chunk
                    .iter()
                    .map(|s| format!("{:<20}", s))
                    .collect::<Vec<String>>()
                    .join("  ");
                out.push_str(&format!("{}\n", row.trim_end()));
            }
        }
    }

    fn cmd_tree(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        let show_files = tokens.iter().any(|t| t.eq_ignore_ascii_case("/F"));
        let root = tokens
            .iter()
            .find(|t| !t.starts_with('/'))
            .map(|p| self.resolve_path(p))
            .unwrap_or_else(|| self.current_dir.clone());
        if !root.exists() {
            self.error_level = 1;
            return "Invalid path".to_string();
        }
        let mut out = format!("Folder PATH listing\n{}\n", self.to_virtual_path(&root));
        self.tree_rec(&root, "", show_files, 0, &mut out);
        self.error_level = 0;
        out.trim_end().to_string()
    }

    fn tree_rec(&self, dir: &Path, prefix: &str, show_files: bool, depth: usize, out: &mut String) {
        if depth > 4 {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<_> = rd
            .filter_map(|e| e.ok())
            .filter(|e| show_files || e.path().is_dir())
            .collect();
        items.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for (i, item) in items.iter().enumerate() {
            let is_last = i + 1 == items.len();
            let branch = if is_last { "+---" } else { "|---" };
            out.push_str(&format!(
                "{}{}{}\n",
                prefix,
                branch,
                item.file_name().to_string_lossy()
            ));
            if item.path().is_dir() {
                let next_prefix = format!("{}{}", prefix, if is_last { "    " } else { "|   " });
                self.tree_rec(&item.path(), &next_prefix, show_files, depth + 1, out);
            }
        }
    }

    fn cmd_where(&mut self, args: &str) -> String {
        let Some(pat) = tokenize(args).into_iter().next() else {
            self.error_level = 1;
            return "ERROR: Invalid syntax.".to_string();
        };
        let mut hits = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.current_dir) {
            for e in rd.filter_map(|x| x.ok()) {
                let name = e.file_name().to_string_lossy().to_string();
                if wildcard_match(&pat, &name) {
                    hits.push(self.to_virtual_path(&e.path()));
                }
            }
        }
        for bin_dir in ["/system/bin", "/system/xbin"] {
            let p = Path::new(bin_dir).join(&pat);
            if p.exists() {
                hits.push(p.to_string_lossy().to_string());
            }
        }
        if hits.is_empty() {
            self.error_level = 1;
            "INFO: Could not find files for the given pattern(s).".to_string()
        } else {
            self.error_level = 0;
            hits.join("\n")
        }
    }

    fn cmd_attrib(&mut self, args: &str) -> String {
        let target = tokenize(args)
            .into_iter()
            .find(|t| !t.starts_with('+') && !t.starts_with('-'))
            .map(|p| self.resolve_path(&p))
            .unwrap_or_else(|| self.current_dir.clone());
        let Ok(meta) = fs::metadata(&target) else {
            self.error_level = 1;
            return "File not found".to_string();
        };
        let mode = meta.permissions().mode();
        let ro = if mode & 0o200 == 0 { "R" } else { " " };
        let dir_flag = if meta.is_dir() { "D" } else { "A" };
        self.error_level = 0;
        format!("{}  {}   {}", dir_flag, ro, self.to_virtual_path(&target))
    }

    fn cmd_fc(&mut self, args: &str) -> String {
        let toks: Vec<String> = tokenize(args)
            .into_iter()
            .filter(|t| !t.starts_with('/'))
            .collect();
        if toks.len() < 2 {
            self.error_level = 1;
            return "FC: Insufficient number of file specifications".to_string();
        }
        let a = fs::read_to_string(self.resolve_path(&toks[0])).unwrap_or_default();
        let b = fs::read_to_string(self.resolve_path(&toks[1])).unwrap_or_default();
        if a == b {
            self.error_level = 0;
            return "FC: no differences encountered".to_string();
        }
        self.error_level = 1;
        let la: Vec<&str> = a.lines().collect();
        let lb: Vec<&str> = b.lines().collect();
        let max_len = la.len().max(lb.len());
        let mut diffs = Vec::new();
        for i in 0..max_len {
            let sa = la.get(i).copied().unwrap_or("<EOF>");
            let sb = lb.get(i).copied().unwrap_or("<EOF>");
            if sa != sb {
                diffs.push(format!("Line {}: '{}' <> '{}'", i + 1, sa, sb));
                if diffs.len() >= 20 {
                    break;
                }
            }
        }
        diffs.join("\n")
    }

    fn cmd_cd(&mut self, args: &str) -> String {
        let mut clean = args.trim();
        if clean.len() >= 2 && clean[..2].eq_ignore_ascii_case("/D") {
            clean = clean[2..].trim();
        }
        let clean = clean.trim_matches('"');
        if clean.is_empty() {
            self.error_level = 0;
            return self.to_virtual_path(&self.current_dir);
        }
        let target = self.resolve_path(clean);
        if target.exists() && target.is_dir() {
            self.current_dir = target;
            self.set_env("HOME", &self.current_dir.to_string_lossy().to_string());
            self.error_level = 0;
            String::new()
        } else {
            self.error_level = 1;
            "The system cannot find the path specified.".to_string()
        }
    }

    fn cmd_mkdir(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.is_empty() {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        for tok in tokens {
            let p = self.resolve_path(&tok);
            if let Err(e) = fs::create_dir_all(&p) {
                self.error_level = 1;
                return format!("Unable to create directory {}: {}", tok, e);
            }
        }
        self.error_level = 0;
        String::new()
    }

    fn cmd_rmdir(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        let rec = tokens.iter().any(|t| t.eq_ignore_ascii_case("/S"));
        let Some(target_arg) = tokens.iter().find(|t| !t.starts_with('/')) else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        };
        let p = self.resolve_path(target_arg);
        if !p.exists() {
            self.error_level = 1;
            return "The system cannot find the file specified.".to_string();
        }
        let res = if rec {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_dir(&p)
        };
        match res {
            Ok(_) => {
                self.error_level = 0;
                String::new()
            }
            Err(_) => {
                self.error_level = 1;
                "The directory is not empty.".to_string()
            }
        }
    }

    fn cmd_type(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.is_empty() {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        let mut out = String::new();
        for tok in &tokens {
            let p = self.resolve_path(tok);
            match fs::read_to_string(&p) {
                Ok(content) => {
                    if content.len() > 32768 {
                        let safe_end = content
                            .char_indices()
                            .take_while(|(i, _)| *i < 32768)
                            .last()
                            .map(|(i, c)| i + c.len_utf8())
                            .unwrap_or(0);
                        out.push_str(&content[..safe_end]);
                        out.push_str("\n...[truncated at 32 KB]");
                    } else {
                        out.push_str(&content);
                    }
                    if tokens.len() > 1 {
                        out.push('\n');
                    }
                }
                Err(_) => {
                    self.error_level = 1;
                    return "The system cannot find the file specified.".to_string();
                }
            }
        }
        self.error_level = 0;
        out
    }

    fn cmd_copy(&mut self, args: &str) -> String {
        let tokens: Vec<String> = tokenize(args)
            .into_iter()
            .filter(|t| !t.starts_with('/'))
            .collect();
        if tokens.len() < 2 {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        let src_spec = &tokens[0];
        let mut dst = self.resolve_path(&tokens[1]);

        if src_spec.contains('+') {
            let mut merged = Vec::new();
            for part in src_spec.split('+') {
                let p = self.resolve_path(part.trim());
                if let Ok(bytes) = fs::read(&p) {
                    merged.extend_from_slice(&bytes);
                }
            }
            if let Some(parent) = dst.parent() {
                let _ = fs::create_dir_all(parent);
            }
            return match fs::write(&dst, merged) {
                Ok(_) => {
                    self.error_level = 0;
                    "        1 file(s) copied.".to_string()
                }
                Err(e) => {
                    self.error_level = 1;
                    format!("Copy failed: {}", e)
                }
            };
        }

        // Wildcard copy: COPY *.txt backup\
        if src_spec.contains('*') || src_spec.contains('?') {
            let r = self.resolve_path(src_spec);
            let parent = r
                .parent()
                .filter(|x| !x.as_os_str().is_empty())
                .unwrap_or(&self.current_dir);
            let pat = r
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| src_spec.clone());
            let _ = fs::create_dir_all(&dst);
            let mut count = 0usize;
            if let Ok(rd) = fs::read_dir(parent) {
                for entry in rd.filter_map(|e| e.ok()) {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if entry.path().is_file() && wildcard_match(&pat, &name) {
                        if fs::copy(entry.path(), dst.join(&name)).is_ok() {
                            count += 1;
                        }
                    }
                }
            }
            return if count > 0 {
                self.error_level = 0;
                format!("        {} file(s) copied.", count)
            } else {
                self.error_level = 1;
                "File Not Found".to_string()
            };
        }

        let src = self.resolve_path(src_spec);
        if !src.exists() || !src.is_file() {
            self.error_level = 1;
            return "The system cannot find the file specified.".to_string();
        }
        if dst.is_dir() {
            if let Some(name) = src.file_name() {
                dst = dst.join(name);
            }
        }
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::copy(&src, &dst) {
            Ok(_) => {
                self.error_level = 0;
                "        1 file(s) copied.".to_string()
            }
            Err(e) => {
                self.error_level = 1;
                format!("Copy failed: {}", e)
            }
        }
    }

    fn cmd_move(&mut self, args: &str) -> String {
        let tokens: Vec<String> = tokenize(args)
            .into_iter()
            .filter(|t| !t.starts_with('/'))
            .collect();
        if tokens.len() < 2 {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        let src = self.resolve_path(&tokens[0]);
        let mut dst = self.resolve_path(&tokens[1]);
        if !src.exists() {
            self.error_level = 1;
            return "The system cannot find the file specified.".to_string();
        }
        if dst.is_dir() {
            if let Some(name) = src.file_name() {
                dst = dst.join(name);
            }
        }
        if fs::rename(&src, &dst).is_ok() {
            self.error_level = 0;
            return "        1 file(s) moved.".to_string();
        }
        if fs::copy(&src, &dst).is_ok() && fs::remove_file(&src).is_ok() {
            self.error_level = 0;
            "        1 file(s) moved.".to_string()
        } else {
            self.error_level = 1;
            "Move failed.".to_string()
        }
    }

    fn cmd_rename(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.len() < 2 {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        let src = self.resolve_path(&tokens[0]);
        let dst = src
            .parent()
            .map(|p| p.join(tokens[1].trim_matches('"')))
            .unwrap_or_else(|| PathBuf::from(&tokens[1]));
        if fs::rename(&src, &dst).is_ok() {
            self.error_level = 0;
            String::new()
        } else {
            self.error_level = 1;
            "The system cannot find the file specified.".to_string()
        }
    }

    fn cmd_del(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        let recursive = tokens.iter().any(|t| t.eq_ignore_ascii_case("/S"));
        let Some(target_arg) = tokens.iter().find(|t| !t.starts_with('/')) else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        };
        if target_arg.contains('*') || target_arg.contains('?') {
            let p = self.resolve_path(target_arg);
            let parent = p
                .parent()
                .filter(|x| !x.as_os_str().is_empty())
                .unwrap_or(&self.current_dir)
                .to_path_buf();
            let pat = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| target_arg.clone());
            let deleted = del_wildcard_rec(&parent, &pat, recursive, 0);
            if deleted > 0 {
                self.error_level = 0;
                return String::new();
            } else {
                self.error_level = 1;
                return format!("Could Not Find {}", target_arg);
            }
        }
        let target = self.resolve_path(target_arg);
        if !target.exists() {
            self.error_level = 1;
            return format!("Could Not Find {}", self.to_virtual_path(&target));
        }
        if fs::remove_file(&target).is_ok() {
            self.error_level = 0;
            String::new()
        } else {
            self.error_level = 1;
            "Access is denied.".to_string()
        }
    }

    fn cmd_set(&mut self, args: &str) -> String {
        if args.is_empty() {
            self.error_level = 0;
            return self
                .env
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect::<Vec<String>>()
                .join("\n");
        }
        if args.len() >= 3 && args[..3].eq_ignore_ascii_case("/A ") {
            let expr = args[3..].trim();
            if let Some(eq) = expr.find('=') {
                let key = expr[..eq].trim().to_string();
                let rhs = expr[eq + 1..].trim();
                let val = self.eval_math(rhs);
                self.set_env(&key, &val.to_string());
                self.error_level = 0;
                return val.to_string();
            } else {
                self.error_level = 0;
                return self.eval_math(expr).to_string();
            }
        }
        if args.len() >= 3 && args[..3].eq_ignore_ascii_case("/P ") {
            let rest = args[3..].trim();
            if let Some(eq) = rest.find('=') {
                let key = rest[..eq].trim();
                let prompt = rest[eq + 1..].trim();
                self.actions.push(format!("INPUT:{}:{}", key, prompt));
                self.error_level = 0;
                return String::new();
            }
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        if let Some(eq) = args.find('=') {
            let key = args[..eq].trim();
            let val = &args[eq + 1..];
            self.set_env(key, val);
            self.error_level = 0;
            String::new()
        } else {
            let pref = args.to_uppercase();
            let hits: Vec<String> = self
                .env
                .iter()
                .filter(|(k, _)| k.to_uppercase().starts_with(&pref))
                .map(|(k, v)| format!("{}={}", k, v))
                .collect();
            if hits.is_empty() {
                self.error_level = 1;
                format!("Environment variable {} not defined", args)
            } else {
                self.error_level = 0;
                hits.join("\n")
            }
        }
    }

    fn cmd_if(&mut self, args: &str) -> String {
        let mut rest = args.trim();
        let mut ci = false;
        if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("/I ") {
            ci = true;
            rest = rest[3..].trim();
        }
        let mut negate = false;
        if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("NOT ") {
            negate = true;
            rest = rest[4..].trim();
        }

        let (mut cond, body) = if rest.len() >= 6 && rest[..6].eq_ignore_ascii_case("EXIST ") {
            let (tok, after) = split_first_token(rest[6..].trim());
            (self.resolve_path(&tok).exists(), after)
        } else if rest.len() >= 8 && rest[..8].eq_ignore_ascii_case("DEFINED ") {
            let (tok, after) = split_first_token(rest[8..].trim());
            (self.get_env_ci(&tok).is_some(), after)
        } else if rest.len() >= 11 && rest[..11].eq_ignore_ascii_case("ERRORLEVEL ") {
            let (tok, after) = split_first_token(rest[11..].trim());
            (self.error_level >= tok.parse::<i32>().unwrap_or(0), after)
        } else if rest.len() >= 14 && rest[..14].eq_ignore_ascii_case("CMDEXTVERSION ") {
            let (tok, after) = split_first_token(rest[14..].trim());
            (2 >= tok.parse::<i32>().unwrap_or(0), after)
        } else if let Some((lhs, op, rhs, after)) = parse_if_comparison(rest) {
            let ln = lhs.parse::<f64>().ok();
            let rn = rhs.parse::<f64>().ok();
            let eq_ok = match op.as_str() {
                "==" => {
                    if ci {
                        lhs.eq_ignore_ascii_case(&rhs)
                    } else {
                        lhs == rhs
                    }
                }
                "EQU" => match (ln, rn) {
                    (Some(a), Some(b)) => a == b,
                    _ => if ci { lhs.eq_ignore_ascii_case(&rhs) } else { lhs == rhs },
                },
                "NEQ" => match (ln, rn) {
                    (Some(a), Some(b)) => a != b,
                    _ => if ci { !lhs.eq_ignore_ascii_case(&rhs) } else { lhs != rhs },
                },
                "LSS" => match (ln, rn) {
                    (Some(a), Some(b)) => a < b,
                    _ => lhs < rhs,
                },
                "LEQ" => match (ln, rn) {
                    (Some(a), Some(b)) => a <= b,
                    _ => lhs <= rhs,
                },
                "GTR" => match (ln, rn) {
                    (Some(a), Some(b)) => a > b,
                    _ => lhs > rhs,
                },
                "GEQ" => match (ln, rn) {
                    (Some(a), Some(b)) => a >= b,
                    _ => lhs >= rhs,
                },
                _ => false,
            };
            (eq_ok, after)
        } else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        };

        if negate {
            cond = !cond;
        }

        let body_upper = body.to_uppercase();
        let chosen = if let Some(else_pos) = body_upper.find(" ELSE ") {
            if cond {
                body[..else_pos].trim()
            } else {
                body[else_pos + 6..].trim()
            }
        } else if cond {
            body.trim()
        } else {
            ""
        };
        if chosen.is_empty() {
            String::new()
        } else {
            self.run_line(chosen, true)
        }
    }

    fn cmd_for(&mut self, args: &str) -> String {
        let t = args.trim();
        let Some(do_pos) = t.to_uppercase().find(" DO ") else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        };
        let header = t[..do_pos].trim();
        let body = t[do_pos + 4..].trim();
        let Some(in_start) = header.find('(') else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        };
        let Some(in_end) = header.rfind(')') else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        };
        let inner = header[in_start + 1..in_end].trim();
        let hu = header.to_uppercase();
        let var_token = header
            .split_whitespace()
            .find(|tok| tok.starts_with('%'))
            .unwrap_or("%i");

        let mut items: Vec<String> = Vec::new();
        if hu.starts_with("/L ") {
            let nums: Vec<i64> = inner
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|s| s.trim().parse::<i64>().ok())
                .collect();
            if nums.len() >= 3 {
                let mut cur = nums[0];
                let step = if nums[1] == 0 { 1 } else { nums[1] };
                let end = nums[2];
                while (step > 0 && cur <= end) || (step < 0 && cur >= end) {
                    items.push(cur.to_string());
                    cur += step;
                    if items.len() > 1000 {
                        break;
                    }
                }
            }
        } else if hu.starts_with("/D ") {
            if let Ok(rd) = fs::read_dir(&self.current_dir) {
                for e in rd.filter_map(|x| x.ok()) {
                    let name = e.file_name().to_string_lossy().to_string();
                    if e.path().is_dir() && wildcard_match(inner, &name) {
                        items.push(name);
                    }
                }
            }
        } else if hu.starts_with("/R") {
            let base = header
                .split_whitespace()
                .nth(1)
                .filter(|s| !s.starts_with('%'))
                .map(|p| self.resolve_path(p))
                .unwrap_or_else(|| self.current_dir.clone());
            collect_files_rec(&base, inner, 0, &mut items);
        } else if hu.starts_with("/F ") {
            let src_lines: Vec<String> = if inner.starts_with('"') && inner.ends_with('"') {
                inner.trim_matches('"').lines().map(|s| s.to_string()).collect()
            } else if inner.starts_with('\'') && inner.ends_with('\'') {
                let cmd_in = inner.trim_matches('\'');
                self.run_line(cmd_in, true)
                    .lines()
                    .map(|s| s.to_string())
                    .collect()
            } else {
                fs::read_to_string(self.resolve_path(inner))
                    .map(|c| c.lines().map(|s| s.to_string()).collect())
                    .unwrap_or_default()
            };
            for ln in src_lines {
                if !ln.trim().is_empty() {
                    items.push(ln);
                }
            }
        } else {
            for part in inner.split(|c: char| c == ',' || c.is_whitespace()) {
                if !part.is_empty() {
                    items.push(part.to_string());
                }
            }
        }

        let mut out = String::new();
        let short_var = var_token.replace("%%", "%");
        for item in items {
            let cmd = body.replace(var_token, &item).replace(&short_var, &item);
            let res = self.run_line(&cmd, true);
            if !res.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&res);
            }
        }
        out
    }

    fn cmd_call(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.is_empty() {
            return String::new();
        }
        match self.resolve_script(&tokens[0]) {
            Some(path) => self.run_batch_file(&path, &tokens[1..]),
            None => {
                self.error_level = 1;
                "The system cannot find the batch file specified.".to_string()
            }
        }
    }

    fn cmd_mklink(&mut self, args: &str) -> String {
        let tokens: Vec<String> = tokenize(args)
            .into_iter()
            .filter(|t| !t.starts_with('/'))
            .collect();
        if tokens.len() < 2 {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".to_string();
        }
        let link = self.resolve_path(&tokens[0]);
        let target = self.resolve_path(&tokens[1]);
        match std::os::unix::fs::symlink(&target, &link) {
            Ok(_) => {
                self.error_level = 0;
                format!(
                    "symbolic link created for {} <<===>> {}",
                    self.to_virtual_path(&link),
                    self.to_virtual_path(&target)
                )
            }
            Err(e) => {
                self.error_level = 1;
                format!("MKLINK failed: {}", e)
            }
        }
    }

    fn cmd_find(&mut self, args: &str, stdin: Option<&str>) -> String {
        let tokens = tokenize(args);
        let ci = tokens.iter().any(|t| t.eq_ignore_ascii_case("/I"));
        let invert = tokens.iter().any(|t| t.eq_ignore_ascii_case("/V"));
        let count_only = tokens.iter().any(|t| t.eq_ignore_ascii_case("/C"));
        let non_flags: Vec<&String> = tokens.iter().filter(|t| !t.starts_with('/')).collect();
        if non_flags.is_empty() {
            self.error_level = 2;
            return "FIND: Parameter format not correct".to_string();
        }
        let needle = non_flags[0];
        let src = if non_flags.len() >= 2 {
            let p = self.resolve_path(non_flags[1]);
            match fs::read_to_string(&p) {
                Ok(c) => c,
                Err(_) => {
                    self.error_level = 1;
                    return format!("File not found - {}", non_flags[1]);
                }
            }
        } else {
            stdin.unwrap_or("").to_string()
        };
        let hits: Vec<&str> = src
            .lines()
            .filter(|line| {
                let m = if ci {
                    line.to_lowercase().contains(&needle.to_lowercase())
                } else {
                    line.contains(needle.as_str())
                };
                if invert { !m } else { m }
            })
            .collect();
        self.error_level = if hits.is_empty() { 1 } else { 0 };
        if count_only {
            hits.len().to_string()
        } else {
            hits.join("\n")
        }
    }

    fn cmd_sort(&mut self, args: &str, stdin: Option<&str>) -> String {
        let rev = args.to_uppercase().contains("/R");
        let src = match stdin {
            Some(s) => s.to_string(),
            None => {
                if let Some(tok) = tokenize(args).into_iter().find(|t| !t.starts_with('/')) {
                    fs::read_to_string(self.resolve_path(&tok)).unwrap_or_default()
                } else {
                    String::new()
                }
            }
        };
        let mut lines: Vec<&str> = src.lines().collect();
        lines.sort();
        if rev {
            lines.reverse();
        }
        self.error_level = 0;
        lines.join("\n")
    }

    fn cmd_more(&mut self, args: &str, stdin: Option<&str>) -> String {
        self.error_level = 0;
        match stdin {
            Some(s) => s.to_string(),
            None => {
                if let Some(tok) = tokenize(args).into_iter().next() {
                    fs::read_to_string(self.resolve_path(&tok))
                        .unwrap_or_else(|_| format!("Cannot access file {}", tok))
                } else {
                    String::new()
                }
            }
        }
    }

    fn cmd_chcp(&mut self, args: &str) -> String {
        let t = args.trim();
        if t.is_empty() {
            self.error_level = 0;
            return format!("Active code page: {}", self.code_page);
        }
        match t.parse::<u32>() {
            Ok(cp) => {
                self.code_page = cp;
                self.error_level = 0;
                format!("Active code page: {}", cp)
            }
            Err(_) => {
                self.error_level = 1;
                "Invalid code page".to_string()
            }
        }
    }

    fn cmd_systeminfo(&mut self) -> String {
        self.error_level = 0;
        let mem = fs::read_to_string("/proc/meminfo")
            .map(|c| c.lines().take(3).collect::<Vec<&str>>().join("\n"))
            .unwrap_or_default();
        format!(
            "Host Name:     {}\nOS Name:       Android {} (CMD Rust Native)\nDevice Model:  {}\nC:\\ Root:      {}\n{}",
            self.env.get("COMPUTERNAME").cloned().unwrap_or_default(),
            self.android_ver,
            self.model,
            self.c_root.to_string_lossy(),
            mem
        )
    }

    fn cmd_android(&mut self) -> String {
        self.error_level = 0;
        format!(
            "Engine       : Rust native (no GC, cdylib)\nDevice       : {}\nAndroid      : {}\nC:\\ Mapping  : {}\nCurrent Dir  : {}\nCode Page    : {}",
            self.model,
            self.android_ver,
            self.c_root.to_string_lossy(),
            self.current_dir.to_string_lossy(),
            self.code_page
        )
    }

    fn cmd_help(&mut self) -> String {
        self.error_level = 0;
        "CMD Rust Native Engine (spec: cmd.exe 10.0.28000.3614)

[Native Rust - Core CMD (45)]
ASSOC, BREAK, CALL, CD/CHDIR, CLS, COLOR, COPY, DATE, DEL/ERASE,
DIR, DPATH, ECHO, ENDLOCAL, EXIT, FOR (/L,/D,/R,/F), FTYPE, GOTO, IF, KEYS,
MD/MKDIR, MKLINK, MOVE, PATH, PAUSE, POPD, PROMPT, PUSHD, RD/RMDIR, REM,
REN/RENAME, SET (/A,/P), SETLOCAL, SHIFT, START, TIME, TITLE, TYPE, VER,
VERIFY, VOL

[Native Rust / Android API]
CURL, WGET (HTTPS via Android HttpURLConnection; dukung -O / -o <file>)
NSLOOKUP, TELNET, XCOPY, ROBOCOPY, TREE, WHERE, ATTRIB, FC, COMP,
SUBST, LABEL, FSUTIL, ICACLS, FIND, FINDSTR, SORT, MORE, CLIP, SETX,
CHOICE, DOSKEY (/HISTORY), REG (lokal), PKG (install plugin URL/file), DISPLAY/VIEWER (CMD Viewer :7777), CHCP, TIMEOUT, SYSTEMINFO,
WINVER, WHOAMI, HOSTNAME, POWERCFG, ANDROID, HELP

[Android Shell Bridge (/system/bin/ - bukan format Windows)]
PING, IPCONFIG, TRACERT, PATHPING, NETSTAT, ARP, ROUTE, GETMAC,
NETSH, TASKLIST, TASKKILL, TZUTIL, TAR, SH <cmd>, !<cmd>

[Tidak didukung di Android]
FORMAT, SHUTDOWN, CHKDSK, DISKPART, MODE, REPLACE,
COMPACT, CIPHER, TAKEOWN, SC, SCHTASKS, file Windows .exe"
            .to_string()
    }

    fn cmd_nslookup(&mut self, args: &str) -> String {
        let Some(host) = tokenize(args).into_iter().next() else {
            self.error_level = 1;
            return "Usage: NSLOOKUP <domain>".to_string();
        };
        let query = format!("{}:80", host);
        match query.to_socket_addrs() {
            Ok(addrs) => {
                let ips: Vec<String> = addrs.map(|a| a.ip().to_string()).collect();
                if ips.is_empty() {
                    self.error_level = 1;
                    format!("*** Can't find {}", host)
                } else {
                    self.error_level = 0;
                    format!("Name:    {}\nAddresses: {}", host, ips.join(", "))
                }
            }
            Err(e) => {
                self.error_level = 1;
                format!("DNS lookup failed for {}: {}", host, e)
            }
        }
    }

    fn cmd_curl(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() {
            self.error_level = 1;
            return "Usage: CURL [-O | -o <file>] <https://url>\nContoh: CURL -O https://example.com/file.txt".to_string();
        }
        let mut save_remote_name = false;
        let mut out_file: Option<String> = None;
        let mut url: Option<String> = None;
        let mut i = 0;
        while i < toks.len() {
            let t = &toks[i];
            if t == "-O" || t == "--remote-name" {
                save_remote_name = true;
            } else if t == "-o" || t == "--output" {
                if i + 1 < toks.len() {
                    out_file = Some(toks[i + 1].clone());
                    i += 1;
                }
            } else if t.starts_with("http://") || t.starts_with("https://") {
                url = Some(t.clone());
            } else if !t.starts_with('-') && url.is_none() && t.contains('.') {
                url = Some(format!("https://{}", t));
            }
            i += 1;
        }
        let Some(target_url) = url else {
            self.error_level = 1;
            return "URL tidak valid. Gunakan http:// atau https://\nContoh: CURL -O https://example.com/file.txt".to_string();
        };
        let save_path = if let Some(ref f) = out_file {
            self.resolve_path(f).to_string_lossy().to_string()
        } else if save_remote_name {
            let name = target_url
                .split('?')
                .next()
                .unwrap_or(&target_url)
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("download.bin");
            self.resolve_path(name).to_string_lossy().to_string()
        } else {
            String::new()
        };
        // Delegate HTTPS/HTTP downloads to Android's native HttpURLConnection (TLS supported)
        let payload = format!(
            "{}|{}",
            target_url.replace('\u{0002}', ""),
            save_path.replace('\u{0002}', "")
        );
        self.actions.push(format!("FETCH:{}", payload));
        self.error_level = 0;
        if save_path.is_empty() {
            format!("Fetching {} ...", target_url)
        } else {
            format!("Downloading {} -> {} ...", target_url, save_path)
        }
    }

    fn cmd_telnet(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.len() < 2 {
            self.error_level = 1;
            return "Usage: TELNET <host> <port>".to_string();
        }
        let addr = format!("{}:{}", toks[0], toks[1]);
        match addr.to_socket_addrs().ok().and_then(|mut it| it.next()) {
            Some(sock) => match TcpStream::connect_timeout(&sock, Duration::from_secs(5)) {
                Ok(_) => {
                    self.error_level = 0;
                    format!("Connected to {} (TCP open).", addr)
                }
                Err(e) => {
                    self.error_level = 1;
                    format!("Could not open connection to {}: {}", addr, e)
                }
            },
            None => {
                self.error_level = 1;
                format!("Cannot resolve host: {}", toks[0])
            }
        }
    }

    fn cmd_ping(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() || toks.iter().any(|t| t == "/?" || t == "-?") {
            self.error_level = 0;
            return "Usage: PING [-n count] [-w timeout_ms] [-l size] <host>\nContoh: PING -n 4 8.8.8.8".to_string();
        }
        let mut count: u32 = 4;
        let mut timeout_sec: u32 = 4;
        let mut size: Option<u32> = None;
        let mut target = String::new();
        let mut i = 0;
        while i < toks.len() {
            let low = toks[i].to_lowercase();
            if (low == "-n" || low == "/n" || low == "-c") && i + 1 < toks.len() {
                if let Ok(v) = toks[i + 1].parse::<u32>() {
                    count = v.clamp(1, 20);
                }
                i += 2;
                continue;
            } else if (low == "-w" || low == "/w") && i + 1 < toks.len() {
                if let Ok(ms) = toks[i + 1].parse::<u32>() {
                    timeout_sec = (ms / 1000).clamp(1, 30);
                }
                i += 2;
                continue;
            } else if (low == "-l" || low == "/l" || low == "-s") && i + 1 < toks.len() {
                if let Ok(v) = toks[i + 1].parse::<u32>() {
                    size = Some(v.clamp(16, 1472));
                }
                i += 2;
                continue;
            } else if !toks[i].starts_with('-') && !toks[i].starts_with('/') && target.is_empty() {
                target = toks[i].clone();
            }
            i += 1;
        }
        if target.is_empty() {
            self.error_level = 1;
            return "Usage: PING [-n count] [-w timeout_ms] [-l size] <host>".to_string();
        }
        let mut cmd = format!("ping -c {} -W {}", count, timeout_sec);
        if let Some(sz) = size {
            cmd.push_str(&format!(" -s {}", sz));
        }
        cmd.push(' ');
        cmd.push_str(&shell_escape(&target));
        self.run_android_shell(&cmd)
    }

    fn cmd_tracert(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() || toks.iter().any(|t| t == "/?" || t == "-?") {
            self.error_level = 0;
            return "Usage: TRACERT [-d] [-h max_hops] <host>".to_string();
        }
        let mut max_hops: u32 = 15;
        let mut no_dns = false;
        let mut target = String::new();
        let mut i = 0;
        while i < toks.len() {
            let low = toks[i].to_lowercase();
            if low == "-d" || low == "/d" {
                no_dns = true;
            } else if (low == "-h" || low == "/h" || low == "-m") && i + 1 < toks.len() {
                if let Ok(v) = toks[i + 1].parse::<u32>() {
                    max_hops = v.clamp(1, 30);
                }
                i += 1;
            } else if !toks[i].starts_with('-') && !toks[i].starts_with('/') && target.is_empty() {
                target = toks[i].clone();
            }
            i += 1;
        }
        if target.is_empty() {
            self.error_level = 1;
            return "Usage: TRACERT [-d] [-h max_hops] <host>".to_string();
        }
        let esc = shell_escape(&target);
        let n_flag = if no_dns { " -n" } else { "" };
        if is_android_bin_exists("traceroute") {
            self.run_android_shell(&format!("traceroute -m {}{} {}", max_hops, n_flag, esc))
        } else {
            let mut out = format!("traceroute binary not found on Android; fallback PING ke {}:\n", target);
            out.push_str(&self.run_android_shell(&format!("ping -c 4 {}", esc)));
            out
        }
    }

    fn cmd_ipconfig(&mut self, args: &str) -> String {
        let upper = args.trim().to_uppercase();
        if upper == "/?" || upper == "-?" {
            self.error_level = 0;
            return "Usage: IPCONFIG [/ALL]".to_string();
        }
        let show_all = upper.contains("/ALL");
        let raw_ip = self.run_android_shell("ip -o addr show 2>/dev/null");
        let dns1 = self.run_android_shell("getprop net.dns1 2>/dev/null").trim().to_string();
        let dns2 = self.run_android_shell("getprop net.dns2 2>/dev/null").trim().to_string();
        let mut lines = Vec::new();
        lines.push("Android Network Configuration".to_string());
        lines.push(String::new());
        if !raw_ip.trim().is_empty() && !raw_ip.contains("not found") {
            let mut current_if = String::new();
            for row in raw_ip.lines() {
                let parts: Vec<&str> = row.split_whitespace().collect();
                if parts.len() < 4 {
                    continue;
                }
                let iface = parts[1];
                let fam = parts[2];
                let addr = parts[3];
                if !show_all && iface == "lo" {
                    continue;
                }
                if iface != current_if {
                    if !current_if.is_empty() {
                        lines.push(String::new());
                    }
                    lines.push(format!("Adapter {}:", iface));
                    current_if = iface.to_string();
                    if show_all {
                        let mac_path = format!("/sys/class/net/{}/address", iface);
                        if let Ok(mac) = fs::read_to_string(mac_path) {
                            lines.push(format!("   Physical Address. . . : {}", mac.trim().to_uppercase()));
                        }
                    }
                }
                if fam == "inet" {
                    lines.push(format!("   IPv4 Address. . . . . : {}", addr));
                } else if fam == "inet6" && show_all {
                    lines.push(format!("   IPv6 Address. . . . . : {}", addr));
                }
            }
        } else {
            lines.push(self.run_android_shell("ifconfig 2>/dev/null"));
        }
        if show_all || !dns1.is_empty() || !dns2.is_empty() {
            lines.push(String::new());
            if !dns1.is_empty() {
                lines.push(format!("DNS Server 1. . . . . . : {}", dns1));
            }
            if !dns2.is_empty() {
                lines.push(format!("DNS Server 2. . . . . . : {}", dns2));
            }
        }
        self.error_level = 0;
        lines.join("\n")
    }

    fn cmd_netstat(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.iter().any(|t| t == "/?" || t == "-?") {
            self.error_level = 0;
            return "Usage: NETSTAT [-a] [-n] [-t] [-u]".to_string();
        }
        let show_all = toks.iter().any(|t| t.eq_ignore_ascii_case("-a") || t.eq_ignore_ascii_case("/a"));
        let only_tcp = toks.iter().any(|t| t.eq_ignore_ascii_case("-t") || t.eq_ignore_ascii_case("/t"));
        let only_udp = toks.iter().any(|t| t.eq_ignore_ascii_case("-u") || t.eq_ignore_ascii_case("/u"));
        let inc_tcp = only_tcp || !only_udp;
        let inc_udp = only_udp || !only_tcp;

        let mut rows: Vec<String> = Vec::new();
        rows.push(format!("{:<6} {:<22} {:<22} {}", "Proto", "Local Address", "Foreign Address", "State"));

        let sources: Vec<(&str, &str)> = {
            let mut v = Vec::new();
            if inc_tcp {
                v.push(("TCP", "/proc/net/tcp"));
                v.push(("TCP6", "/proc/net/tcp6"));
            }
            if inc_udp {
                v.push(("UDP", "/proc/net/udp"));
                v.push(("UDP6", "/proc/net/udp6"));
            }
            v
        };
        let mut parsed_any = false;
        for (proto, path) in sources {
            if let Ok(content) = fs::read_to_string(path) {
                parsed_any = true;
                for line in content.lines().skip(1) {
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() < 4 {
                        continue;
                    }
                    let state = decode_tcp_state(cols[3], proto.starts_with("UDP"));
                    if !show_all && state == "LISTEN" {
                        continue;
                    }
                    let local = decode_proc_addr(cols[1]);
                    let remote = decode_proc_addr(cols[2]);
                    rows.push(format!("{:<6} {:<22} {:<22} {}", proto, local, remote, state));
                }
            }
        }
        if parsed_any && rows.len() > 1 {
            self.error_level = 0;
            return rows.join("\n");
        }
        let sh = self.run_android_shell("netstat -tuln 2>/dev/null || ss -tuln 2>/dev/null");
        if !sh.trim().is_empty() && !sh.contains("not found") {
            return sh;
        }
        self.error_level = 1;
        "Active connections table unavailable (Android SELinux restricted /proc/net).".to_string()
    }

    fn cmd_taskkill(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() || toks.iter().any(|t| t == "/?" || t == "-?") {
            self.error_level = 0;
            return "Usage: TASKKILL [/F] /PID <pid> | /IM <process_name>".to_string();
        }
        let mut force = false;
        let mut pid: Option<String> = None;
        let mut image: Option<String> = None;
        let mut i = 0;
        while i < toks.len() {
            let up = toks[i].to_uppercase();
            if up == "/F" || up == "-F" {
                force = true;
            } else if (up == "/PID" || up == "-PID") && i + 1 < toks.len() {
                pid = Some(toks[i + 1].clone());
                i += 1;
            } else if (up == "/IM" || up == "-IM") && i + 1 < toks.len() {
                image = Some(toks[i + 1].clone());
                i += 1;
            } else if pid.is_none() && toks[i].chars().all(|c| c.is_ascii_digit()) {
                pid = Some(toks[i].clone());
            }
            i += 1;
        }
        let sig = if force { "-9" } else { "-15" };
        if let Some(p) = pid {
            if !p.chars().all(|c| c.is_ascii_digit()) {
                self.error_level = 1;
                return format!("ERROR: Invalid PID '{}'.", p);
            }
            return self.run_android_shell(&format!("kill {} {}", sig, p));
        }
        if let Some(name) = image {
            let ps = self.run_android_shell("ps -A -o PID,NAME 2>/dev/null || ps -A");
            let needle = name.to_lowercase();
            let mut matched = Vec::new();
            for line in ps.lines().skip(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 && parts[1].to_lowercase().contains(&needle) {
                    if let Some(p) = parts.iter().find(|x| x.chars().all(|c| c.is_ascii_digit())) {
                        matched.push((*p).to_string());
                    }
                }
            }
            if matched.is_empty() {
                self.error_level = 1;
                return format!("ERROR: The process \"{}\" not found.", name);
            }
            let mut out = Vec::new();
            for p in matched {
                let res = self.run_android_shell(&format!("kill {} {}", sig, p));
                out.push(format!("Sent signal {} to PID {} ({}){}", sig, p, name, if res.trim().is_empty() { "" } else { ": " }));
                if !res.trim().is_empty() {
                    out.push(res.trim().to_string());
                }
            }
            return out.join("\n");
        }
        self.error_level = 1;
        "Usage: TASKKILL [/F] /PID <pid> | /IM <process_name>".to_string()
    }

    fn cmd_getmac(&mut self) -> String {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir("/sys/class/net") {
            for e in rd.filter_map(|x| x.ok()) {
                let name = e.file_name().to_string_lossy().to_string();
                if let Ok(addr) = fs::read_to_string(e.path().join("address")) {
                    out.push(format!("{:<12} {}", name, addr.trim()));
                }
            }
        }
        if out.is_empty() {
            self.run_android_shell("ip link show")
        } else {
            self.error_level = 0;
            out.join("\n")
        }
    }

    fn cmd_powercfg(&mut self) -> String {
        self.error_level = 0;
        let cap = fs::read_to_string("/sys/class/power_supply/battery/capacity").unwrap_or_else(|_| "unknown".to_string());
        let st = fs::read_to_string("/sys/class/power_supply/battery/status").unwrap_or_else(|_| "unknown".to_string());
        format!("Battery Level: {}%\nStatus: {}", cap.trim(), st.trim())
    }

    fn cmd_xcopy(&mut self, args: &str) -> String {
        let toks: Vec<String> = tokenize(args).into_iter().filter(|t| !t.starts_with('/')).collect();
        if toks.len() < 2 {
            self.error_level = 1;
            return "Invalid number of parameters".to_string();
        }
        let src = self.resolve_path(&toks[0]);
        let dst = self.resolve_path(&toks[1]);
        if !src.exists() {
            self.error_level = 1;
            return "File not found".to_string();
        }
        let count = xcopy_rec(&src, &dst, 0);
        self.error_level = 0;
        format!("{} File(s) copied", count)
    }

    fn cmd_subst(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() {
            self.error_level = 0;
            return self
                .subst_drives
                .iter()
                .map(|(k, v)| format!("{}:\\ => {}", k, v.to_string_lossy()))
                .collect::<Vec<String>>()
                .join("\n");
        }
        let drive_ch = toks[0].chars().next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
        if !drive_ch.is_ascii_alphabetic() || drive_ch == 'C' || drive_ch == 'D' {
            self.error_level = 1;
            return "Invalid parameter (use E: through Z:)".to_string();
        }
        if toks.len() >= 2 && toks[1].eq_ignore_ascii_case("/D") {
            self.subst_drives.remove(&drive_ch);
            self.error_level = 0;
            return String::new();
        }
        if toks.len() >= 2 {
            let p = self.resolve_path(&toks[1]);
            if p.exists() && p.is_dir() {
                self.subst_drives.insert(drive_ch, p);
                self.error_level = 0;
                return String::new();
            }
        }
        self.error_level = 1;
        "Path not found".to_string()
    }

    fn cmd_fsutil(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.len() >= 4 && toks[0].eq_ignore_ascii_case("file") && toks[1].eq_ignore_ascii_case("createnew") {
            let p = self.resolve_path(&toks[2]);
            let size = toks[3].parse::<u64>().unwrap_or(0).min(10 * 1024 * 1024);
            match fs::File::create(&p).and_then(|f| f.set_len(size)) {
                Ok(_) => {
                    self.error_level = 0;
                    return format!("File {} is created ({} bytes)", self.to_virtual_path(&p), size);
                }
                Err(e) => {
                    self.error_level = 1;
                    return format!("Error: {}", e);
                }
            }
        }
        self.run_android_shell("df -h")
    }

    fn cmd_icacls(&mut self, args: &str) -> String {
        let Some(tok) = tokenize(args).into_iter().next() else {
            self.error_level = 1;
            return "Usage: ICACLS <path>".to_string();
        };
        let p = self.resolve_path(&tok);
        match fs::metadata(&p) {
            Ok(m) => {
                self.error_level = 0;
                format!("{} mode={:o}", self.to_virtual_path(&p), m.permissions().mode() & 0o777)
            }
            Err(_) => {
                self.error_level = 1;
                "File not found".to_string()
            }
        }
    }

    fn cmd_choice(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.iter().any(|t| t == "/?" || t == "-?") {
            self.error_level = 0;
            return "Usage: CHOICE [/C choices] [/N] [/CS] [/M text]".to_string();
        }
        let mut choices = "YN".to_string();
        let mut msg = String::new();
        let mut hide_choices = false;
        let mut case_sensitive = false;
        let mut i = 0;
        while i < toks.len() {
            let up = toks[i].to_uppercase();
            if up == "/C" && i + 1 < toks.len() {
                choices = toks[i + 1].clone();
                i += 1;
            } else if up == "/M" && i + 1 < toks.len() {
                msg = toks[i + 1].trim_matches('"').to_string();
                i += 1;
            } else if up == "/N" {
                hide_choices = true;
            } else if up == "/CS" {
                case_sensitive = true;
            } else if up == "/T" && i + 1 < toks.len() {
                i += 1; // skip timeout value (interactive mobile prompt)
            } else if up == "/D" && i + 1 < toks.len() {
                i += 1;
            }
            i += 1;
        }
        let list_disp: String = choices.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(",");
        let prompt = if hide_choices {
            if msg.is_empty() { "? ".to_string() } else { format!("{} ", msg) }
        } else if msg.is_empty() {
            format!("[{}]? ", list_disp)
        } else {
            format!("{} [{}]? ", msg, list_disp)
        };
        let cs_flag = if case_sensitive { "1" } else { "0" };
        self.actions.push(format!(
            "CHOICE:{}|{}|{}",
            choices.replace('\u{0002}', ""),
            cs_flag,
            prompt.replace('\u{0002}', "")
        ));
        self.error_level = 0;
        String::new()
    }

    fn cmd_pkg(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() || toks.iter().any(|t| t == "/?" || t == "-?" || t.eq_ignore_ascii_case("HELP")) {
            self.error_level = 0;
            return "Usage: PKG <command>\n  PKG LIST                  - Lihat plugin terpasang\n  PKG INSTALL <url|path>    - Install plugin (.bat/.cmd/.sh) dari URL HTTPS atau file lokal\n  PKG RUN <nama>            - Jalankan plugin\n  PKG REMOVE <nama>         - Hapus plugin".to_string();
        }
        let sub = toks[0].to_uppercase();
        match sub.as_str() {
            "LIST" | "LS" => {
                self.actions.push("PKG:LIST|".to_string());
                self.error_level = 0;
                String::new()
            }
            "INSTALL" | "ADD" => {
                if toks.len() < 2 {
                    self.error_level = 1;
                    return "Usage: PKG INSTALL <https://url atau path file>".to_string();
                }
                let src = toks[1].trim_matches('"');
                let target = if src.starts_with("http://") || src.starts_with("https://") || src.contains("://") {
                    src.to_string()
                } else {
                    let p = self.resolve_path(src);
                    if p.exists() {
                        p.to_string_lossy().to_string()
                    } else {
                        src.to_string()
                    }
                };
                self.actions.push(format!("PKG:INSTALL|{}", target.replace('\u{0002}', "")));
                self.error_level = 0;
                format!("Installing plugin from {} ...", target)
            }
            "REMOVE" | "RM" | "DEL" | "UNINSTALL" => {
                if toks.len() < 2 {
                    self.error_level = 1;
                    return "Usage: PKG REMOVE <nama_plugin>".to_string();
                }
                let name = toks[1].trim_matches('"');
                self.actions.push(format!("PKG:REMOVE|{}", name.replace('\u{0002}', "")));
                self.error_level = 0;
                String::new()
            }
            "RUN" => {
                if toks.len() < 2 {
                    self.error_level = 1;
                    return "Usage: PKG RUN <nama_plugin>".to_string();
                }
                let name = toks[1].trim_matches('"');
                self.actions.push(format!("PKG:RUN|{}", name.replace('\u{0002}', "")));
                self.error_level = 0;
                String::new()
            }
            _ => {
                self.error_level = 1;
                format!("Unknown PKG command '{}'. Use PKG HELP.", sub)
            }
        }
    }

    fn cmd_display(&mut self, args: &str) -> String {
        let trimmed = args.trim();
        let upper = trimmed.to_uppercase();
        if upper == "/?" || upper == "-?" || upper == "HELP" {
            self.error_level = 0;
            return "Usage: DISPLAY <OPEN | TEST | SEND <cmd>>\n  DISPLAY OPEN          - Buka aplikasi CMD Viewer\n  DISPLAY TEST          - Kirim frame tes ke 127.0.0.1:7777\n  DISPLAY SEND <cmd>    - Kirim perintah gambar (RECT/TEXT/CLEAR/PRESENT)".to_string();
        }
        if trimmed.is_empty() || upper == "OPEN" {
            self.actions.push("VIEWER:OPEN|".to_string());
            self.error_level = 0;
            return "Opening CMD Viewer (com.cmdport.viewer)...".to_string();
        }
        if upper == "TEST" {
            self.actions.push("VIEWER:TEST|".to_string());
            self.error_level = 0;
            return "Sending test frame to CMD Viewer 127.0.0.1:7777...".to_string();
        }
        if let Some(rest) = trimmed.strip_prefix("SEND ").or_else(|| trimmed.strip_prefix("send ")) {
            self.actions.push(format!("VIEWER:SEND|{}", rest.replace('\u{0002}', "")));
            self.error_level = 0;
            return format!("Sent to CMD Viewer: {}", rest);
        }
        self.error_level = 1;
        "Usage: DISPLAY <OPEN | TEST | SEND <cmd>>".to_string()
    }

    fn cmd_setx(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.len() < 2 {
            self.error_level = 1;
            return "ERROR: Invalid syntax. Usage: SETX <name> <value>".to_string();
        }
        self.set_env(&toks[0], &toks[1]);
        let _ = fs::create_dir_all(&self.d_root);
        let body = self
            .env
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<String>>()
            .join("\n");
        let _ = fs::write(self.d_root.join(".cmd_env.ini"), body);
        self.error_level = 0;
        "SUCCESS: Specified value was saved.".to_string()
    }

    fn cmd_reg(&mut self, args: &str) -> String {
        let toks = tokenize(args);
        if toks.is_empty() {
            self.error_level = 1;
            return "Usage: REG QUERY|ADD|DELETE <key> [value]".to_string();
        }
        let op = toks[0].to_uppercase();
        match op.as_str() {
            "QUERY" => {
                self.error_level = 0;
                if toks.len() == 1 {
                    return self.reg.iter().map(|(k, v)| format!("{} = {}", k, v)).collect::<Vec<String>>().join("\n");
                }
                let pref = toks[1].to_lowercase();
                let hits: Vec<String> = self.reg.iter().filter(|(k, _)| k.to_lowercase().starts_with(&pref)).map(|(k, v)| format!("{} = {}", k, v)).collect();
                if hits.is_empty() { "ERROR: The system was unable to find the specified registry key.".to_string() } else { hits.join("\n") }
            }
            "ADD" => {
                if toks.len() < 3 {
                    self.error_level = 1;
                    return "Usage: REG ADD <key> <value>".to_string();
                }
                self.reg.insert(toks[1].clone(), toks[2].clone());
                let _ = fs::create_dir_all(&self.d_root);
                let body = self.reg.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<String>>().join("\n");
                let _ = fs::write(self.d_root.join(".cmd_reg.ini"), body);
                self.error_level = 0;
                "The operation completed successfully.".to_string()
            }
            "DELETE" => {
                if toks.len() < 2 {
                    self.error_level = 1;
                    return "Usage: REG DELETE <key>".to_string();
                }
                self.reg.remove(&toks[1]);
                let body = self.reg.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<String>>().join("\n");
                let _ = fs::write(self.d_root.join(".cmd_reg.ini"), body);
                self.error_level = 0;
                "The operation completed successfully.".to_string()
            }
            _ => {
                self.error_level = 1;
                "Supported REG operations: QUERY, ADD, DELETE".to_string()
            }
        }
    }

    fn switch_drive(&mut self, letter: char) -> String {
        let target = match letter {
            'C' => self.c_root.clone(),
            'D' => self.d_root.clone(),
            other => match self.subst_drives.get(&other) {
                Some(p) => p.clone(),
                None => {
                    self.error_level = 1;
                    return "The system cannot find the drive specified.".to_string();
                }
            },
        };
        if target.exists() {
            self.current_dir = target;
            self.error_level = 0;
            String::new()
        } else {
            self.error_level = 1;
            "The system cannot find the drive specified.".to_string()
        }
    }

    fn resolve_script(&self, name: &str) -> Option<PathBuf> {
        let direct = self.resolve_path(name);
        if direct.exists() && direct.is_file() {
            return Some(direct);
        }
        for ext in [".bat", ".cmd", ".BAT", ".CMD", ".sh", ".ps1", ".vbs"] {
            let p = self.resolve_path(&format!("{}{}", name, ext));
            if p.exists() && p.is_file() {
                return Some(p);
            }
        }
        None
    }

    fn run_batch_file(&mut self, path: &Path, args: &[String]) -> String {
        let Ok(content) = fs::read_to_string(path) else {
            self.error_level = 1;
            return "Cannot read batch file.".to_string();
        };
        let lines: Vec<String> = content.lines().map(|l| l.trim().to_string()).collect();
        let mut labels: BTreeMap<String, usize> = BTreeMap::new();
        for (idx, line) in lines.iter().enumerate() {
            if line.starts_with("::") {
                continue; // :: is a comment in batch files, not a label
            }
            if let Some(rest) = line.strip_prefix(':') {
                let name = rest.trim().split_whitespace().next().unwrap_or("");
                if !name.is_empty() {
                    labels.insert(name.to_uppercase(), idx);
                }
            }
        }
        let mut cur_args = args.to_vec();
        let mut call_stack: Vec<(usize, Vec<String>)> = Vec::new();
        let mut pc = 0usize;
        let mut guard = 0usize;
        let mut out = String::new();
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let file_full = path.to_string_lossy().to_string();
        let file_dir = path
            .parent()
            .map(|p| {
                let s = p.to_string_lossy().to_string();
                if s.ends_with('/') || s.ends_with('\\') { s } else { format!("{}/", s) }
            })
            .unwrap_or_default();
        let file_stem = path
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let file_ext = path
            .extension()
            .map(|n| format!(".{}", n.to_string_lossy()))
            .unwrap_or_default();

        while pc < lines.len() && guard < 10000 {
            guard += 1;
            let raw_cur = lines[pc].clone();
            if raw_cur.is_empty() || raw_cur.starts_with("::") {
                pc += 1;
                continue;
            }
            let mut line = raw_cur;
            line = line.replace("%*", &cur_args.join(" "));
            for (i, a) in cur_args.iter().enumerate() {
                let unquoted = a.trim_matches('"');
                line = line.replace(&format!("%~{}", i + 1), unquoted);
                line = line.replace(&format!("%{}", i + 1), a);
            }
            line = line.replace("%~dp0", &file_dir);
            line = line.replace("%~f0", &file_full);
            line = line.replace("%~nx0", &file_name);
            line = line.replace("%~n0", &file_stem);
            line = line.replace("%~x0", &file_ext);
            line = line.replace("%0", &file_name);

            if line.eq_ignore_ascii_case("SHIFT") {
                if !cur_args.is_empty() {
                    cur_args.remove(0);
                }
                pc += 1;
                continue;
            }
            if line.len() >= 6 && line[..6].eq_ignore_ascii_case("CALL :") {
                let rest = line[6..].trim();
                let mut parts = tokenize(rest);
                let lbl = if parts.is_empty() {
                    String::new()
                } else {
                    parts.remove(0).to_uppercase()
                };
                if let Some(&target) = labels.get(&lbl) {
                    call_stack.push((pc + 1, cur_args));
                    cur_args = parts;
                    pc = target + 1;
                    continue;
                }
            }
            if line.len() >= 5 && line[..5].eq_ignore_ascii_case("GOTO ") {
                let lbl = line[5..].trim().trim_start_matches(':').to_uppercase();
                if lbl == "EOF" {
                    if let Some((ret, saved_args)) = call_stack.pop() {
                        cur_args = saved_args;
                        pc = ret;
                        continue;
                    }
                    break;
                }
                match labels.get(&lbl) {
                    Some(&target) => {
                        pc = target + 1;
                        continue;
                    }
                    None => {
                        out.push_str(&format!(
                            "The system cannot find the batch label specified - {}\n",
                            lbl
                        ));
                        self.error_level = 1;
                        break;
                    }
                }
            }
            if line.len() >= 7 && line[..7].eq_ignore_ascii_case("EXIT /B") {
                if let Some((ret, saved_args)) = call_stack.pop() {
                    cur_args = saved_args;
                    pc = ret;
                    continue;
                }
                break;
            }
            if !line.is_empty() && !line.starts_with(':') {
                let res = self.run_line(&line, true);
                if !res.is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&res);
                }
            }
            pc += 1;
        }
        out
    }

    fn eval_math(&self, expr: &str) -> i64 {
        let s: Vec<char> = expr.chars().filter(|c| !c.is_whitespace()).collect();
        let mut pos = 0usize;
        self.parse_add(&s, &mut pos)
    }

    fn parse_add(&self, s: &[char], pos: &mut usize) -> i64 {
        let mut left = self.parse_mul(s, pos);
        while *pos < s.len() && (s[*pos] == '+' || s[*pos] == '-') {
            let op = s[*pos];
            *pos += 1;
            let right = self.parse_mul(s, pos);
            left = if op == '+' {
                left.wrapping_add(right)
            } else {
                left.wrapping_sub(right)
            };
        }
        left
    }

    fn parse_mul(&self, s: &[char], pos: &mut usize) -> i64 {
        let mut left = self.parse_factor(s, pos);
        while *pos < s.len() && (s[*pos] == '*' || s[*pos] == '/' || s[*pos] == '%') {
            let op = s[*pos];
            *pos += 1;
            let right = self.parse_factor(s, pos);
            left = match op {
                '*' => left.wrapping_mul(right),
                '/' => if right != 0 { left / right } else { 0 },
                '%' => if right != 0 { left % right } else { 0 },
                _ => left,
            };
        }
        left
    }

    fn parse_factor(&self, s: &[char], pos: &mut usize) -> i64 {
        if *pos >= s.len() {
            return 0;
        }
        if s[*pos] == '-' {
            *pos += 1;
            return -self.parse_factor(s, pos);
        }
        if s[*pos] == '+' {
            *pos += 1;
            return self.parse_factor(s, pos);
        }
        if s[*pos] == '(' {
            *pos += 1;
            let val = self.parse_add(s, pos);
            if *pos < s.len() && s[*pos] == ')' {
                *pos += 1;
            }
            return val;
        }
        let start = *pos;
        while *pos < s.len() && (s[*pos].is_alphanumeric() || s[*pos] == '_') {
            *pos += 1;
        }
        let tok: String = s[start..*pos].iter().collect();
        tok.parse::<i64>()
            .ok()
            .or_else(|| self.get_env_ci(&tok).and_then(|v| v.parse::<i64>().ok()))
            .unwrap_or(0)
    }

    fn complete_token(&self, input: &str) -> String {
        let (prefix, partial) = match input.rfind(' ') {
            Some(idx) => (&input[..idx + 1], &input[idx + 1..]),
            None => ("", input),
        };
        if partial.is_empty() {
            return input.to_string();
        }
        let pl = partial.to_lowercase();
        if let Ok(rd) = fs::read_dir(&self.current_dir) {
            let mut matches: Vec<String> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.to_lowercase().starts_with(&pl))
                .collect();
            matches.sort_by_key(|a| a.to_lowercase());
            if let Some(first) = matches.first() {
                let formatted = if first.contains(' ') {
                    format!("\"{}\"", first)
                } else {
                    first.clone()
                };
                return format!("{}{}", prefix, formatted);
            }
        }
        input.to_string()
    }
}

struct Redirects {
    cmd: String,
    out_file: Option<String>,
    out_append: bool,
    err_file: Option<String>,
    err_append: bool,
    in_file: Option<String>,
}

fn parse_redirects(input: &str) -> Redirects {
    let mut cmd = String::new();
    let mut out_file = None;
    let mut out_append = false;
    let mut err_file = None;
    let mut err_append = false;
    let mut in_file = None;

    let chars: Vec<char> = input.chars().collect();
    let mut in_quote = false;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            in_quote = !in_quote;
            cmd.push(c);
            i += 1;
            continue;
        }
        if !in_quote {
            // 2>&1
            if c == '2'
                && i + 3 < chars.len()
                && chars[i + 1] == '>'
                && chars[i + 2] == '&'
                && chars[i + 3] == '1'
            {
                i += 4;
                continue;
            }
            // 2>> or 2>
            if c == '2' && i + 1 < chars.len() && chars[i + 1] == '>' {
                err_append = i + 2 < chars.len() && chars[i + 2] == '>';
                i += if err_append { 3 } else { 2 };
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                err_file = Some(chars[start..i].iter().collect::<String>());
                continue;
            }
            // >> or >
            if c == '>' {
                out_append = i + 1 < chars.len() && chars[i + 1] == '>';
                i += if out_append { 2 } else { 1 };
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                out_file = Some(chars[start..i].iter().collect::<String>());
                continue;
            }
            // <
            if c == '<' {
                i += 1;
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                in_file = Some(chars[start..i].iter().collect::<String>());
                continue;
            }
        }
        cmd.push(c);
        i += 1;
    }

    Redirects {
        cmd,
        out_file,
        out_append,
        err_file,
        err_append,
        in_file,
    }
}

fn parse_if_comparison(rest: &str) -> Option<(String, String, String, String)> {
    if let Some(eq) = rest.find("==") {
        let lhs = rest[..eq].trim().trim_matches('"').to_string();
        let (rhs, after) = split_first_token(rest[eq + 2..].trim());
        return Some((lhs, "==".to_string(), rhs.trim_matches('"').to_string(), after));
    }
    let (lhs, after1) = split_first_token(rest);
    let (op, after2) = split_first_token(&after1);
    let op_u = op.to_uppercase();
    if matches!(op_u.as_str(), "EQU" | "NEQ" | "LSS" | "LEQ" | "GTR" | "GEQ") {
        let (rhs, body) = split_first_token(&after2);
        return Some((
            lhs.trim_matches('"').to_string(),
            op_u,
            rhs.trim_matches('"').to_string(),
            body,
        ));
    }
    None
}

fn del_wildcard_rec(dir: &Path, pat: &str, recursive: bool, depth: usize) -> usize {
    if depth > 4 {
        return 0;
    }
    let mut deleted = 0usize;
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in rd.filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_file() && wildcard_match(pat, &name) {
            if fs::remove_file(&path).is_ok() {
                deleted += 1;
            }
        } else if recursive && path.is_dir() {
            deleted += del_wildcard_rec(&path, pat, true, depth + 1);
        }
    }
    deleted
}

fn collect_files_rec(dir: &Path, pat: &str, depth: usize, out: &mut Vec<String>) {
    if depth > 4 || out.len() > 500 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_file() && wildcard_match(pat, &name) {
            out.push(path.to_string_lossy().to_string());
        } else if path.is_dir() {
            collect_files_rec(&path, pat, depth + 1, out);
        }
    }
}

fn is_android_bin_exists(cmd: &str) -> bool {
    if cmd.contains('/') || cmd.contains('\\') || cmd.contains('.') {
        return false;
    }
    Path::new("/system/bin").join(cmd).exists() || Path::new("/system/xbin").join(cmd).exists()
}

fn shell_escape(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn xcopy_rec(src: &Path, dst: &Path, depth: usize) -> usize {
    if depth > 6 {
        return 0;
    }
    if src.is_file() {
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        return if fs::copy(src, dst).is_ok() { 1 } else { 0 };
    }
    let _ = fs::create_dir_all(dst);
    let mut total = 0usize;
    if let Ok(rd) = fs::read_dir(src) {
        for e in rd.filter_map(|x| x.ok()) {
            let p = e.path();
            let d = dst.join(e.file_name());
            total += xcopy_rec(&p, &d, depth + 1);
        }
    }
    total
}

fn win_color(c: char) -> Option<&'static str> {
    match c {
        '0' => Some("#0C0C0C"),
        '1' => Some("#0037DA"),
        '2' => Some("#13A10E"),
        '3' => Some("#3A96DD"),
        '4' => Some("#C50F1F"),
        '5' => Some("#881798"),
        '6' => Some("#C19C00"),
        '7' => Some("#CCCCCC"),
        '8' => Some("#767676"),
        '9' => Some("#3B78FF"),
        'A' => Some("#16C60C"),
        'B' => Some("#61D6D6"),
        'C' => Some("#E74856"),
        'D' => Some("#B4009E"),
        'E' => Some("#F9F1A5"),
        'F' => Some("#F2F2F2"),
        _ => None,
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        out
    }
}

fn tokenize(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for c in input.chars() {
        if c == '"' {
            in_quote = !in_quote;
        } else if c.is_whitespace() && !in_quote {
            if !cur.is_empty() {
                out.push(cur.clone());
                cur.clear();
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split_first_token(s: &str) -> (String, String) {
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
    }
    if let Some(sp) = s.find(char::is_whitespace) {
        (s[..sp].to_string(), s[sp + 1..].trim().to_string())
    } else {
        (s.to_string(), String::new())
    }
}

fn split_chained(input: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut in_quote = false;
    let mut last_op: &'static str = "";
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            in_quote = !in_quote;
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_quote && c == '&' {
            if i > 0 && chars[i - 1] == '>' {
                cur.push(c);
                i += 1;
                continue;
            }
            out.push((last_op, cur.clone()));
            cur.clear();
            if i + 1 < chars.len() && chars[i + 1] == '&' {
                last_op = "&&";
                i += 2;
            } else {
                last_op = "&";
                i += 1;
            }
            continue;
        }
        if !in_quote && c == '|' && i + 1 < chars.len() && chars[i + 1] == '|' {
            out.push((last_op, cur.clone()));
            cur.clear();
            last_op = "||";
            i += 2;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    out.push((last_op, cur));
    out
}

fn split_pipe(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for c in input.chars() {
        if c == '"' {
            in_quote = !in_quote;
            cur.push(c);
        } else if !in_quote && c == '|' {
            out.push(cur.clone());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn to_jstring(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_init(
    mut env: JNIEnv,
    _class: JClass,
    c_root: JString,
    d_root: JString,
    model: JString,
    android_ver: JString,
    has_storage: jboolean,
) {
    let c: String = env
        .get_string(&c_root)
        .map(String::from)
        .unwrap_or_default();
    let d: String = env
        .get_string(&d_root)
        .map(String::from)
        .unwrap_or_default();
    let m: String = env
        .get_string(&model)
        .map(String::from)
        .unwrap_or_default();
    let v: String = env
        .get_string(&android_ver)
        .map(String::from)
        .unwrap_or_default();
    if let Ok(mut guard) = ENGINE.lock() {
        *guard = Some(CmdEngine::new(&c, &d, &m, &v, has_storage == JNI_TRUE));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_exec(
    mut env: JNIEnv,
    _class: JClass,
    line: JString,
) -> jstring {
    let input: String = env
        .get_string(&line)
        .map(String::from)
        .unwrap_or_default();
    let out = if let Ok(mut guard) = ENGINE.lock() {
        if let Some(eng) = guard.as_mut() {
            let text = eng.run_line(&input, false);
            let acts = std::mem::take(&mut eng.actions);
            if acts.is_empty() {
                text
            } else {
                format!("{}\u{0001}{}", text, acts.join("\u{0002}"))
            }
        } else {
            "Engine not initialized.".to_string()
        }
    } else {
        "Engine lock error.".to_string()
    };
    to_jstring(&mut env, out)
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_getPrompt(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let p = ENGINE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|e| e.get_prompt()))
        .unwrap_or_else(|| "C:\\>".to_string());
    to_jstring(&mut env, p)
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_isEchoOn(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    let on = ENGINE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|e| e.echo_on))
        .unwrap_or(true);
    if on { JNI_TRUE } else { 0 }
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_setVar(
    mut env: JNIEnv,
    _class: JClass,
    key: JString,
    value: JString,
) {
    let k: String = env
        .get_string(&key)
        .map(String::from)
        .unwrap_or_default();
    let v: String = env
        .get_string(&value)
        .map(String::from)
        .unwrap_or_default();
    if let Ok(mut guard) = ENGINE.lock() {
        if let Some(eng) = guard.as_mut() {
            if k.eq_ignore_ascii_case("ERRORLEVEL") {
                if let Ok(code) = v.trim().parse::<i32>() {
                    eng.error_level = code;
                }
            }
            eng.set_env(&k, &v);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_complete(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    let s: String = env
        .get_string(&input)
        .map(String::from)
        .unwrap_or_default();
    let res = ENGINE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|e| e.complete_token(&s)))
        .unwrap_or(s);
    to_jstring(&mut env, res)
}

#[no_mangle]
pub extern "system" fn Java_com_cmdport_android_NativeCmd_refreshRoot(
    _env: JNIEnv,
    _class: JClass,
    has_storage: jboolean,
) {
    if has_storage == JNI_TRUE {
        if let Ok(mut guard) = ENGINE.lock() {
            if let Some(eng) = guard.as_mut() {
                if eng.c_root.exists() && !eng.current_dir.starts_with(&eng.c_root) {
                    eng.current_dir = eng.c_root.clone();
                    let home = eng.current_dir.to_string_lossy().to_string();
                    eng.set_env("HOME", &home);
                }
            }
        }
    }
}

fn decode_tcp_state(hex: &str, is_udp: bool) -> &'static str {
    if is_udp {
        return match hex {
            "07" => "OPEN",
            "01" => "ESTABLISHED",
            _ => "STATELESS",
        };
    }
    match hex {
        "01" => "ESTABLISHED",
        "02" => "SYN_SENT",
        "03" => "SYN_RECV",
        "04" => "FIN_WAIT1",
        "05" => "FIN_WAIT2",
        "06" => "TIME_WAIT",
        "07" => "CLOSE",
        "08" => "CLOSE_WAIT",
        "09" => "LAST_ACK",
        "0A" => "LISTEN",
        "0B" => "CLOSING",
        _ => "UNKNOWN",
    }
}

fn decode_proc_addr(raw: &str) -> String {
    let Some((ip_hex, port_hex)) = raw.split_once(':') else {
        return raw.to_string();
    };
    let port = u16::from_str_radix(port_hex, 16).unwrap_or(0);
    if ip_hex.len() == 8 {
        let b0 = u8::from_str_radix(&ip_hex[6..8], 16).unwrap_or(0);
        let b1 = u8::from_str_radix(&ip_hex[4..6], 16).unwrap_or(0);
        let b2 = u8::from_str_radix(&ip_hex[2..4], 16).unwrap_or(0);
        let b3 = u8::from_str_radix(&ip_hex[0..2], 16).unwrap_or(0);
        format!("{}.{}.{}.{}:{}", b0, b1, b2, b3, port)
    } else {
        format!("[ipv6]:{}", port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_engine() -> CmdEngine {
        CmdEngine::new("/tmp", "/tmp", "Infinix Test", "10", false)
    }

    #[test]
    fn test_decode_proc_net() {
        // 0100007F -> 127.0.0.1, 0050 -> port 80
        assert_eq!(decode_proc_addr("0100007F:0050"), "127.0.0.1:80");
        assert_eq!(decode_proc_addr("00000000000000000000000000000000:01BB"), "[ipv6]:443");
        assert_eq!(decode_tcp_state("0A", false), "LISTEN");
        assert_eq!(decode_tcp_state("01", false), "ESTABLISHED");
        assert_eq!(decode_tcp_state("07", true), "OPEN");
    }

    #[test]
    fn test_var_expansion_and_modifiers() {
        let mut eng = test_engine();
        eng.run_line("SET GREET=HelloWorld", false);
        assert_eq!(eng.expand_vars("%GREET%"), "HelloWorld");
        assert_eq!(eng.expand_vars("%GREET:~0,5%"), "Hello");
        assert_eq!(eng.expand_vars("%GREET:~-5%"), "World");
        assert_eq!(eng.expand_vars("%GREET:World=Rust%"), "HelloRust");

        eng.delayed_expansion = true;
        eng.error_level = 7;
        assert_eq!(eng.expand_vars("!ERRORLEVEL!"), "7");
        assert_eq!(eng.expand_vars("!GREET:~0,5!"), "Hello");
    }

    #[test]
    fn test_honest_stubs_and_safety() {
        let mut eng = test_engine();
        let w = eng.run_line("WINVER", false);
        assert!(w.contains("Android"));
        for cmd in ["FORMAT C:", "COMPACT", "MODE", "CHKDSK", "DISKPART", "SC"] {
            let _ = eng.run_line(cmd, false);
            assert_eq!(eng.error_level, 1, "Expected error_level=1 for {}", cmd);
        }
        eng.actions.clear();
        let s = eng.run_line("START file_tidak_ada_xyz123", false);
        assert!(s.contains("cannot find the file"), "Got: {}", s);
        assert!(eng.actions.is_empty());
    }

    #[test]
    fn test_curl_and_choice_actions() {
        let mut eng = test_engine();
        eng.actions.clear();
        let _ = eng.run_line("CURL -O https://example.com/test.txt", false);
        assert!(eng.actions.iter().any(|a| a.starts_with("FETCH:https://example.com/test.txt|")));

        eng.actions.clear();
        let _ = eng.run_line("CURL -O invalid", false);
        assert_eq!(eng.error_level, 1);
        assert!(eng.actions.is_empty());

        eng.actions.clear();
        let _ = eng.run_line("CHOICE /C ABC /M \"Pilih\"", false);
        assert!(eng.actions.iter().any(|a| a == "CHOICE:ABC|0|Pilih [A,B,C]? "));
    }
}
