use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jstring, JNI_TRUE};
use jni::JNIEnv;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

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
        env.insert("COMSPEC".into(), "C:\\Windows\\system32\\cmd.exe".into());
        env.insert("PATHEXT".into(), ".COM;.EXE;.BAT;.CMD".into());
        env.insert("PATH".into(), "C:\\Windows\\system32;C:\\Windows".into());
        env.insert("PROMPT".into(), "$P$G".into());
        env.insert("CMDEXTVERSION".into(), "2".into());
        env.insert("OS".into(), "Windows_NT".into());
        env.insert("USERPROFILE".into(), "C:\\Users\\Android".into());
        env.insert("USERNAME".into(), "Android".into());
        env.insert("COMPUTERNAME".into(), model.replace(' ', "_").to_uppercase());
        env.insert("SYSTEMROOT".into(), "C:\\Windows".into());
        env.insert("WINDIR".into(), "C:\\Windows".into());
        env.insert("HOME".into(), start_dir.to_string_lossy().to_string());

        let mut assoc = BTreeMap::new();
        assoc.insert(".txt".into(), "txtfile".into());
        assoc.insert(".log".into(), "txtfile".into());
        assoc.insert(".bat".into(), "batfile".into());
        assoc.insert(".cmd".into(), "cmdfile".into());
        assoc.insert(".jpg".into(), "jpegfile".into());
        assoc.insert(".jpeg".into(), "jpegfile".into());
        assoc.insert(".png".into(), "pngfile".into());
        assoc.insert(".pdf".into(), "pdffile".into());
        assoc.insert(".apk".into(), "apkfile".into());

        let mut ftype = BTreeMap::new();
        ftype.insert("txtfile".into(), "android.intent.action.VIEW \"%1\"".into());
        ftype.insert("batfile".into(), "C:\\Windows\\system32\\cmd.exe /c \"%1\" %*".into());
        ftype.insert("cmdfile".into(), "C:\\Windows\\system32\\cmd.exe /c \"%1\" %*".into());
        ftype.insert("jpegfile".into(), "android.intent.action.VIEW \"%1\"".into());
        ftype.insert("pngfile".into(), "android.intent.action.VIEW \"%1\"".into());
        ftype.insert("pdffile".into(), "android.intent.action.VIEW \"%1\"".into());
        ftype.insert("apkfile".into(), "android.intent.action.VIEW \"%1\"".into());

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B97F4A7C15);

        Self {
            env,
            assoc,
            ftype,
            local_stack: Vec::new(),
            dir_stack: Vec::new(),
            history: Vec::new(),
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
        }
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
        let time_of_day = secs % 86400;
        let hour = time_of_day / 3600;
        let min = (time_of_day % 3600) / 60;
        let sec = time_of_day % 60;

        // Civil date from days since 1970-01-01 (Howard Hinnant algorithm)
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
            return PathBuf::from(clean);
        }
        let bytes = clean.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
            let drive = (bytes[0] as char).to_ascii_uppercase();
            let rest = clean[2..].replace('\\', "/");
            let trimmed = rest.trim_start_matches('/');
            let base = match drive {
                'C' => &self.c_root,
                'D' => &self.d_root,
                _ => &self.current_dir,
            };
            return if trimmed.is_empty() {
                base.clone()
            } else {
                base.join(trimmed)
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
        let drive = vp.chars().take(2).collect::<String>();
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
            .replace("$D", &Self::format_date())
            .replace("$d", &Self::format_date())
            .replace("$T", &Self::format_time())
            .replace("$t", &Self::format_time())
            .replace("$Q", "=")
            .replace("$S", " ")
            .replace("$V", "Microsoft Windows [Version 10.0.28000.3614]")
            .replace("$_", "\n")
            .replace("$$", "$")
    }

    fn expand_vars(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '%' {
                if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                    if rel_end > 0 {
                        let name: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                        let upper = name.to_uppercase();
                        let val = match upper.as_str() {
                            "CD" => Some(self.to_virtual_path(&self.current_dir)),
                            "ERRORLEVEL" => Some(self.error_level.to_string()),
                            "RANDOM" => Some(self.next_rand().to_string()),
                            "DATE" => Some(Self::format_date()),
                            "TIME" => Some(Self::format_time()),
                            _ => self.get_env_ci(&name),
                        };
                        if let Some(v) = val {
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
                        let name: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                        let val = self.get_env_ci(&name).unwrap_or_default();
                        out.push_str(&val);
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
        let (cmd_part, target, append) = parse_redirect(line);
        let expanded = self.expand_vars(cmd_part.trim());
        let output = self.run_single(&expanded, stdin);
        if let Some(t) = target {
            let path = self.resolve_path(&t);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let res = if append {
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
                self.actions.push("CLS".into());
                self.error_level = 0;
                String::new()
            }
            "DIR" => self.cmd_dir(args_raw),
            "CD" | "CHDIR" => self.cmd_cd(args_raw),
            "MD" | "MKDIR" => self.cmd_mkdir(args_raw),
            "RD" | "RMDIR" => self.cmd_rmdir(args_raw),
            "TYPE" => self.cmd_type(args_raw),
            "COPY" => self.cmd_copy(args_raw),
            "MOVE" => self.cmd_move(args_raw),
            "REN" | "RENAME" => self.cmd_rename(args_raw),
            "DEL" | "ERASE" => self.cmd_del(args_raw),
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
                        "No data search path specified.".into()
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
                "Microsoft Windows [Version 10.0.28000.3614]".into()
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
            "PAUSE" => {
                self.error_level = 0;
                self.actions.push("PAUSE:Press any key to continue . . . ".into());
                String::new()
            }
            "REM" => {
                if args_raw.trim() == "/?" {
                    "Records comments (remarks) in a batch file.\n\n  REM [comment]".into()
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
                "GOTO is valid only inside batch scripts (.bat/.cmd).".into()
            }
            "SHIFT" => {
                self.error_level = 0;
                String::new()
            }
            "START" => {
                let target = args_raw.trim().trim_matches('"');
                if target.is_empty() {
                    "Usage: START <url or file path>".into()
                } else {
                    let resolved = if target.starts_with("http://") || target.starts_with("https://") {
                        target.to_string()
                    } else {
                        self.resolve_path(target).to_string_lossy().to_string()
                    };
                    self.actions.push(format!("START:{}", resolved));
                    self.error_level = 0;
                    String::new()
                }
            }
            "MKLINK" => self.cmd_mklink(args_raw),
            "EXIT" => {
                let clean = args_raw.replace("/B", "").replace("/b", "");
                self.error_level = clean.trim().parse::<i32>().unwrap_or(0);
                if !args_raw.to_uppercase().contains("/B") {
                    self.actions.push("EXIT".into());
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
                self.env.get("COMPUTERNAME").cloned().unwrap_or_else(|| "ANDROID".into())
            }
            "ANDROID" => self.cmd_android(),
            "HELP" => self.cmd_help(),
            _ => {
                let ub = upper.as_bytes();
                if ub.len() == 2 && ub[1] == b':' && ub[0].is_ascii_alphabetic() {
                    return self.switch_drive(ub[0] as char);
                }
                if let Some(script) = self.resolve_script(cmd_name) {
                    let args = tokenize(args_raw);
                    return self.run_batch_file(&script, &args);
                }
                self.error_level = 9009;
                format!(
                    "'{}' is not recognized as an internal or external command,\noperable program or batch file.",
                    cmd_name
                )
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
                "The syntax of the command is incorrect.".into()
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
                .collect::<Vec<_>>()
                .join("\n");
        }
        if let Some(eq) = t.find('=') {
            let ext = t[..eq].trim().to_lowercase();
            let ft = t[eq + 1..].trim();
            if ft.is_empty() {
                self.assoc.remove(&ext);
                String::new()
            } else {
                self.assoc.insert(ext.clone(), ft.to_string());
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
                .collect::<Vec<_>>()
                .join("\n");
        }
        if let Some(eq) = t.find('=') {
            let ft = t[..eq].trim().to_string();
            let cmd = t[eq + 1..].trim();
            if cmd.is_empty() {
                self.ftype.remove(&ft);
                String::new()
            } else {
                self.ftype.insert(ft.clone(), cmd.to_string());
                format!("{}={}", ft, cmd)
            }
        } else {
            match self.ftype.get(t) {
                Some(v) => format!("{}={}", t, v),
                None => {
                    self.error_level = 1;
                    format!("File type '{}' not found or no open command associated with it.", t)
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
            " Volume in drive {} is ANDROID_STORAGE\n Volume Serial Number is 1000-2800",
            drive
        )
    }

    fn cmd_color(&mut self, args: &str) -> String {
        let code = args.trim().to_uppercase();
        if code.is_empty() {
            self.actions.push("COLOR:#0C0C0C:#CCCCCC".into());
            self.error_level = 0;
            return String::new();
        }
        let chars: Vec<char> = code.chars().collect();
        if chars.len() != 2 || chars[0] == chars[1] {
            self.error_level = 1;
            return "Invalid color attribute. Example: COLOR 0A, COLOR 1F, COLOR 07.".into();
        }
        match (win_color(chars[0]), win_color(chars[1])) {
            (Some(bg), Some(fg)) => {
                self.actions.push(format!("COLOR:{}:{}", bg, fg));
                self.error_level = 0;
                String::new()
            }
            _ => {
                self.error_level = 1;
                "Invalid color attribute. Example: COLOR 0A, COLOR 1F, COLOR 07.".into()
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
            return "File Not Found".into();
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
                Some("/O:-N") => b
                    .file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .cmp(&a.file_name().to_string_lossy().to_lowercase()),
                _ => db
                    .cmp(&da)
                    .then_with(|| {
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
                    .collect::<Vec<_>>()
                    .join("  ");
                out.push_str(&format!("{}\n", row.trim_end()));
            }
        }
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
            self.set_env("HOME", &self.current_dir.to_string_lossy());
            self.error_level = 0;
            String::new()
        } else {
            self.error_level = 1;
            "The system cannot find the path specified.".into()
        }
    }

    fn cmd_mkdir(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.is_empty() {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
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
            return "The syntax of the command is incorrect.".into();
        };
        let p = self.resolve_path(target_arg);
        if !p.exists() {
            self.error_level = 1;
            return "The system cannot find the file specified.".into();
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
                "The directory is not empty.".into()
            }
        }
    }

    fn cmd_type(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.is_empty() {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
        }
        let mut out = String::new();
        for tok in &tokens {
            let p = self.resolve_path(tok);
            match fs::read_to_string(&p) {
                Ok(content) => {
                    if content.len() > 32768 {
                        out.push_str(&content[..32768]);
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
                    return "The system cannot find the file specified.".into();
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
            return "The syntax of the command is incorrect.".into();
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
                    "        1 file(s) copied.".into()
                }
                Err(e) => {
                    self.error_level = 1;
                    format!("Copy failed: {}", e)
                }
            };
        }

        let src = self.resolve_path(src_spec);
        if !src.exists() || !src.is_file() {
            self.error_level = 1;
            return "The system cannot find the file specified.".into();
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
                "        1 file(s) copied.".into()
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
            return "The syntax of the command is incorrect.".into();
        }
        let src = self.resolve_path(&tokens[0]);
        let mut dst = self.resolve_path(&tokens[1]);
        if !src.exists() {
            self.error_level = 1;
            return "The system cannot find the file specified.".into();
        }
        if dst.is_dir() {
            if let Some(name) = src.file_name() {
                dst = dst.join(name);
            }
        }
        if fs::rename(&src, &dst).is_ok() {
            self.error_level = 0;
            return "        1 file(s) moved.".into();
        }
        if fs::copy(&src, &dst).is_ok() && fs::remove_file(&src).is_ok() {
            self.error_level = 0;
            "        1 file(s) moved.".into()
        } else {
            self.error_level = 1;
            "Move failed.".into()
        }
    }

    fn cmd_rename(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        if tokens.len() < 2 {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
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
            "The system cannot find the file specified.".into()
        }
    }

    fn cmd_del(&mut self, args: &str) -> String {
        let tokens = tokenize(args);
        let Some(target_arg) = tokens.iter().find(|t| !t.starts_with('/')) else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
        };
        if target_arg.contains('*') || target_arg.contains('?') {
            let p = self.resolve_path(target_arg);
            let parent = p
                .parent()
                .filter(|x| !x.as_os_str().is_empty())
                .unwrap_or(&self.current_dir);
            let pat = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| target_arg.clone());
            let mut deleted = 0usize;
            if let Ok(rd) = fs::read_dir(parent) {
                for entry in rd.filter_map(|e| e.ok()) {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if entry.path().is_file() && wildcard_match(&pat, &name) {
                        if fs::remove_file(entry.path()).is_ok() {
                            deleted += 1;
                        }
                    }
                }
            }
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
            "Access is denied.".into()
        }
    }

    fn cmd_set(&mut self, args: &str) -> String {
        if args.is_empty() {
            self.error_level = 0;
            return self
                .env
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect::<Vec<_>>()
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
            return "The syntax of the command is incorrect.".into();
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
        } else if let Some(eq) = rest.find("==") {
            let lhs = rest[..eq].trim().trim_matches('"');
            let (rhs, after) = split_first_token(rest[eq + 2..].trim());
            let rhs_clean = rhs.trim_matches('"');
            let eq_ok = if ci {
                lhs.eq_ignore_ascii_case(rhs_clean)
            } else {
                lhs == rhs_clean
            };
            (eq_ok, after)
        } else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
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
            return "The syntax of the command is incorrect.".into();
        };
        let header = t[..do_pos].trim();
        let body = t[do_pos + 4..].trim();
        let Some(in_start) = header.find('(') else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
        };
        let Some(in_end) = header.rfind(')') else {
            self.error_level = 1;
            return "The syntax of the command is incorrect.".into();
        };
        let inner = &header[in_start + 1..in_end];
        let is_range = header.len() >= 2 && header[..2].eq_ignore_ascii_case("/L");
        let is_dirs = header.len() >= 2 && header[..2].eq_ignore_ascii_case("/D");
        let var_token = header
            .split_whitespace()
            .find(|tok| tok.starts_with('%'))
            .unwrap_or("%i");

        let mut items: Vec<String> = Vec::new();
        if is_range {
            let nums: Vec<i64> = inner
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|s| s.trim().parse::<i64>().ok())
                .collect();
            if nums.len() >= 3 {
                let (mut cur, step, end) = (nums[0], if nums[1] == 0 { 1 } else { nums[1] }, nums[2]);
                while (step > 0 && cur <= end) || (step < 0 && cur >= end) {
                    items.push(cur.to_string());
                    cur += step;
                    if items.len() > 1000 {
                        break;
                    }
                }
            }
        } else if is_dirs {
            if let Ok(rd) = fs::read_dir(&self.current_dir) {
                for e in rd.filter_map(|x| x.ok()) {
                    let name = e.file_name().to_string_lossy().to_string();
                    if e.path().is_dir() && wildcard_match(inner.trim(), &name) {
                        items.push(name);
                    }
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
            let cmd = body
                .replace(var_token, &item)
                .replace(&short_var, &item);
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
                "The system cannot find the batch file specified.".into()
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
            return "The syntax of the command is incorrect.".into();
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
            return "FIND: Parameter format not correct".into();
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
                "Invalid code page".into()
            }
        }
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
        "All 45 built-in commands (Rust native engine, cmd.exe 10.0.28000.3614):\n\
ASSOC, BREAK, CALL, CD/CHDIR, CLS, COLOR, COPY, DATE, DEL/ERASE, DIR,\n\
DPATH, ECHO, ENDLOCAL, EXIT, FOR (/L,/D), FTYPE, GOTO, IF (/I,NOT,EXIST),\n\
KEYS, MD/MKDIR, MKLINK, MOVE, PATH, PAUSE, POPD, PROMPT, PUSHD, RD/RMDIR,\n\
REM, REN/RENAME, SET (/A,/P), SETLOCAL, SHIFT, START, TIME, TITLE, TYPE,\n\
VER, VERIFY, VOL\n\n\
Extras: FIND, FINDSTR, SORT, MORE, CHCP, WHOAMI, HOSTNAME, ANDROID, HELP"
            .into()
    }

    fn switch_drive(&mut self, letter: char) -> String {
        let target = match letter {
            'C' => self.c_root.clone(),
            'D' => self.d_root.clone(),
            _ => {
                self.error_level = 1;
                return "The system cannot find the drive specified.".into();
            }
        };
        if target.exists() {
            self.current_dir = target;
            self.error_level = 0;
            String::new()
        } else {
            self.error_level = 1;
            "The system cannot find the drive specified.".into()
        }
    }

    fn resolve_script(&self, name: &str) -> Option<PathBuf> {
        let direct = self.resolve_path(name);
        if direct.exists() && direct.is_file() {
            return Some(direct);
        }
        for ext in [".bat", ".cmd", ".BAT", ".CMD"] {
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
            return "Cannot read batch file.".into();
        };
        let lines: Vec<String> = content.lines().map(|l| l.trim().to_string()).collect();
        let mut labels = BTreeMap::new();
        for (idx, line) in lines.iter().enumerate() {
            if let Some(rest) = line.strip_prefix(':') {
                labels.insert(rest.trim().to_uppercase(), idx);
            }
        }
        let mut cur_args = args.to_vec();
        let mut call_stack: Vec<usize> = Vec::new();
        let mut pc = 0usize;
        let mut guard = 0usize;
        let mut out = String::new();
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        while pc < lines.len() && guard < 2000 {
            guard += 1;
            let mut line = lines[pc].clone();
            line = line.replace("%*", &cur_args.join(" "));
            for (i, a) in cur_args.iter().enumerate() {
                line = line.replace(&format!("%{}", i + 1), a);
            }
            line = line.replace("%0", &file_name);

            if line.eq_ignore_ascii_case("SHIFT") {
                if !cur_args.is_empty() {
                    cur_args.remove(0);
                }
                pc += 1;
                continue;
            }
            if line.len() >= 6 && line[..6].eq_ignore_ascii_case("CALL :") {
                let lbl = line[6..]
                    .trim()
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_uppercase();
                if let Some(&target) = labels.get(&lbl) {
                    call_stack.push(pc + 1);
                    pc = target + 1;
                    continue;
                }
            }
            if line.len() >= 5 && line[..5].eq_ignore_ascii_case("GOTO ") {
                let lbl = line[5..].trim().trim_start_matches(':').to_uppercase();
                if lbl == "EOF" {
                    if let Some(ret) = call_stack.pop() {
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
                if let Some(ret) = call_stack.pop() {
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
    let mut last_op = "";
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            in_quote = !in_quote;
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_quote && c == '&' {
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

fn parse_redirect(input: &str) -> (String, Option<String>, bool) {
    let chars: Vec<char> = input.chars().collect();
    let mut in_quote = false;
    for i in 0..chars.len() {
        if chars[i] == '"' {
            in_quote = !in_quote;
        } else if !in_quote && chars[i] == '>' {
            let append = i + 1 < chars.len() && chars[i + 1] == '>';
            let left: String = chars[..i].iter().collect();
            let right_start = i + if append { 2 } else { 1 };
            let right: String = chars[right_start..].iter().collect();
            return (left, Some(right.trim().to_string()), append);
        }
    }
    (input.to_string(), None, false)
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);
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
    let c: String = env.get_string(&c_root).map(|s| s.into()).unwrap_or_default();
    let d: String = env.get_string(&d_root).map(|s| s.into()).unwrap_or_default();
    let m: String = env.get_string(&model).map(|s| s.into()).unwrap_or_default();
    let v: String = env.get_string(&android_ver).map(|s| s.into()).unwrap_or_default();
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
    let input: String = env.get_string(&line).map(|s| s.into()).unwrap_or_default();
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
            "Engine not initialized.".into()
        }
    } else {
        "Engine lock error.".into()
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
        .unwrap_or_else(|| "C:\\>".into());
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
    let k: String = env.get_string(&key).map(|s| s.into()).unwrap_or_default();
    let v: String = env.get_string(&value).map(|s| s.into()).unwrap_or_default();
    if let Ok(mut guard) = ENGINE.lock() {
        if let Some(eng) = guard.as_mut() {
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
    let s: String = env.get_string(&input).map(|x| x.into()).unwrap_or_default();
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
                    eng.set_env("HOME", &eng.current_dir.to_string_lossy().to_string());
                }
            }
        }
    }
}
