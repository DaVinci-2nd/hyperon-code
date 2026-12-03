use crate::html;
use crate::search::{self, Recency};
use crate::store::SearchProvider;
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;

// 单次搜索最多返回的条数
pub const MAX_HITS: u8 = 20;
// 单页进入上下文的字符上限
pub const MAX_PAGE_CHARS: usize = 60_000;
// 响应体上限
const MAX_RESPONSE_BYTES: u64 = 5 * 1024 * 1024;
const DEFAULT_TIMEOUT: u64 = 30;
const MAX_TIMEOUT: u64 = 120;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 HyperonCode/1.0";

// 按设置挑出的供应商
#[derive(Debug, Clone, Default)]
pub struct WebCtx {
    pub search: Option<SearchProvider>,
    pub reader: Option<SearchProvider>,
}

// 正文进上下文
// meta 只给界面
pub struct WebResult {
    pub detail: String,
    pub meta: String,
}

pub fn execute(name: &str, args: &Value, ctx: &WebCtx) -> Result<WebResult, String> {
    match name {
        "websearch" => search_tool(args, ctx),
        "fetch" => fetch_tool(args, ctx),
        other => Err(format!("未知联网工具 {other}")),
    }
}

fn search_tool(args: &Value, ctx: &WebCtx) -> Result<WebResult, String> {
    let query = args["query"].as_str().ok_or("缺 query")?.trim();
    if query.is_empty() {
        return Err("搜索词为空".to_string());
    }
    let Some(provider) = &ctx.search else {
        return Err("未配置搜索供应商 请在设置的联网搜索里添加".to_string());
    };
    let count = args["count"].as_u64().unwrap_or(8).clamp(1, MAX_HITS as u64) as u8;
    let recency = args["days"].as_u64().and_then(Recency::from_days);
    let hits = search::search(provider, query, count, recency)?;

    let meta = json!({ "provider": provider.name, "results": hits });
    let detail = if hits.is_empty() {
        "没有搜到相关结果 请换个说法再试".to_string()
    } else {
        hits.iter()
            .enumerate()
            .map(|(idx, hit)| {
                let title = if hit.title.is_empty() {
                    &hit.url
                } else {
                    &hit.title
                };
                let mut line = format!("{}. [{}]({})", idx + 1, fold(title), hit.url);
                if !hit.published.is_empty() {
                    line.push_str(&format!("（{}）", fold(&hit.published)));
                }
                line.push('\n');
                line.push_str(&fold(&hit.snippet));
                line
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(WebResult {
        detail,
        meta: meta.to_string(),
    })
}

fn fetch_tool(args: &Value, ctx: &WebCtx) -> Result<WebResult, String> {
    let url = check_url(args["url"].as_str().ok_or("缺 url")?)?;
    let format = match args["format"].as_str() {
        Some("text") => "text",
        Some("html") => "html",
        _ => "markdown",
    };
    let timeout = args["timeout"]
        .as_u64()
        .unwrap_or(DEFAULT_TIMEOUT)
        .clamp(1, MAX_TIMEOUT);
    let wait = Duration::from_secs(timeout);

    // 线上解析不返回原始 HTML
    let (page, via, note) = match &ctx.reader {
        Some(provider) if format != "html" => {
            match search::extract(provider, &url, format, timeout as u32) {
                Ok(page) => (page, provider.name.clone(), String::new()),
                Err(err) => match fetch_local(&url, format, wait) {
                    Ok(page) => (page, "本地直取".to_string(), err),
                    Err(local) => {
                        return Err(format!("解析服务 {err} 本地直取 {local}"));
                    }
                },
            }
        }
        _ => (
            fetch_local(&url, format, wait)?,
            "本地直取".to_string(),
            String::new(),
        ),
    };

    let chars = page.content.chars().count();
    let (body, truncated) = cut(&page.content, MAX_PAGE_CHARS);
    let title = if page.title.is_empty() {
        "无"
    } else {
        &page.title
    };
    let detail = format!(
        "URL: {}\n标题: {}\n类型: {} · {chars} 字{}{}{}\n\n{}",
        page.url,
        title,
        page.content_type,
        if truncated {
            format!(" 仅保留前 {MAX_PAGE_CHARS} 字")
        } else {
            String::new()
        },
        if via == "本地直取" {
            charset_hint(&page.charset)
        } else {
            String::new()
        },
        if note.is_empty() {
            String::new()
        } else {
            "\n提示: 解析服务不可用 已本地直取".to_string()
        },
        body
    );
    let meta = json!({
        "provider": via,
        "url": page.url,
        "title": page.title,
        "content_type": page.content_type,
        "chars": chars,
        "truncated": truncated,
        "format": format,
        "charset": page.charset,
        "note": note,
    });
    Ok(WebResult {
        detail,
        meta: meta.to_string(),
    })
}

// 只放行不带凭证的网页地址
fn check_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("地址需以 http:// 或 https:// 开头".to_string());
    };
    if scheme != "http" && scheme != "https" {
        return Err("仅支持 http 与 https 地址".to_string());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("地址缺少主机名".to_string());
    }
    if authority.contains('@') {
        return Err("地址不能带用户名或密码".to_string());
    }
    // 片段不会发往服务器
    Ok(url.split('#').next().unwrap_or(url).to_string())
}

fn fetch_local(url: &str, format: &str, timeout: Duration) -> Result<search::Page, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    let send = |agent: &str| {
        client
            .get(url)
            .header("User-Agent", agent)
            .header("Accept", accept_of(format))
            .send()
    };
    let mut resp = send(USER_AGENT).map_err(search::send_err)?;
    // Cloudflare 质询时换朴素标识再试一次
    let challenged = resp.status().as_u16() == 403
        && resp.headers().get("cf-mitigated").and_then(|v| v.to_str().ok())
            == Some("challenge");
    if challenged {
        resp = send("HyperonCode").map_err(search::send_err)?;
    }
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("目标页面返回 HTTP {status}"));
    }
    let declared = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let content_type = declared
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let final_url = resp.url().to_string();
    if !is_textual(&content_type) {
        return Err(format!("不支持的内容类型 {content_type}"));
    }
    if resp.content_length().is_some_and(|n| n > MAX_RESPONSE_BYTES) {
        return Err("页面超过 5MB 已放弃读取".to_string());
    }
    let mut bytes: Vec<u8> = Vec::new();
    resp.take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("页面超过 5MB 已放弃读取".to_string());
    }
    let raw = String::from_utf8_lossy(&bytes).to_string();
    // 类型缺失时按开头猜
    let is_html = content_type.contains("html")
        || (content_type.is_empty() && raw.trim_start().starts_with('<'));
    let (title, content) = if !is_html {
        (String::new(), raw)
    } else if format == "html" {
        (html::title(&raw), raw)
    } else if format == "text" {
        (html::title(&raw), html::to_text(&raw))
    } else {
        (html::title(&raw), html::to_markdown(&raw, &final_url))
    };
    Ok(search::Page {
        title,
        url: final_url,
        content,
        content_type: if is_html {
            "text/html".to_string()
        } else if content_type.is_empty() {
            "text/plain".to_string()
        } else {
            content_type
        },
        charset: charset_of(&declared),
    })
}

// 声明的字符集
fn charset_of(declared: &str) -> String {
    declared
        .split(';')
        .map(|part| part.trim().to_lowercase())
        .find_map(|part| {
            part.strip_prefix("charset=")
                .map(|value| value.trim_matches('"').to_string())
        })
        .unwrap_or_default()
}

// 非 UTF-8 页面本地会读成乱码
fn charset_hint(charset: &str) -> String {
    if charset.is_empty() || charset == "utf-8" || charset == "utf8" {
        return String::new();
    }
    format!("\n提示: 页面声明 {charset} 编码 内容可能乱码 可改用解析服务")
}

// 只接收能转成文本的类型
fn is_textual(mime: &str) -> bool {
    if mime.is_empty() {
        return true;
    }
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/xhtml+xml"
                | "application/javascript"
                | "application/x-javascript"
                | "application/yaml"
                | "application/x-yaml"
                | "application/rss+xml"
                | "application/atom+xml"
        )
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
}

fn accept_of(format: &str) -> &'static str {
    match format {
        "text" => "text/plain;q=1.0, text/markdown;q=0.9, text/html;q=0.8, */*;q=0.1",
        "html" => "text/html;q=1.0, application/xhtml+xml;q=0.9, */*;q=0.1",
        _ => "text/markdown;q=1.0, text/plain;q=0.9, text/html;q=0.8, */*;q=0.1",
    }
}

// 按字符截断
fn cut(text: &str, max: usize) -> (String, bool) {
    if text.chars().count() <= max {
        return (text.to_string(), false);
    }
    (text.chars().take(max).collect(), true)
}

// 换行与连续空白压成一个空格
fn fold(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
