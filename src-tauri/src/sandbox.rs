use crate::shell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

// 工作目录沙箱
#[derive(Debug, Clone)]
pub struct Sandbox {
    roots: Vec<String>,
}

fn outside(path: &Path) -> String {
    format!("严格模式 越出沙箱 {}", path.display())
}

fn is_sep(c: char) -> bool {
    c == '\\' || c == '/'
}

impl Sandbox {
    pub fn new(dirs: &[String]) -> Self {
        let roots = dirs
            .iter()
            .filter(|d| !d.trim().is_empty())
            .map(|d| canon(Path::new(d)))
            .collect();
        Self { roots }
    }

    pub fn check(&self, path: &Path) -> Result<(), String> {
        if self.roots.is_empty() {
            return Err("严格模式 未设工作目录".to_string());
        }
        let full = canon(path);
        let inside = self
            .roots
            .iter()
            .any(|r| full == *r || full.starts_with(&format!("{r}\\")));
        if inside {
            Ok(())
        } else {
            Err(outside(path))
        }
    }

    // 命令路径核对
    pub fn check_command(&self, cwd: &Path, command: &str) -> Result<(), String> {
        let mut cur = cwd.to_path_buf();
        self.check(&cur)?;
        for segment in shell::statements(command) {
            let segment = segment.trim();
            if segment.is_empty() {
                continue;
            }
            let lower = segment.to_lowercase();
            // 环境变量拒绝
            if lower.contains("$env:") || lower.contains("${env:") || segment.contains('%') {
                return Err("严格模式 命令含外部路径".to_string());
            }
            let tokens = shell::tokens(segment);
            for (raw, quote) in &tokens {
                // 用户目录拒绝
                if raw.starts_with('~') || raw.to_lowercase().starts_with("$home") {
                    return Err("严格模式 命令含外部路径".to_string());
                }
                // 变量插值拒绝
                let interpolated = *quote == Some('"') && raw.contains('$');
                if interpolated || (quote.is_none() && raw.starts_with('$')) {
                    return Err("严格模式 命令含变量".to_string());
                }
                // 等号后路径
                let value = raw.rsplit('=').next().unwrap_or(raw.as_str());
                if let Some(abs) = token_path(&cur, value)? {
                    self.check(&abs)?;
                }
            }
            let Some((head, _)) = tokens.first() else {
                continue;
            };
            match shell::command_name(head).as_str() {
                "cd" | "sl" | "set-location" | "chdir" => {
                    // 切目录基准更新
                    if let Some((target, _)) = tokens.iter().skip(1).find(|(t, _)| !t.starts_with('-')) {
                        let path = Path::new(target);
                        cur = if path.is_absolute() {
                            path.to_path_buf()
                        } else {
                            cur.join(path)
                        };
                        self.check(&cur)?;
                    }
                }
                "push-location" | "pop-location" | "pushd" | "popd" => {
                    return Err("严格模式 禁止目录栈".to_string());
                }
                _ => {}
            }
        }
        Ok(())
    }
}

// 词元路径解析
fn token_path(base: &Path, raw: &str) -> Result<Option<PathBuf>, String> {
    let chars: Vec<char> = raw.chars().collect();
    // 盘符相对拒绝
    if chars.len() >= 2 && chars[0].is_ascii_alphabetic() && chars[1] == ':' {
        if chars.len() == 2 || !is_sep(chars[2]) {
            return Err("严格模式 命令含相对路径".to_string());
        }
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Ok(Some(path.to_path_buf()));
    }
    // 根相对拒绝
    if raw.starts_with('\\') || raw.starts_with('/') {
        return Err("严格模式 命令含相对路径".to_string());
    }
    // 上溯片段拼接基准
    let up = raw.split(['\\', '/']).any(|p| p == "..");
    if up {
        return Ok(Some(base.join(path)));
    }
    Ok(None)
}

// 词法归约
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

// 逐级上溯规范化
fn canon(path: &Path) -> String {
    let full = lexical(path);
    let mut cur = full.clone();
    let mut tail: Vec<OsString> = Vec::new();
    loop {
        if let Ok(real) = fs::canonicalize(&cur) {
            let mut joined = plain(&real);
            for part in tail.iter().rev() {
                joined.push(part);
            }
            return norm(&joined);
        }
        let Some(name) = cur.file_name().map(OsString::from) else {
            return norm(&full);
        };
        let Some(parent) = cur.parent().map(Path::to_path_buf) else {
            return norm(&full);
        };
        tail.push(name);
        cur = parent;
    }
}

// 规范化前缀剥离
fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy().to_string();
    if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
        return PathBuf::from(format!("\\\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix("\\\\?\\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

// 路径归一
fn norm(path: &Path) -> String {
    plain(path)
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}
