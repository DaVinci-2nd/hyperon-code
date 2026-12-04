use crate::mode::Policy;
use crate::sandbox::Sandbox;
use crate::web::WebCtx;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub struct ToolSpec {
    pub name: &'static str,
    pub desc: &'static str,
    pub params: &'static str,
}

pub const AGENT_TOOL: &str = "agent";

pub const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "read",
        desc: "读文件",
        params: r#"{"type":"object","properties":{"path":{"type":"string"},"offset":{"type":"integer"},"limit":{"type":"integer"}},"required":["path"]}"#,
    },
    ToolSpec {
        name: "write",
        desc: "写文件",
        params: r#"{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}"#,
    },
    ToolSpec {
        name: "edit",
        desc: "替换文本",
        params: r#"{"type":"object","properties":{"path":{"type":"string"},"old":{"type":"string"},"new":{"type":"string"}},"required":["path","old","new"]}"#,
    },
    ToolSpec {
        name: "list",
        desc: "列目录",
        params: r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#,
    },
    ToolSpec {
        name: "find",
        desc: "按名找文件",
        params: r#"{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"}},"required":["pattern"]}"#,
    },
    ToolSpec {
        name: "grep",
        desc: "搜内容",
        params: r#"{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"}},"required":["pattern"]}"#,
    },
    ToolSpec {
        name: "bash",
        desc: "执行命令",
        params: r#"{"type":"object","properties":{"command":{"type":"string"},"cwd":{"type":"string"}},"required":["command"]}"#,
    },
    ToolSpec {
        name: "fetch",
        desc: "取网页转 Markdown 可选 format=text/html 与 timeout 秒",
        params: r#"{"type":"object","properties":{"url":{"type":"string","description":"完整的 http 或 https 地址"},"format":{"type":"string","enum":["markdown","text","html"],"description":"返回格式 默认 markdown"},"timeout":{"type":"integer","description":"等待秒数 默认 30 最大 120"}},"required":["url"]}"#,
    },
    ToolSpec {
        name: "websearch",
        desc: "联网搜索 用于获取知识截止后的新信息 结果带来源链接 可用 fetch 继续读取",
        params: r#"{"type":"object","properties":{"query":{"type":"string","description":"搜索词"},"count":{"type":"integer","description":"条数 默认 8 最多 20"},"days":{"type":"integer","description":"只看最近多少天内的结果 可省略"}},"required":["query"]}"#,
    },
    ToolSpec {
        name: "agent",
        desc: "子代理（只读）",
        params: r#"{"type":"object","properties":{"prompt":{"type":"string"}},"required":["prompt"]}"#,
    },
];

pub fn needs_approval(tool: &str) -> bool {
    tool != "agent"
}

// 工具类别
pub fn kind_of(tool: &str) -> &'static str {
    match tool {
        "write" => "write",
        "edit" => "edit",
        "bash" => "bash",
        "fetch" => "fetch",
        "websearch" => "search",
        "agent" => "agent",
        _ => "read",
    }
}

pub fn title(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(20)
        .collect()
}

// 模式裁剪
// 联网搜索只在拿到供应商时提供给模型
fn tool_specs<'a>(
    policy: &'a Policy,
    with_search: bool,
) -> impl Iterator<Item = &'static ToolSpec> + 'a {
    TOOLS.iter().filter(move |t| {
        policy.visible(t.name) && (t.name != "websearch" || with_search)
    })
}

// 理由参数注入
fn with_reason(raw: &str) -> Value {
    let mut params: Value =
        serde_json::from_str(raw).unwrap_or(json!({"type":"object","properties":{}}));
    let Some(obj) = params.as_object_mut() else {
        return params;
    };
    if let Some(props) = obj.get_mut("properties").and_then(|v| v.as_object_mut()) {
        props.insert(
            "reason".to_string(),
            json!({"type":"string","description":"调用理由 必填 一句话"}),
        );
    }
    if !obj.contains_key("required") {
        obj.insert("required".to_string(), json!([]));
    }
    if let Some(list) = obj.get_mut("required").and_then(|v| v.as_array_mut()) {
        if !list.iter().any(|v| v.as_str() == Some("reason")) {
            list.push(json!("reason"));
        }
    }
    params
}

// 描述后缀
fn describe(policy: &Policy, desc: &str) -> String {
    if policy.reason {
        format!("{desc} 附 reason")
    } else {
        desc.to_string()
    }
}

fn parameters(policy: &Policy, raw: &str) -> Value {
    if policy.reason {
        with_reason(raw)
    } else {
        serde_json::from_str::<Value>(raw).unwrap_or(json!({"type":"object","properties":{}}))
    }
}

pub fn openai_tools(policy: &Policy, with_search: bool) -> Value {
    let list: Vec<Value> = tool_specs(policy, with_search)
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": describe(policy, t.desc),
                    "parameters": parameters(policy, t.params)
                }
            })
        })
        .collect();
    Value::Array(list)
}

pub fn anthropic_tools(policy: &Policy, with_search: bool) -> Value {
    let list: Vec<Value> = tool_specs(policy, with_search)
        .map(|t| {
            json!({
                "name": t.name,
                "description": describe(policy, t.desc),
                "input_schema": parameters(policy, t.params)
            })
        })
        .collect();
    Value::Array(list)
}

pub fn gemini_tools(policy: &Policy, with_search: bool) -> Value {
    let list: Vec<Value> = tool_specs(policy, with_search)
        .map(|t| {
            json!({
                "name": t.name,
                "description": describe(policy, t.desc),
                "parameters": parameters(policy, t.params)
            })
        })
        .collect();
    json!([{ "functionDeclarations": list }])
}

pub struct ApprovalPreview {
    pub summary: String,
    pub detail: String,
    pub kind: String,
    pub reason: String,
}

pub struct FileChangeInfo {
    pub path: String,
    pub existed: bool,
    pub before: Option<String>,
    pub after: String,
    pub recorded: bool,
}

impl FileChangeInfo {
    pub fn known(&self) -> bool {
        self.recorded && (!self.existed || self.before.is_some())
    }
}

const MAX_SNAPSHOT_BYTES: u64 = 4 * 1024 * 1024;

fn snapshot(abs: &Path) -> Result<Option<String>, ()> {
    let meta = match fs::metadata(abs) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if !meta.is_file() || meta.len() > MAX_SNAPSHOT_BYTES {
        return Err(());
    }
    fs::read_to_string(abs).map(Some).map_err(|_| ())
}

fn resolve(root: Option<&str>, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    match root {
        Some(r) if !r.is_empty() => Path::new(r).join(p),
        _ => p.to_path_buf(),
    }
}

pub fn preview(name: &str, args: &Value, root: Option<&str>) -> ApprovalPreview {
    match name {
        "write" => {
            let path = args["path"].as_str().unwrap_or("");
            let abs = resolve(root, path);
            let old = fs::read_to_string(&abs).unwrap_or_default();
            let new = args["content"].as_str().unwrap_or("");
            ApprovalPreview {
                summary: format!("写入 {path}"),
                detail: diff_text(&old, new),
                kind: "write".to_string(),
                reason: reason_of(args),
            }
        }
        "edit" => {
            let path = args["path"].as_str().unwrap_or("");
            let abs = resolve(root, path);
            let old_file = fs::read_to_string(&abs).unwrap_or_default();
            let old = args["old"].as_str().unwrap_or("");
            let new = args["new"].as_str().unwrap_or("");
            let updated = old_file.replacen(old, new, 1);
            ApprovalPreview {
                summary: format!("编辑 {path}"),
                detail: diff_text(&old_file, &updated),
                kind: "edit".to_string(),
                reason: reason_of(args),
            }
        }
        "bash" => {
            let cmd = args["command"].as_str().unwrap_or("");
            let cwd = args["cwd"].as_str().unwrap_or(root.unwrap_or(""));
            let mut detail = cmd.to_string();
            if !cwd.is_empty() {
                detail.push_str(&format!("\ncwd: {cwd}"));
            }
            ApprovalPreview {
                summary: "执行命令".to_string(),
                detail,
                kind: "bash".to_string(),
                reason: reason_of(args),
            }
        }
        "fetch" => ApprovalPreview {
            summary: format!("读取 {}", args["url"].as_str().unwrap_or("")),
            detail: String::new(),
            kind: "fetch".to_string(),
            reason: reason_of(args),
        },
        "websearch" => ApprovalPreview {
            summary: format!("搜索 {}", args["query"].as_str().unwrap_or("")),
            detail: String::new(),
            kind: "search".to_string(),
            reason: reason_of(args),
        },
        "agent" => {
            let prompt = args["prompt"].as_str().unwrap_or("");
            let brief = title(prompt);
            ApprovalPreview {
                summary: if brief.is_empty() {
                    "子代理".to_string()
                } else {
                    format!("子代理 · {brief}")
                },
                detail: prompt.to_string(),
                kind: "agent".to_string(),
                reason: reason_of(args),
            }
        }
        _ => ApprovalPreview {
            summary: format!("{name} {}", serde_json::to_string(args).unwrap_or_default()),
            detail: String::new(),
            kind: "read".to_string(),
            reason: reason_of(args),
        },
    }
}

// LCS 单元格数上限
const DIFF_CELL_LIMIT: usize = 1_500_000;

pub fn diff_text(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let n = a.len();
    let m = b.len();

    if n.saturating_mul(m) > DIFF_CELL_LIMIT {
        let mut out: Vec<String> = Vec::with_capacity(n + m + 1);
        out.push(format!("（对比规模超限，退化为整体替换：-{n} 行 / +{m} 行）"));
        for line in &a {
            out.push(format!("-{line}"));
        }
        for line in &b {
            out.push(format!("+{line}"));
        }
        return out.join("\n");
    }

    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }

    let mut ops: Vec<(char, &str)> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            ops.push((' ', a[i]));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            ops.push(('-', a[i]));
            i += 1;
        } else {
            ops.push(('+', b[j]));
            j += 1;
        }
    }
    while i < n {
        ops.push(('-', a[i]));
        i += 1;
    }
    while j < m {
        ops.push(('+', b[j]));
        j += 1;
    }

    let mut out: Vec<String> = Vec::new();
    for (mark, line) in ops {
        out.push(format!("{mark}{line}"));
    }
    out.join("\n")
}

fn change_detail(old: &str, new: &str) -> String {
    let raw = diff_text(old, new);
    if raw.is_empty() {
        return String::new();
    }
    raw
}

// 正文进上下文
// meta 只给界面
pub struct Executed {
    pub text: String,
    pub meta: String,
    pub change: Option<FileChangeInfo>,
}

impl Executed {
    pub fn plain(text: String) -> Self {
        Self {
            text,
            meta: String::new(),
            change: None,
        }
    }
}

pub fn execute_tracked(
    name: &str,
    args: &Value,
    root: Option<&str>,
    web: &WebCtx,
    sandbox: Option<&Sandbox>,
) -> Executed {
    if name != "write" && name != "edit" {
        return run(name, args, root, web, sandbox)
            .unwrap_or_else(|e| Executed::plain(format!("error: {e}")));
    }

    let path = args["path"].as_str().unwrap_or("");
    let abs = resolve(root, path);
    let existed = abs.exists();
    let before = snapshot(&abs);
    let recorded = before.is_ok();
    let before = before.ok().flatten();
    let mut output = run(name, args, root, web, sandbox)
        .unwrap_or_else(|e| Executed::plain(format!("error: {e}")));
    if output.text.starts_with("error:") {
        return output;
    }
    let after = fs::read_to_string(&abs).unwrap_or_default();
    output.change = Some(FileChangeInfo {
        path: abs.display().to_string(),
        existed,
        before,
        after,
        recorded,
    });
    output
}

// 联网工具交给 web 模块
fn run(
    name: &str,
    args: &Value,
    root: Option<&str>,
    web: &WebCtx,
    sandbox: Option<&Sandbox>,
) -> Result<Executed, String> {
    match name {
        "fetch" | "websearch" => {
            let found = crate::web::execute(name, args, web)?;
            Ok(Executed {
                text: found.detail,
                meta: found.meta,
                change: None,
            })
        }
        other => run_local(other, args, root, sandbox).map(Executed::plain),
    }
}

fn run_local(
    name: &str,
    args: &Value,
    root: Option<&str>,
    sandbox: Option<&Sandbox>,
) -> Result<String, String> {
    match name {
        "read" => {
            let path = args["path"].as_str().ok_or("缺 path")?;
            let abs = resolve(root, path);
            if let Some(sandbox) = sandbox {
                sandbox.check(&abs)?;
            }
            let text = match fs::read_to_string(&abs) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                    // 二进制文件给一行提示
                    let size = fs::metadata(&abs).map(|m| m.len()).unwrap_or(0);
                    let ext = abs.extension().and_then(|s| s.to_str()).unwrap_or("");
                    return Err(format!(
                        "二进制文件 {} · {} · 无法直接读取",
                        ext,
                        crate::store::fmt_size(size)
                    ));
                }
                Err(e) => return Err(e.to_string()),
            };
            let has_offset = args["offset"].is_number();
            let has_limit = args["limit"].is_number();
            if !has_offset && !has_limit {
                return Ok(text);
            }
            let offset = args["offset"].as_u64().unwrap_or(0) as usize;
            let lines: Vec<&str> = if has_limit {
                let limit = args["limit"].as_u64().unwrap_or(0) as usize;
                text.lines().skip(offset).take(limit).collect()
            } else {
                text.lines().skip(offset).collect()
            };
            Ok(lines.join("\n"))
        }
        "write" => {
            let path = args["path"].as_str().ok_or("缺 path")?;
            let content = args["content"].as_str().unwrap_or("");
            let abs = resolve(root, path);
            if let Some(sandbox) = sandbox {
                sandbox.check(&abs)?;
            }
            let before = fs::read_to_string(&abs).unwrap_or_default();
            if let Some(parent) = abs.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::write(&abs, content).map_err(|e| e.to_string())?;
            let diff = change_detail(&before, content);
            if diff.is_empty() {
                Ok(format!("ok {}", abs.display()))
            } else {
                Ok(format!("ok {}\n---diff---\n{}", abs.display(), diff))
            }
        }
        "edit" => {
            let path = args["path"].as_str().ok_or("缺 path")?;
            let old = args["old"].as_str().ok_or("缺 old")?;
            let new = args["new"].as_str().unwrap_or("");
            let abs = resolve(root, path);
            if let Some(sandbox) = sandbox {
                sandbox.check(&abs)?;
            }
            let text = fs::read_to_string(&abs).map_err(|e| e.to_string())?;
            if !text.contains(old) {
                return Err("未找到待替换文本".to_string());
            }
            let updated = text.replacen(old, new, 1);
            fs::write(&abs, &updated).map_err(|e| e.to_string())?;
            let diff = change_detail(&text, &updated);
            if diff.is_empty() {
                Ok(format!("ok {}", abs.display()))
            } else {
                Ok(format!("ok {}\n---diff---\n{}", abs.display(), diff))
            }
        }
        "list" => {
            let path = args["path"].as_str().unwrap_or(".");
            let abs = resolve(root, path);
            if let Some(sandbox) = sandbox {
                sandbox.check(&abs)?;
            }
            let mut out: Vec<String> = Vec::new();
            for entry in fs::read_dir(&abs).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let is_dir = entry.path().is_dir();
                let name = entry.file_name().to_string_lossy().to_string();
                out.push(if is_dir { format!("{name}/") } else { name });
            }
            out.sort();
            Ok(out.join("\n"))
        }
        "find" => {
            let pattern = args["pattern"].as_str().ok_or("缺 pattern")?;
            let base = resolve(root, args["path"].as_str().unwrap_or("."));
            if let Some(sandbox) = sandbox {
                sandbox.check(&base)?;
            }
            let mut out: Vec<String> = Vec::new();
            walk(&base, pattern, &mut out, sandbox);
            Ok(out.join("\n"))
        }
        "grep" => {
            let pattern = args["pattern"].as_str().ok_or("缺 pattern")?;
            let base = resolve(root, args["path"].as_str().unwrap_or("."));
            if let Some(sandbox) = sandbox {
                sandbox.check(&base)?;
            }
            let mut out: Vec<String> = Vec::new();
            grep_dir(&base, pattern, &mut out, sandbox);
            Ok(out.join("\n"))
        }
        "bash" => {
            let command = args["command"].as_str().ok_or("缺 command")?;
            let cwd = args["cwd"]
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| root.map(|s| s.to_string()))
                .unwrap_or_default();
            let mut cmd = Command::new("powershell");
            cmd.arg("-NoProfile").arg("-Command").arg(command);
            if !cwd.is_empty() {
                cmd.current_dir(&cwd);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let output = cmd.output().map_err(|e| e.to_string())?;
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            let mut text = format!("> {command}\n");
            if !cwd.is_empty() {
                text.push_str(&format!("cwd: {cwd}\n"));
            }
            text.push_str("---output---\n");
            text.push_str(&stdout);
            if !stderr.is_empty() {
                text.push_str(&stderr);
            }
            Ok(text)
        }
        _ => Err(format!("未知工具 {name}")),
    }
}

pub fn execute_bash_streaming(
    args: &Value,
    root: Option<&str>,
    on_output: Arc<dyn Fn(String) + Send + Sync>,
) -> String {
    let command = match args["command"].as_str() {
        Some(value) => value.to_string(),
        None => return "error: 缺 command".to_string(),
    };
    let cwd = args["cwd"]
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| root.map(|s| s.to_string()))
        .unwrap_or_default();

    let mut cmd = Command::new("powershell");
    cmd.arg("-NoProfile").arg("-Command").arg(&command);
    if !cwd.is_empty() {
        cmd.current_dir(&cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(value) => value,
        Err(error) => return format!("error: {error}"),
    };

    let (tx, rx) = mpsc::channel::<(bool, String)>();
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(thread::spawn(move || read_stream(stdout, false, tx)));
    }
    if let Some(stderr) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(thread::spawn(move || read_stream(stderr, true, tx)));
    }
    drop(tx);

    let mut stdout_all = String::new();
    let mut stderr_all = String::new();
    let mut pending = String::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok((is_stderr, chunk)) => {
                if is_stderr {
                    stderr_all.push_str(&chunk);
                } else {
                    stdout_all.push_str(&chunk);
                }
                pending.push_str(&chunk);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !pending.is_empty() {
                    on_output(std::mem::take(&mut pending));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if !pending.is_empty() {
        on_output(pending);
    }
    for reader in readers {
        let _ = reader.join();
    }
    let _ = child.wait();

    let mut text = format!("> {command}\n");
    if !cwd.is_empty() {
        text.push_str(&format!("cwd: {cwd}\n"));
    }
    text.push_str("---output---\n");
    text.push_str(&stdout_all);
    if !stderr_all.is_empty() {
        text.push_str(&stderr_all);
    }
    text
}

fn read_stream<R: std::io::Read>(
    stream: R,
    is_stderr: bool,
    tx: mpsc::Sender<(bool, String)>,
) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&buf).to_string();
                if tx.send((is_stderr, text)).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}

fn walk(dir: &Path, pattern: &str, out: &mut Vec<String>, sandbox: Option<&Sandbox>) {
    if let Some(sandbox) = sandbox {
        if sandbox.check(dir).is_err() {
            return;
        }
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if glob_match(pattern, &name) {
            out.push(path.display().to_string());
        }
        if path.is_dir() {
            walk(&path, pattern, out, sandbox);
        }
    }
}

fn glob_match(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(suffix) = pattern.strip_prefix("*.") {
        return name.ends_with(&format!(".{suffix}"));
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return name.starts_with(prefix);
    }
    name == pattern
}

fn grep_dir(dir: &Path, pattern: &str, out: &mut Vec<String>, sandbox: Option<&Sandbox>) {
    if let Some(sandbox) = sandbox {
        if sandbox.check(dir).is_err() {
            return;
        }
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            grep_dir(&path, pattern, out, sandbox);
            continue;
        }
        if let Some(sandbox) = sandbox {
            if sandbox.check(&path).is_err() {
                continue;
            }
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if line.contains(pattern) {
                out.push(format!("{}:{}:{}", path.display(), idx + 1, line.trim()));
            }
        }
    }
}

// 调用理由
pub fn reason_of(args: &Value) -> String {
    args["reason"].as_str().unwrap_or("").trim().to_string()
}

// 阻止结果
pub fn blocked(name: &str, args: &Value) -> ApprovalPreview {
    ApprovalPreview {
        summary: format!("{name} 已阻止"),
        detail: String::new(),
        kind: kind_of(name).to_string(),
        reason: reason_of(args),
    }
}

// 模式守卫
pub fn guard(
    policy: &Policy,
    sandbox: Option<&Sandbox>,
    name: &str,
    args: &Value,
    root: Option<&str>,
) -> Result<(), String> {
    if !policy.visible(name) {
        return Err(format!("{} 禁止 {name}", policy.label));
    }
    if policy.reason && reason_of(args).is_empty() {
        return Err("缺 reason".to_string());
    }
    if name == "bash" {
        let command = args["command"].as_str().unwrap_or("");
        if policy.shell_readonly {
            crate::shell::readonly_check(command)?;
        }
        if let Some(sandbox) = sandbox {
            let cwd = resolve(root, args["cwd"].as_str().unwrap_or("."));
            sandbox.check_command(&cwd, command)?;
        }
        return Ok(());
    }
    let Some(sandbox) = sandbox else {
        return Ok(());
    };
    let path = match name {
        "read" | "write" | "edit" | "list" | "find" | "grep" => {
            args["path"].as_str().unwrap_or(".")
        }
        _ => return Ok(()),
    };
    sandbox.check(&resolve(root, path))
}
