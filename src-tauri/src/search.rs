use crate::store::SearchProvider;
use reqwest::blocking::{Client, Response};
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;

const TIMEOUT_SEARCH: Duration = Duration::from_secs(25);
const TIMEOUT_EXTRACT: Duration = Duration::from_secs(60);
const DAY_MS: i64 = 86_400_000;
// 摘要进入上下文的字符上限
const SNIPPET_CHARS: usize = 800;
// 错误正文只留开头一段
const ERROR_CHARS: usize = 300;

pub const LEVEL_ALL: &[&str] = &["fast", "standard", "advanced"];
pub const LEVEL_TWO: &[&str] = &["standard", "advanced"];
pub const LEVEL_NONE: &[&str] = &[];
pub const KINDS_BOTH: &[&str] = &["search", "extract"];
pub const KINDS_SEARCH: &[&str] = &["search"];
pub const KINDS_EXTRACT: &[&str] = &["extract"];

#[derive(Debug, Clone, Serialize)]
pub struct SearchPreset {
    pub id: &'static str,
    pub name: &'static str,
    // 同一协议的能力与端点只记在这一张表里
    pub protocol: &'static str,
    pub base_url: &'static str,
    pub kinds: &'static [&'static str],
    pub levels: &'static [&'static str],
    // 空的 Key 也能调用
    pub key_optional: bool,
    pub key_url: &'static str,
}

pub const SEARCH_PRESETS: &[SearchPreset] = &[
    SearchPreset {
        id: "tavily",
        name: "Tavily",
        protocol: "tavily",
        base_url: "https://api.tavily.com",
        kinds: KINDS_BOTH,
        levels: LEVEL_ALL,
        key_optional: false,
        key_url: "https://app.tavily.com",
    },
    SearchPreset {
        id: "exa",
        name: "Exa",
        protocol: "exa",
        base_url: "https://api.exa.ai",
        kinds: KINDS_BOTH,
        levels: LEVEL_ALL,
        key_optional: false,
        key_url: "https://dashboard.exa.ai",
    },
    SearchPreset {
        id: "firecrawl",
        name: "Firecrawl",
        protocol: "firecrawl",
        base_url: "https://api.firecrawl.dev/v2",
        kinds: KINDS_BOTH,
        levels: LEVEL_NONE,
        key_optional: false,
        key_url: "https://www.firecrawl.dev",
    },
    SearchPreset {
        id: "jina-reader",
        name: "Jina 阅读器",
        protocol: "jina-reader",
        base_url: "https://r.jina.ai",
        kinds: KINDS_EXTRACT,
        levels: LEVEL_NONE,
        key_optional: true,
        key_url: "https://jina.ai",
    },
    SearchPreset {
        id: "jina-search",
        name: "Jina 搜索",
        protocol: "jina-search",
        base_url: "https://s.jina.ai",
        kinds: KINDS_SEARCH,
        levels: LEVEL_NONE,
        key_optional: false,
        key_url: "https://jina.ai",
    },
    SearchPreset {
        id: "brave",
        name: "Brave Search",
        protocol: "brave",
        base_url: "https://api.search.brave.com/res/v1",
        kinds: KINDS_SEARCH,
        levels: LEVEL_NONE,
        key_optional: false,
        key_url: "https://api-dashboard.search.brave.com",
    },
    SearchPreset {
        id: "serper",
        name: "Serper",
        protocol: "serper",
        base_url: "https://google.serper.dev",
        kinds: KINDS_SEARCH,
        levels: LEVEL_NONE,
        key_optional: false,
        key_url: "https://serper.dev",
    },
    SearchPreset {
        id: "zhipu",
        name: "智谱 Web Search",
        protocol: "zhipu",
        base_url: "https://open.bigmodel.cn/api/paas/v4",
        kinds: KINDS_SEARCH,
        levels: LEVEL_TWO,
        key_optional: false,
        key_url: "https://open.bigmodel.cn",
    },
    SearchPreset {
        id: "bocha",
        name: "博查",
        protocol: "bocha",
        base_url: "https://api.bochaai.com/v1",
        kinds: KINDS_SEARCH,
        levels: LEVEL_NONE,
        key_optional: false,
        key_url: "https://open.bochaai.com",
    },
    SearchPreset {
        id: "searxng",
        name: "SearXNG",
        protocol: "searxng",
        base_url: "",
        kinds: KINDS_SEARCH,
        levels: LEVEL_NONE,
        key_optional: true,
        key_url: "https://docs.searxng.org",
    },
    SearchPreset {
        id: "custom",
        name: "自定义",
        protocol: "",
        base_url: "",
        kinds: &[],
        levels: LEVEL_NONE,
        key_optional: true,
        key_url: "",
    },
];

// 按协议查表
pub fn spec(protocol: &str) -> Option<&'static SearchPreset> {
    SEARCH_PRESETS.iter().find(|p| p.protocol == protocol)
}

// 协议是否具备某项能力
pub fn supports(protocol: &str, kind: &str) -> bool {
    spec(protocol)
        .map(|s| s.kinds.iter().any(|k| *k == kind))
        .unwrap_or(false)
}

// 各家结果归一后的搜索命中
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub published: String,
}

// 一页内容
#[derive(Debug, Clone)]
pub struct Page {
    pub title: String,
    pub url: String,
    pub content: String,
    pub content_type: String,
    // 页面声明的字符集
    pub charset: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recency {
    Day,
    Week,
    Month,
    Year,
}

impl Recency {
    // 天数就近落到各家都支持的四档
    pub fn from_days(days: u64) -> Option<Self> {
        match days {
            0..=1 => Some(Self::Day),
            2..=7 => Some(Self::Week),
            8..=31 => Some(Self::Month),
            32..=366 => Some(Self::Year),
            _ => None,
        }
    }

    fn span(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    fn brave(self) -> &'static str {
        match self {
            Self::Day => "pd",
            Self::Week => "pw",
            Self::Month => "pm",
            Self::Year => "py",
        }
    }

    // 谷歌系的时间过滤写法
    fn tbs(self) -> &'static str {
        match self {
            Self::Day => "qdr:d",
            Self::Week => "qdr:w",
            Self::Month => "qdr:m",
            Self::Year => "qdr:y",
        }
    }

    fn fresh(self) -> &'static str {
        match self {
            Self::Day => "oneDay",
            Self::Week => "oneWeek",
            Self::Month => "oneMonth",
            Self::Year => "oneYear",
        }
    }

    fn days(self) -> i64 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
            Self::Year => 365,
        }
    }
}

pub fn search(
    p: &SearchProvider,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let base = base_of(p)?;
    match p.protocol.as_str() {
        "tavily" => search_tavily(&base, &p.api_key, &p.level, query, count, recency),
        "exa" => search_exa(&base, &p.api_key, &p.level, query, count, recency),
        "firecrawl" => search_firecrawl(&base, &p.api_key, query, count, recency),
        "jina-search" => search_jina(&base, &p.api_key, query, count),
        "brave" => search_brave(&base, &p.api_key, query, count, recency),
        "serper" => search_serper(&base, &p.api_key, query, count, recency),
        "zhipu" => search_zhipu(&base, &p.api_key, &p.level, query, count, recency),
        "bocha" => search_bocha(&base, &p.api_key, query, count, recency),
        "searxng" => search_searxng(&base, &p.api_key, query, count, recency),
        other => Err(format!("未知搜索协议 {other}")),
    }
}

fn search_tavily(
    base: &str,
    key: &str,
    level: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut body = json!({
        "query": query,
        "max_results": count,
        "search_depth": pick(level, "advanced", "fast", "basic"),
        "include_published_date": true,
    });
    if let Some(r) = recency {
        body["time_range"] = json!(r.span());
    }
    let value = post_json(
        &format!("{base}/search"),
        bearer(key)?,
        &body,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["results"])
        .iter()
        .filter_map(|item| hit(item, "title", "url", "content", "published_date"))
        .collect())
}

fn search_exa(
    base: &str,
    key: &str,
    level: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut body = json!({
        "query": query,
        "type": pick(level, "deep-lite", "lite", "auto"),
        "numResults": count,
        "contents": { "highlights": true },
    });
    if let Some(r) = recency {
        body["startPublishedDate"] = json!(since_iso(r.days()));
    }
    let value = post_json(
        &format!("{base}/search"),
        header("x-api-key", key)?,
        &body,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["results"])
        .iter()
        .filter_map(|item| {
            let mut found = hit(item, "title", "url", "", "publishedDate")?;
            // 高亮片段优先
            let marks: Vec<&str> = items(&item["highlights"])
                .iter()
                .filter_map(Value::as_str)
                .collect();
            found.snippet = if marks.is_empty() {
                head(&text(item, "text"), SNIPPET_CHARS)
            } else {
                marks.join("\n…\n")
            };
            Some(found)
        })
        .collect())
}

fn search_firecrawl(
    base: &str,
    key: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut body = json!({ "query": query, "limit": count });
    if let Some(r) = recency {
        body["tbs"] = json!(r.tbs());
    }
    let value = post_json(
        &format!("{base}/search"),
        bearer(key)?,
        &body,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["data"]["web"])
        .iter()
        .filter_map(|item| hit(item, "title", "url", "description", ""))
        .collect())
}

fn search_jina(base: &str, key: &str, query: &str, count: u8) -> Result<Vec<Hit>, String> {
    let mut headers = header("Accept", "application/json")?;
    // 只要结果列表
    headers = with_header(headers, "X-Respond-With", "no-content")?;
    if !key.is_empty() {
        headers = with_header(headers, "Authorization", &format!("Bearer {key}"))?;
    }
    let params = [("num", count.to_string())];
    let value = get_json(
        &format!("{base}/{}", encode_path(query)),
        headers,
        &params,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["data"])
        .iter()
        .filter_map(|item| hit(item, "title", "url", "description", ""))
        .collect())
}

fn search_brave(
    base: &str,
    key: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut params: Vec<(&str, String)> = vec![
        ("q", query.to_string()),
        ("count", count.to_string()),
        // 摘要里不夹加粗标签
        ("text_decorations", "false".to_string()),
    ];
    if let Some(r) = recency {
        params.push(("freshness", r.brave().to_string()));
    }
    let value = get_json(
        &format!("{base}/web/search"),
        header("X-Subscription-Token", key)?,
        &params,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["web"]["results"])
        .iter()
        .filter_map(|item| hit(item, "title", "url", "description", "page_age"))
        .collect())
}

fn search_serper(
    base: &str,
    key: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut body = json!({ "q": query, "num": count });
    if let Some(r) = recency {
        body["tbs"] = json!(r.tbs());
    }
    let value = post_json(
        &format!("{base}/search"),
        header("X-API-KEY", key)?,
        &body,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["organic"])
        .iter()
        .filter_map(|item| hit(item, "title", "link", "snippet", "date"))
        .collect())
}

fn search_zhipu(
    base: &str,
    key: &str,
    level: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    // 接口建议检索词不超过 70 字
    let brief: String = query.chars().take(70).collect();
    let mut body = json!({
        "search_engine": pick(level, "search_pro", "search_std", "search_std"),
        "search_query": brief,
        "search_intent": false,
        "count": count,
    });
    if let Some(r) = recency {
        body["search_recency_filter"] = json!(r.fresh());
    }
    let value = post_json(
        &format!("{base}/web_search"),
        bearer(key)?,
        &body,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["search_result"])
        .iter()
        .filter_map(|item| hit(item, "title", "link", "content", "publish_date"))
        .collect())
}

fn search_bocha(
    base: &str,
    key: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut body = json!({ "query": query, "summary": true, "count": count });
    if let Some(r) = recency {
        body["freshness"] = json!(r.fresh());
    }
    let value = post_json(
        &format!("{base}/web-search"),
        bearer(key)?,
        &body,
        TIMEOUT_SEARCH,
    )?;
    Ok(items(&value["data"]["webPages"]["value"])
        .iter()
        .filter_map(|item| {
            // 长摘要优先
            let brief = if text(item, "summary").is_empty() {
                "snippet"
            } else {
                "summary"
            };
            hit(item, "name", "url", brief, "datePublished")
        })
        .collect())
}

fn search_searxng(
    base: &str,
    key: &str,
    query: &str,
    count: u8,
    recency: Option<Recency>,
) -> Result<Vec<Hit>, String> {
    let mut params: Vec<(&str, String)> = vec![
        ("q", query.to_string()),
        ("format", "json".to_string()),
        ("safesearch", "1".to_string()),
        ("language", "zh-CN".to_string()),
    ];
    if let Some(r) = recency {
        params.push(("time_range", r.span().to_string()));
    }
    let headers = if key.is_empty() {
        HeaderMap::new()
    } else {
        bearer(key)?
    };
    let found = get_json(
        &format!("{base}/search"),
        headers,
        &params,
        TIMEOUT_SEARCH,
    )
    .map_err(|e| {
        if e.contains("403") {
            format!("{e} 实例需开启 JSON 输出")
        } else {
            e
        }
    })?;
    // 条数由实例决定
    Ok(items(&found["results"])
        .iter()
        .filter_map(|item| hit(item, "title", "url", "content", "publishedDate"))
        .take(count as usize)
        .collect())
}

pub fn extract(
    p: &SearchProvider,
    url: &str,
    format: &str,
    timeout: u32,
) -> Result<Page, String> {
    let base = base_of(p)?;
    match p.protocol.as_str() {
        "jina-reader" => extract_jina(&base, &p.api_key, url, format, timeout),
        "tavily" => extract_tavily(&base, &p.api_key, &p.level, url, format, timeout),
        "exa" => extract_exa(&base, &p.api_key, url),
        "firecrawl" => extract_firecrawl(&base, &p.api_key, url, timeout),
        _ => Err(format!(
            "{} 不支持网页解析",
            protocol_name(&p.protocol)
        )),
    }
}

fn extract_jina(
    base: &str,
    key: &str,
    url: &str,
    format: &str,
    timeout: u32,
) -> Result<Page, String> {
    let mut headers = header("Accept", "application/json")?;
    headers = with_header(headers, "X-Return-Format", format)?;
    headers = with_header(headers, "X-Timeout", &timeout.to_string())?;
    if !key.is_empty() {
        headers = with_header(headers, "Authorization", &format!("Bearer {key}"))?;
    }
    let resp = client(Duration::from_secs(timeout as u64 + 5))?
        .get(format!("{base}/{url}"))
        .headers(headers)
        .send()
        .map_err(send_err)?;
    let status = resp.status();
    let body = resp.text().map_err(|e| e.to_string())?;
    let Ok(value) = serde_json::from_str::<Value>(&body) else {
        return Err(fail(status, &body));
    };
    if !status.is_success() || value["code"].as_u64() != Some(200) {
        return Err(jina_err(&value, status));
    }
    // 内容有时直接是一段文字
    let data = &value["data"];
    let content = match data {
        Value::String(s) => s.clone(),
        _ => data["content"].as_str().unwrap_or("").to_string(),
    };
    let kind = match format {
        "text" => "text/plain",
        "html" => "text/html",
        _ => "text/markdown",
    };
    Ok(Page {
        title: text_at(&data["title"]),
        url: text_at(&data["url"]),
        content: content.trim().to_string(),
        content_type: kind.to_string(),
        charset: String::new(),
    })
}

fn extract_tavily(
    base: &str,
    key: &str,
    level: &str,
    url: &str,
    format: &str,
    timeout: u32,
) -> Result<Page, String> {
    let depth = if level == "advanced" {
        "advanced"
    } else {
        "basic"
    };
    let kind = if format == "text" {
        "text"
    } else {
        "markdown"
    };
    let body = json!({
        "urls": [url],
        "extract_depth": depth,
        "format": kind,
        "timeout": timeout.min(60),
    });
    let value = post_json(
        &format!("{base}/extract"),
        bearer(key)?,
        &body,
        TIMEOUT_EXTRACT,
    )?;
    // 整批失败时也是 200
    if let Some(err) = items(&value["failed_results"]).first() {
        return Err(text(err, "error"));
    }
    let Some(page) = items(&value["results"]).first() else {
        return Err("没有解析出内容".to_string());
    };
    Ok(Page {
        title: text(page, "title"),
        url: text(page, "url"),
        content: text(page, "raw_content"),
        content_type: if format == "text" {
            "text/plain".to_string()
        } else {
            "text/markdown".to_string()
        },
        charset: String::new(),
    })
}

fn extract_exa(base: &str, key: &str, url: &str) -> Result<Page, String> {
    let body = json!({ "urls": [url], "text": { "maxCharacters": 200_000 } });
    let value = post_json(
        &format!("{base}/contents"),
        header("x-api-key", key)?,
        &body,
        TIMEOUT_EXTRACT,
    )?;
    if let Some(err) = items(&value["statuses"])
        .iter()
        .find(|s| s["status"] == "error")
    {
        let tag = err
            .pointer("/error/tag")
            .and_then(Value::as_str)
            .unwrap_or("目标页面读取失败");
        return Err(head(tag, ERROR_CHARS));
    }
    let Some(page) = items(&value["results"]).first() else {
        return Err("没有解析出内容".to_string());
    };
    Ok(Page {
        title: text(page, "title"),
        url: text(page, "url"),
        content: text(page, "text"),
        content_type: "text/markdown".to_string(),
        charset: String::new(),
    })
}

fn extract_firecrawl(
    base: &str,
    key: &str,
    url: &str,
    timeout: u32,
) -> Result<Page, String> {
    let wait = timeout.min(45);
    let body = json!({ "url": url, "formats": ["markdown"], "timeout": wait * 1000 });
    let value = post_json(
        &format!("{base}/scrape"),
        bearer(key)?,
        &body,
        Duration::from_secs(wait as u64 + 15),
    )?;
    if value["success"].as_bool() == Some(false) {
        return Err(text(&value, "error"));
    }
    let data = &value["data"];
    let code = data["metadata"]["statusCode"].as_u64().unwrap_or(200);
    if code >= 400 {
        return Err(format!("目标页面返回 HTTP {code}"));
    }
    Ok(Page {
        title: text(&data["metadata"], "title"),
        url: text(&data["metadata"], "url"),
        content: text(data, "markdown"),
        content_type: "text/markdown".to_string(),
        charset: String::new(),
    })
}

fn base_of(p: &SearchProvider) -> Result<String, String> {
    let custom = p.base_url.trim().trim_end_matches('/');
    if !custom.is_empty() {
        return Ok(custom.to_string());
    }
    let base = spec(&p.protocol).map(|s| s.base_url).unwrap_or("");
    if base.is_empty() {
        return Err("请填写接口地址".to_string());
    }
    Ok(base.to_string())
}

fn protocol_name(protocol: &str) -> &'static str {
    spec(protocol).map(|s| s.name).unwrap_or("该协议")
}

// 档位到各家参数的映射
fn pick(
    level: &str,
    advanced: &'static str,
    fast: &'static str,
    standard: &'static str,
) -> &'static str {
    match level {
        "advanced" => advanced,
        "fast" => fast,
        _ => standard,
    }
}

fn client(timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

fn header(name: &'static str, value: &str) -> Result<HeaderMap, String> {
    with_header(HeaderMap::new(), name, value)
}

fn with_header(
    mut map: HeaderMap,
    name: &'static str,
    value: &str,
) -> Result<HeaderMap, String> {
    let value = HeaderValue::from_str(value).map_err(|_| "Key 或地址含非法字符".to_string())?;
    map.insert(name, value);
    Ok(map)
}

fn bearer(key: &str) -> Result<HeaderMap, String> {
    header("Authorization", &format!("Bearer {key}"))
}

fn post_json(
    url: &str,
    headers: HeaderMap,
    body: &Value,
    timeout: Duration,
) -> Result<Value, String> {
    let resp = client(timeout)?
        .post(url)
        .headers(headers)
        .json(body)
        .send()
        .map_err(send_err)?;
    json_of(resp)
}

fn get_json(
    url: &str,
    headers: HeaderMap,
    query: &[(&str, String)],
    timeout: Duration,
) -> Result<Value, String> {
    let resp = client(timeout)?
        .get(url)
        .headers(headers)
        .query(query)
        .send()
        .map_err(send_err)?;
    json_of(resp)
}

fn json_of(resp: Response) -> Result<Value, String> {
    let status = resp.status();
    let body = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(fail(status, &body));
    }
    serde_json::from_str(&body)
        .map_err(|_| format!("响应不是 JSON {}", head(&body, ERROR_CHARS)))
}

// 常见状态码换成可操作的提示
fn fail(status: reqwest::StatusCode, body: &str) -> String {
    let brief = head(&error_text(body), ERROR_CHARS);
    match status.as_u16() {
        401 | 403 => format!("认证失败（HTTP {status}），请检查 Key 与额度：{brief}"),
        402 | 432 | 433 => format!("额度已用尽（HTTP {status}）：{brief}"),
        429 => format!("请求过于频繁（HTTP 429），请稍后再试：{brief}"),
        408 | 504 => format!("服务端超时（HTTP {status}）"),
        _ => format!("HTTP {status}：{brief}"),
    }
}

fn jina_err(value: &Value, status: reqwest::StatusCode) -> String {
    let name = value["name"].as_str().unwrap_or("");
    let message = value["message"].as_str().unwrap_or("");
    let brief = format!("{name} {message}").trim().to_string();
    if brief.is_empty() {
        format!("解析失败（HTTP {status}）")
    } else {
        format!("解析失败：{brief}")
    }
}

// 错误体里挑出人能看懂的那一句
fn error_text(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return body.trim().to_string();
    };
    for pointer in ["/detail/error", "/error", "/message", "/msg"] {
        if let Some(found) = value.pointer(pointer).and_then(Value::as_str) {
            if !found.trim().is_empty() {
                return found.trim().to_string();
            }
        }
    }
    body.trim().to_string()
}

pub fn send_err(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "请求超时".to_string()
    } else {
        format!("请求失败: {e}")
    }
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}

fn text(value: &Value, key: &str) -> String {
    text_at(&value[key])
}

fn text_at(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_string()
}

fn hit(item: &Value, title: &str, url: &str, snippet: &str, date: &str) -> Option<Hit> {
    let url = text(item, url);
    if url.is_empty() {
        return None;
    }
    Some(Hit {
        title: text(item, title),
        url,
        snippet: head(&text(item, snippet), SNIPPET_CHARS),
        published: text(item, date),
    })
}

// 按字符截断
fn head(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().skip(max).next().is_some() {
        out.push('…');
    }
    out
}

// 查询词转义进路径段
fn encode_path(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn since_iso(days: i64) -> String {
    let today = crate::store::now_ms() / DAY_MS;
    let (y, m, d) = civil_from_days((today - days).max(0));
    format!("{y:04}-{m:02}-{d:02}T00:00:00.000Z")
}

// 天数换算成公历日期
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
