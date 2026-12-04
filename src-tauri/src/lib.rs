mod approval;
mod chat;
mod html;
mod mode;
mod presets;
mod rollback;
mod sandbox;
mod search;
mod shell;
mod store;
mod subagent;
mod tools;
mod web;

use approval::Pending;
use chat::ChatMessage;
use presets::Preset;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use sandbox::Sandbox;
use store::{Attachment, Database, Message, Part, Project, Provider, SearchProvider, Session, SessionTools, Settings, BUILTIN_PROJECT_ID};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use web::WebCtx;

pub struct AppState {
    pending: Arc<Pending>,
    cancel: Arc<AtomicBool>,
}

impl AppState {
    fn new() -> Self {
        Self {
            pending: Arc::new(Pending::new()),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[tauri::command]
fn approve(state: State<'_, AppState>, id: String, allowed: bool) -> bool {
    state.pending.resolve(&id, allowed)
}

#[tauri::command]
fn cancel_message(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::Relaxed);
    state.pending.deny_all();
}

#[derive(Serialize)]
struct Snapshot {
    settings: Settings,
    providers: Vec<Provider>,
    search_providers: Vec<SearchProvider>,
    projects: Vec<Project>,
    sessions: Vec<Session>,
    messages: Vec<Message>,
}

#[derive(Serialize)]
struct SendResult {
    user: Message,
    assistant: Message,
}

#[tauri::command]
fn load_all(app: AppHandle) -> Result<Snapshot, String> {
    let db = store::load(&app);
    Ok(Snapshot {
        settings: db.settings,
        providers: db.providers,
        search_providers: db.search_providers,
        projects: db.projects,
        sessions: db.sessions,
        messages: db.messages,
    })
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) {
    let mut db = store::load(&app);
    db.settings = settings;
    store::save(&app, &db);
}

#[tauri::command]
fn list_presets() -> Vec<Preset> {
    presets::PRESETS.to_vec()
}

#[tauri::command]
fn model_info(protocol: String, model: String) -> presets::ModelInfo {
    presets::model_info(&protocol, &model)
}

#[tauri::command]
fn add_provider(app: AppHandle, provider: Provider) -> Result<Provider, String> {
    let mut db = store::load(&app);
    let mut p = provider;
    if p.id.is_empty() {
        p.id = store::new_id();
    }
    db.providers.push(p.clone());
    store::save(&app, &db);
    Ok(p)
}

#[tauri::command]
fn update_provider(app: AppHandle, provider: Provider) {
    let mut db = store::load(&app);
    if let Some(slot) = db.providers.iter_mut().find(|p| p.id == provider.id) {
        *slot = provider;
    }
    store::save(&app, &db);
}

#[tauri::command]
fn delete_provider(app: AppHandle, id: String) {
    let mut db = store::load(&app);
    db.providers.retain(|p| p.id != id);
    store::save(&app, &db);
}

#[tauri::command]
fn list_search_presets() -> Vec<search::SearchPreset> {
    search::SEARCH_PRESETS.to_vec()
}

#[tauri::command]
fn add_search_provider(app: AppHandle, provider: SearchProvider) -> Result<SearchProvider, String> {
    let mut db = store::load(&app);
    let mut p = provider;
    if p.id.is_empty() {
        p.id = store::new_id();
    }
    db.search_providers.push(p.clone());
    store::save(&app, &db);
    Ok(p)
}

#[tauri::command]
fn update_search_provider(app: AppHandle, provider: SearchProvider) {
    let mut db = store::load(&app);
    if let Some(slot) = db.search_providers.iter_mut().find(|p| p.id == provider.id) {
        *slot = provider;
    }
    store::save(&app, &db);
}

#[tauri::command]
fn delete_search_provider(app: AppHandle, id: String) {
    let mut db = store::load(&app);
    db.search_providers.retain(|p| p.id != id);
    // 默认项一并撤掉
    if db.settings.search_provider == id {
        db.settings.search_provider = String::new();
    }
    if db.settings.fetch_provider == id {
        db.settings.fetch_provider = String::new();
    }
    store::save(&app, &db);
}

#[tauri::command]
fn create_project(app: AppHandle, name: String, dirs: Vec<String>) -> Result<Project, String> {
    let mut db = store::load(&app);
    let project = Project {
        id: store::new_id(),
        name: if name.trim().is_empty() {
            "未命名工程".to_string()
        } else {
            name.trim().to_string()
        },
        dirs,
        builtin: false,
    };
    db.projects.push(project.clone());
    let last = db.projects.len() - 1;
    let moved = db.projects.remove(last);
    let insert_at = if db.projects.first().map(|p| p.builtin).unwrap_or(false) {
        1
    } else {
        0
    };
    db.projects.insert(insert_at.min(db.projects.len()), moved);
    store::save(&app, &db);
    Ok(project)
}

#[tauri::command]
fn reorder_projects(app: AppHandle, ids: Vec<String>) {
    let mut db = store::load(&app);
    let mut ordered: Vec<Project> = Vec::new();
    for id in &ids {
        if let Some(pos) = db.projects.iter().position(|p| &p.id == id) {
            ordered.push(db.projects.remove(pos));
        }
    }
    for p in db.projects.drain(..) {
        ordered.push(p);
    }
    let builtin = ordered.iter().position(|p| p.builtin);
    if let Some(pos) = builtin {
        if pos != 0 {
            let p = ordered.remove(pos);
            ordered.insert(0, p);
        }
    }
    db.projects = ordered;
    store::save(&app, &db);
}

#[tauri::command]
fn update_project(app: AppHandle, id: String, name: String, dirs: Vec<String>) -> Result<(), String> {
    if id == BUILTIN_PROJECT_ID {
        return Err("默认工程不可修改".to_string());
    }
    let mut db = store::load(&app);
    if let Some(p) = db.projects.iter_mut().find(|p| p.id == id) {
        p.name = if name.trim().is_empty() {
            "未命名工程".to_string()
        } else {
            name.trim().to_string()
        };
        p.dirs = dirs;
    }
    store::save(&app, &db);
    Ok(())
}

#[tauri::command]
fn delete_project(app: AppHandle, id: String) -> Result<(), String> {
    if id == BUILTIN_PROJECT_ID {
        return Err("默认工程不可删除".to_string());
    }
    let mut db = store::load(&app);
    db.projects.retain(|p| p.id != id);
    for s in db.sessions.iter_mut() {
        if s.project_id == id {
            s.project_id = BUILTIN_PROJECT_ID.to_string();
        }
    }
    store::save(&app, &db);
    Ok(())
}

#[tauri::command]
fn create_session(app: AppHandle, project_id: String) -> Result<Session, String> {
    let mut db = store::load(&app);
    if !db.projects.iter().any(|p| p.id == project_id) {
        return Err("工程不存在".to_string());
    }
    let count = db
        .sessions
        .iter()
        .filter(|s| s.project_id == project_id)
        .count();
    let session = Session {
        id: store::new_id(),
        project_id,
        title: format!("新会话 {}", count + 1),
        created_at: store::now_ms(),
        last_prompt_tokens: 0,
        last_cached_tokens: 0,
        tools: SessionTools::default(),
        mode: "work".to_string(),
    };
    db.sessions.push(session.clone());
    store::save(&app, &db);
    Ok(session)
}

#[tauri::command]
fn update_session(app: AppHandle, id: String, title: String) {
    let mut db = store::load(&app);
    if let Some(s) = db.sessions.iter_mut().find(|s| s.id == id) {
        s.title = title.trim().to_string();
    }
    store::save(&app, &db);
}

#[tauri::command]
fn delete_session(app: AppHandle, id: String) {
    let mut db = store::load(&app);
    db.sessions.retain(|s| s.id != id);
    db.messages.retain(|m| m.session_id != id);
    // 变更轨迹随会话消失
    db.changes.retain(|c| c.session_id != id);
    // 会话附件目录与会话共存亡
    let _ = std::fs::remove_dir_all(store::session_dir(&app, &id));
    store::save(&app, &db);
}

#[tauri::command]
fn get_messages(app: AppHandle, session_id: String) -> Result<Vec<Message>, String> {
    let db = store::load(&app);
    Ok(db
        .messages
        .into_iter()
        .filter(|m| m.session_id == session_id)
        .collect())
}

#[tauri::command]
fn get_messages_sync(app: AppHandle, session_id: String) -> Result<Vec<Message>, String> {
    get_messages(app, session_id)
}

// 变更列表只带元信息
#[derive(Serialize)]
struct ChangeSummary {
    id: String,
    message_id: String,
    path: String,
    existed: bool,
    known: bool,
    created_at: i64,
}

#[derive(Serialize)]
struct ChangeDiff {
    path: String,
    existed: bool,
    known: bool,
    diff: String,
}

#[tauri::command]
fn get_changes(app: AppHandle, session_id: String) -> Vec<ChangeSummary> {
    let db = store::load(&app);
    db.changes
        .iter()
        .filter(|c| c.session_id == session_id)
        .map(|c| ChangeSummary {
            id: c.id.clone(),
            message_id: c.message_id.clone(),
            path: c.path.clone(),
            existed: c.existed,
            known: c.known,
            created_at: c.created_at,
        })
        .collect()
}

#[tauri::command]
fn get_change_diff(
    app: AppHandle,
    session_id: String,
    change_id: String,
) -> Result<ChangeDiff, String> {
    let db = store::load(&app);
    let c = db
        .changes
        .iter()
        .find(|c| c.session_id == session_id && c.id == change_id)
        .ok_or_else(|| "变更记录不存在".to_string())?;
    let known = c.known && c.before.is_some();
    let diff = match &c.before {
        Some(before) if known => tools::diff_text(before, &c.after),
        _ => String::new(),
    };
    Ok(ChangeDiff {
        path: c.path.clone(),
        existed: c.existed,
        known,
        diff,
    })
}

#[tauri::command]
fn update_session_tools(app: AppHandle, id: String, tools: SessionTools) -> Result<(), String> {
    let mut db = store::load(&app);
    let s = db
        .sessions
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or_else(|| "会话不存在".to_string())?;
    s.tools = tools;
    store::save(&app, &db);
    Ok(())
}

#[tauri::command]
fn update_session_mode(app: AppHandle, id: String, mode: String) -> Result<(), String> {
    if !mode::is_valid(&mode) {
        return Err("模式不存在".to_string());
    }
    let mut db = store::load(&app);
    let s = db
        .sessions
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or_else(|| "会话不存在".to_string())?;
    s.mode = mode;
    store::save(&app, &db);
    Ok(())
}

#[tauri::command]
fn rollback_preview(
    app: AppHandle,
    session_id: String,
    message_id: String,
) -> Result<rollback::RollbackPlan, String> {
    let db = store::load(&app);
    rollback::preview(&db, &session_id, &message_id).ok_or_else(|| "消息不存在".to_string())
}

#[tauri::command]
fn rollback_apply(
    app: AppHandle,
    session_id: String,
    message_id: String,
    force: bool,
) -> Result<rollback::RollbackReport, String> {
    let mut db = store::load(&app);
    if !force {
        if let Some(plan) = rollback::preview(&db, &session_id, &message_id) {
            if !plan.restorable {
                return Err("部分文件无法还原，需确认后才能回溯".to_string());
            }
        }
    }
    let report = rollback::apply(&mut db, &session_id, &message_id)?;
    store::save(&app, &db);
    Ok(report)
}

// 提示词拼接
fn join_prompt(base: &str, extra: &str) -> String {
    let extra = extra.trim();
    if extra.is_empty() {
        return base.to_string();
    }
    if base.is_empty() {
        return extra.to_string();
    }
    format!("{base}\n\n{extra}")
}

// 会话模式
fn session_mode(db: &Database, session_id: &str) -> String {
    db.sessions
        .iter()
        .find(|s| s.id == session_id)
        .map(|s| s.mode.clone())
        .filter(|m| mode::is_valid(m))
        .unwrap_or_else(|| mode::WORK.to_string())
}

// 沙箱根
fn session_sandbox(db: &Database, session_id: &str, policy: &mode::Policy) -> Option<Sandbox> {
    if !policy.sandbox {
        return None;
    }
    let dirs: Vec<String> = db
        .sessions
        .iter()
        .find(|s| s.id == session_id)
        .and_then(|s| db.projects.iter().find(|p| p.id == s.project_id))
        .map(|p| p.dirs.clone())
        .unwrap_or_default();
    Some(Sandbox::new(&dirs))
}

// 模式提示词
fn mode_prompt(db: &Database, agent_mode: &str) -> String {
    match agent_mode {
        "readonly" => db.settings.readonly_prompt.clone(),
        "strict" => db.settings.strict_prompt.clone(),
        _ => db.settings.work_prompt.clone(),
    }
}

// 按设置挑出默认供应商
fn web_ctx(db: &Database) -> WebCtx {
    if !db.settings.web_search {
        return WebCtx::default();
    }
    let pick = |id: &str| {
        db.search_providers
            .iter()
            .find(|p| !id.is_empty() && p.id == id)
            .cloned()
    };
    // 默认项缺失时回落到首个可搜索的供应商
    let search = pick(&db.settings.search_provider).or_else(|| {
        db.search_providers
            .iter()
            .find(|p| search::supports(&p.protocol, "search"))
            .cloned()
    });
    // 解析服务留空即本地直取
    let reader = pick(&db.settings.fetch_provider)
        .filter(|p| search::supports(&p.protocol, "extract"));
    WebCtx { search, reader }
}

// 外链交给系统浏览器
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("不是网页地址".to_string());
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if (scheme != "http" && scheme != "https") || host.is_empty() {
        return Err("仅支持 http 与 https 地址".to_string());
    }
    spawn_open(&url).map_err(|e| e.to_string())
}

// 不弹出控制台窗口
#[cfg(windows)]
fn spawn_open(url: &str) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(0x08000000)
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "macos")]
fn spawn_open(url: &str) -> std::io::Result<()> {
    std::process::Command::new("open").arg(url).spawn().map(|_| ())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn spawn_open(url: &str) -> std::io::Result<()> {
    std::process::Command::new("xdg-open").arg(url).spawn().map(|_| ())
}

pub(crate) fn estimate_tokens(text: &str) -> u64 {
    let mut cjk: f64 = 0.0;
    let mut other: f64 = 0.0;
    for ch in text.chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&ch)
            || ('\u{3040}'..='\u{30ff}').contains(&ch)
            || ('\u{ac00}'..='\u{d7af}').contains(&ch)
        {
            cjk += 1.0;
        } else {
            other += 1.0;
        }
    }
    (cjk * 0.6 + other * 0.3).round() as u64
}

// 附件以索引行告知路径与大小
fn index_lines(app: &AppHandle, session_id: &str, attachments: &[Attachment]) -> String {
    let dir = store::session_dir(app, session_id);
    let mut out = String::new();
    for a in attachments {
        out.push_str(&format!(
            "[附件] {} · {} · {}\n",
            a.name,
            store::fmt_size(a.size),
            dir.join(&a.file).display()
        ));
    }
    out
}

fn build_history(
    app: &AppHandle,
    db: &Database,
    session_id: &str,
    protocol: &str,
    strip_thinking: bool,
    strip_duplicates: bool,
) -> Vec<ChatMessage> {
    use std::collections::hash_map::DefaultHasher;
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};

    let mut out: Vec<ChatMessage> = Vec::new();
    let mut seen: HashMap<u64, usize> = HashMap::new();
    let mut call_seq: usize = 0;
    let assistant_total = db
        .messages
        .iter()
        .filter(|m| m.session_id == session_id && m.role == "assistant")
        .count();
    let mut assistant_index: usize = 0;

    for m in db.messages.iter().filter(|m| m.session_id == session_id) {
        if m.role != "assistant" {
            let mut content = m.content.clone();
            if !m.attachments.is_empty() {
                if !content.is_empty() {
                    content.push('\n');
                }
                content.push_str(index_lines(app, session_id, &m.attachments).trim_end());
            }
            out.push(ChatMessage::text(&m.role, &content));
            continue;
        }

        assistant_index += 1;
        // 只保留第一次和最近一次回复的思考
        let keep_thinking =
            !strip_thinking || assistant_index == 1 || assistant_index == assistant_total;
        let reasoning = if keep_thinking && !m.reasoning.is_empty() {
            Some(m.reasoning.clone())
        } else {
            None
        };

        let tool_parts: Vec<&Part> = m
            .parts
            .iter()
            .filter(|p| p.kind == "tool" && !p.tool_name.is_empty())
            .collect();

        if tool_parts.is_empty() {
            if m.content.is_empty() && reasoning.is_none() {
                continue;
            }
            out.push(ChatMessage::with_reasoning("assistant", &m.content, reasoning));
            continue;
        }

        let mut calls: Vec<serde_json::Value> = Vec::new();
        let mut results: Vec<(String, String, String)> = Vec::new();
        for p in &tool_parts {
            call_seq += 1;
            let id = if p.tool_call_id.is_empty() {
                format!("call_{call_seq}")
            } else {
                p.tool_call_id.clone()
            };
            let args = if p.tool_args.is_empty() {
                "{}".to_string()
            } else {
                p.tool_args.clone()
            };
            calls.push(serde_json::json!({
                "id": id,
                "type": "function",
                "function": {
                    "name": p.tool_name.clone(),
                    "arguments": args
                }
            }));

            let mut detail = p.detail.clone();
            if strip_duplicates && !detail.is_empty() {
                let mut hasher = DefaultHasher::new();
                detail.hash(&mut hasher);
                let hash = hasher.finish();
                if let Some(first) = seen.get(&hash) {
                    detail = format!(
                        "[重复工具结果，与第 {first} 次相同，已省略 {} 字节]",
                        p.detail.len()
                    );
                } else {
                    seen.insert(hash, call_seq);
                }
            }
            results.push((id, p.tool_name.clone(), detail));
        }

        out.push(ChatMessage {
            role: "assistant".to_string(),
            content: m.content.clone(),
            reasoning,
            tool_calls: Some(serde_json::Value::Array(calls)),
            tool_call_id: None,
            media: None,
        });

        let first_id = results.first().map(|r| r.0.clone()).unwrap_or_default();
        if protocol == "anthropic" {
            let blocks: Vec<serde_json::Value> = results
                .iter()
                .map(|(id, _, detail)| {
                    serde_json::json!({
                        "type": "tool_result",
                        "tool_use_id": id,
                        "content": detail
                    })
                })
                .collect();
            out.push(ChatMessage {
                role: "user".to_string(),
                content: serde_json::Value::Array(blocks).to_string(),
                reasoning: None,
                tool_calls: None,
                tool_call_id: Some(first_id),
                media: None,
            });
        } else if protocol == "gemini" {
            let parts: Vec<serde_json::Value> = results
                .iter()
                .map(|(_, name, detail)| {
                    serde_json::json!({
                        "functionResponse": {
                            "name": name,
                            "response": { "result": detail }
                        }
                    })
                })
                .collect();
            out.push(ChatMessage {
                role: "user".to_string(),
                content: serde_json::Value::Array(parts).to_string(),
                reasoning: None,
                tool_calls: None,
                tool_call_id: Some(first_id),
                media: None,
            });
        } else {
            for (id, _, detail) in results {
                out.push(ChatMessage {
                    role: "tool".to_string(),
                    content: detail,
                    reasoning: None,
                    tool_calls: None,
                    tool_call_id: Some(id),
                    media: None,
                });
            }
        }
    }

    out
}

// 提示词注入只改发给模型的最新一条用户消息
fn apply_prompt_inject(history: &mut [ChatMessage], inject: &store::PromptInject) {
    let text = inject.content.trim();
    if !inject.enabled || text.is_empty() {
        return;
    }
    let Some(last) = history.last_mut() else { return };
    if last.role != "user" {
        return;
    }
    last.content = if inject.position == "after" {
        format!("{}\n\n{}", last.content, text)
    } else {
        format!("{}\n\n{}", text, last.content)
    };
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[tauri::command]
fn save_upload(app: AppHandle, request: tauri::ipc::Request) -> Result<Attachment, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("上传内容为空".to_string());
    };
    let headers = request.headers();
    let session_id = percent_decode(
        headers
            .get("x-session-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    );
    let name = percent_decode(
        headers
            .get("x-file-name")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    );
    let mime = percent_decode(
        headers
            .get("x-mime")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    );
    if name.is_empty() {
        return Err("文件名为空".to_string());
    }
    let db = store::load(&app);
    if !db.sessions.iter().any(|s| s.id == session_id) {
        return Err("会话不存在".to_string());
    }
    store::save_attachment(&app, &session_id, &name, &mime, bytes)
}

#[tauri::command]
fn read_attachment(
    app: AppHandle,
    session_id: String,
    file: String,
) -> Result<tauri::ipc::Response, String> {
    if file.contains("..") {
        return Err("非法路径".to_string());
    }
    let path = store::session_dir(&app, &session_id).join(&file);
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn estimate_context(
    session_id: String,
    provider_id: String,
    app: AppHandle,
    system_prompt: String,
    strip_thinking: bool,
) -> Result<(u64, u64, Option<(u64, u64)>), String> {
    let db = store::load(&app);
    let agent_mode = session_mode(&db, &session_id);
    let policy = mode::Policy::for_mode(&agent_mode);
    let system_prompt = join_prompt(&system_prompt, &mode_prompt(&db, &agent_mode));
    let mut total = estimate_tokens(&system_prompt);

    let protocol = db
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .or_else(|| db.providers.first())
        .map(|p| p.protocol.clone())
        .unwrap_or_else(|| "openai".to_string());
    let with_search = policy.search && web_ctx(&db).search.is_some();
    let tools_json = match protocol.as_str() {
        "anthropic" => tools::anthropic_tools(&policy, with_search),
        "gemini" => tools::gemini_tools(&policy, with_search),
        _ => tools::openai_tools(&policy, with_search),
    };
    total += estimate_tokens(&tools_json.to_string());

    let mut history = build_history(
        &app,
        &db,
        &session_id,
        &protocol,
        strip_thinking,
        db.settings.strip_duplicate_tool_results,
    );
    // 估算与真实发送一致
    let inject = db
        .sessions
        .iter()
        .find(|s| s.id == session_id)
        .map(|s| s.tools.prompt_inject.clone())
        .unwrap_or_default();
    apply_prompt_inject(&mut history, &inject);
    for m in &history {
        total += estimate_tokens(&serde_json::to_string(m).unwrap_or_default());
    }
    let window = db
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .or_else(|| db.providers.first())
        .map(|p| presets::context_window(&p.model))
        .unwrap_or(200_000);

    let last_usage = db
        .sessions
        .iter()
        .find(|s| s.id == session_id)
        .and_then(|s| {
            if s.last_prompt_tokens > 0 {
                Some((s.last_prompt_tokens, s.last_cached_tokens))
            } else {
                None
            }
        });

    Ok((total, window, last_usage))
}

#[tauri::command]
async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    provider_id: String,
    content: String,
    attachments: Vec<Attachment>,
    channel: Channel<chat::StreamEvent>,
) -> Result<SendResult, String> {
    state.cancel.store(false, Ordering::Relaxed);

    let started = Instant::now();
    let assistant_id = store::new_id();
    let user_id = store::new_id();
    let (provider, mut history, root, system_prompt, subagent_prompt, inline_ids, model, inject, web, policy, sandbox) = {
        let mut db = store::load(&app);
        if !db.sessions.iter().any(|s| s.id == session_id) {
            return Err("会话不存在".to_string());
        }
        let provider = db
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned()
            .ok_or_else(|| "模型未配置".to_string())?;
        let model = if provider.name.is_empty() {
            provider.model.clone()
        } else if provider.model.is_empty() {
            provider.name.clone()
        } else {
            format!("{} · {}", provider.name, provider.model)
        };
        db.messages.push(Message {
            id: user_id.clone(),
            session_id: session_id.clone(),
            role: "user".to_string(),
            content: content.clone(),
            reasoning: String::new(),
            parts: Vec::new(),
            attachments: attachments.clone(),
            created_at: store::now_ms(),
            model: String::new(),
            elapsed_ms: 0,
            output_ms: 0,
            output_tokens: 0,
        });
        if let Some(s) = db.sessions.iter_mut().find(|s| s.id == session_id) {
            if s.title.starts_with("新会话") {
                s.title = content.chars().take(20).collect();
            }
        }
        let mut history = build_history(
            &app,
            &db,
            &session_id,
            &provider.protocol,
            db.settings.strip_thinking,
            db.settings.strip_duplicate_tool_results,
        );
        // 仅最新一条用户消息内联多模态
        let mut inline_ids: Vec<String> = Vec::new();
        if !attachments.is_empty() {
            if let Some(last) = history.last_mut() {
                if last.role == "user" {
                    let media = chat::inline_media(&app, &provider, &session_id, &attachments);
                    if let Some(parts) = &media {
                        inline_ids = parts.iter().map(|p| p.id.clone()).collect();
                    }
                    last.media = media;
                }
            }
        }
        let root = db
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .and_then(|s| db.projects.iter().find(|p| p.id == s.project_id))
            .and_then(|p| p.dirs.first().cloned());
        let inject = db
            .sessions
            .iter()
            .find(|s| s.id == session_id)
            .map(|s| s.tools.prompt_inject.clone())
            .unwrap_or_default();
        let web = web_ctx(&db);
        let agent_mode = session_mode(&db, &session_id);
        let policy = mode::Policy::for_mode(&agent_mode);
        let sandbox = session_sandbox(&db, &session_id, &policy);
        let system_prompt = join_prompt(&db.settings.system_prompt, &mode_prompt(&db, &agent_mode));
        db.messages.push(Message {
            id: assistant_id.clone(),
            session_id: session_id.clone(),
            role: "assistant".to_string(),
            content: String::new(),
            reasoning: String::new(),
            parts: Vec::new(),
            attachments: Vec::new(),
            created_at: store::now_ms(),
            model: model.clone(),
            elapsed_ms: 0,
            output_ms: 0,
            output_tokens: 0,
        });
        store::save(&app, &db);
        (
            provider,
            history,
            root,
            system_prompt,
            db.settings.subagent_prompt.clone(),
            inline_ids,
            model,
            inject,
            web,
            policy,
            sandbox,
        )
    };

    // 发送前把注入内容拼进最新一条用户消息
    apply_prompt_inject(&mut history, &inject);

    let usage_slot: Arc<std::sync::Mutex<Option<(u64, u64)>>> =
        Arc::new(std::sync::Mutex::new(None));
    let usage_tap = usage_slot.clone();

    let sink = Arc::new(move |event: chat::StreamEvent| {
        if let chat::StreamEvent::Usage {
            prompt_tokens,
            cached_tokens,
            ..
        } = &event
        {
            if let Ok(mut slot) = usage_tap.lock() {
                *slot = Some((*prompt_tokens, *cached_tokens));
            }
        }
        let _ = channel.send(event);
    });

    let ctx = chat::Ctx {
        root,
        sandbox,
        pending: state.pending.clone(),
        cancel: state.cancel.clone(),
        policy,
        subagent_prompt,
        web,
    };

    let result = chat::stream(
        &provider,
        &mut history,
        &system_prompt,
        sink,
        &ctx,
    )
    .await;

    match result {
        Ok(acc) => {
            let mut db3 = store::load(&app);
            if let Some(m) = db3.messages.iter_mut().find(|m| m.id == assistant_id) {
                m.content = acc.content.clone();
                m.reasoning = acc.reasoning.clone();
                m.parts = acc.parts.clone();
                m.model = model.clone();
                m.elapsed_ms = started.elapsed().as_millis() as u64;
                m.output_ms = acc.output_ms;
                m.output_tokens = acc.output_tokens;
            }
            if !inline_ids.is_empty() {
                if let Some(m) = db3.messages.iter_mut().find(|m| m.id == user_id) {
                    for a in m.attachments.iter_mut() {
                        if inline_ids.contains(&a.id) {
                            a.inline = true;
                        }
                    }
                }
            }
            let created = store::now_ms();
            for change in &acc.changes {
                db3.changes.push(store::FileChange {
                    id: store::new_id(),
                    session_id: session_id.clone(),
                    message_id: assistant_id.clone(),
                    path: change.path.clone(),
                    existed: change.existed,
                    before: change.before.clone(),
                    known: change.known(),
                    after: change.after.clone(),
                    created_at: created,
                });
            }
            if let Ok(slot) = usage_slot.lock() {
                if let Some((prompt, cached)) = *slot {
                    if let Some(s) = db3.sessions.iter_mut().find(|s| s.id == session_id) {
                        s.last_prompt_tokens = prompt;
                        s.last_cached_tokens = cached;
                    }
                }
            }
            store::save(&app, &db3);
            let user = db3.messages.iter().find(|m| m.id == user_id).cloned();
            let assistant = db3.messages.iter().find(|m| m.id == assistant_id).cloned();
            match (user, assistant) {
                (Some(user), Some(assistant)) => Ok(SendResult { user, assistant }),
                _ => Err("消息保存失败".to_string()),
            }
        }
        Err(err) => {
            let mut db3 = store::load(&app);
            if let Some(m) = db3.messages.iter_mut().find(|m| m.id == assistant_id) {
                m.content = format!("请求失败：{err}");
                m.model = model.clone();
                m.elapsed_ms = started.elapsed().as_millis() as u64;
            }
            store::save(&app, &db3);
            let user = db3.messages.iter().find(|m| m.id == user_id).cloned();
            let assistant = db3.messages.iter().find(|m| m.id == assistant_id).cloned();
            match (user, assistant) {
                (Some(user), Some(assistant)) => Ok(SendResult { user, assistant }),
                _ => Err(err),
            }
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            load_all,
            save_settings,
            list_presets,
            model_info,
            add_provider,
            update_provider,
            delete_provider,
            list_search_presets,
            add_search_provider,
            update_search_provider,
            delete_search_provider,
            open_url,
            create_project,
            update_project,
            reorder_projects,
            delete_project,
            create_session,
            update_session,
            delete_session,
            get_messages,
            get_messages_sync,
            get_changes,
            get_change_diff,
            update_session_tools,
            update_session_mode,
            save_upload,
            read_attachment,
            rollback_preview,
            rollback_apply,
            estimate_context,
            approve,
            cancel_message,
            send_message
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
