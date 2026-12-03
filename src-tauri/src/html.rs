// 整段跳过的标签
const RAW: &[&str] = &[
    "script", "style", "noscript", "iframe", "object", "svg", "math", "template", "xmp",
];
// 块级标签
const BLOCK: &[&str] = &[
    "address", "article", "aside", "blockquote", "center", "dd", "details", "dialog", "div",
    "dl", "dt", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4",
    "h5", "h6", "header", "main", "nav", "p", "section", "summary", "table", "ul", "ol",
];
// 不需要结束标签的空元素
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
    "source", "track", "wbr",
];
// 输出的字节上限
const LIMIT_BYTES: usize = 300_000;

const ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", " "),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("hellip", "…"),
    ("mdash", "—"),
    ("ndash", "–"),
    ("lsquo", "'"),
    ("rsquo", "'"),
    ("ldquo", "\u{201c}"),
    ("rdquo", "\u{201d}"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("times", "×"),
    ("divide", "÷"),
    ("middot", "·"),
    ("bull", "•"),
    ("deg", "°"),
    ("micro", "µ"),
    ("para", "¶"),
    ("sect", "§"),
    ("plusmn", "±"),
    ("frac12", "½"),
    ("frac14", "¼"),
    ("frac34", "¾"),
    ("euro", "€"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("dagger", "†"),
    ("Dagger", "‡"),
    ("permil", "‰"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("minus", "−"),
    ("lowast", "∗"),
    ("infin", "∞"),
    ("ne", "≠"),
    ("le", "≤"),
    ("ge", "≥"),
    ("szlig", "ß"),
    ("agrave", "à"),
    ("aacute", "á"),
    ("ccedil", "ç"),
    ("eacute", "é"),
    ("egrave", "è"),
    ("uuml", "ü"),
    ("ouml", "ö"),
    ("auml", "ä"),
    ("ntilde", "ñ"),
];

// 页面标题
pub fn title(html: &str) -> String {
    let Some(at) = find_ci(html.as_bytes(), b"<title") else {
        return String::new();
    };
    let rest = &html[at..];
    let Some((_, _, end)) = attributes(rest, 6) else {
        return String::new();
    };
    let (stop, _) = raw_span(&rest[end..], "title");
    fold(&decode(&rest[end..end + stop]))
}

// 去掉标签只留文字
pub fn to_text(html: &str) -> String {
    let mut conv = Conv::new(Mode::Text, "");
    conv.run(html);
    conv.finish()
}

// 转成 Markdown
// 相对链接按页面地址补全
pub fn to_markdown(html: &str, base_url: &str) -> String {
    let mut conv = Conv::new(Mode::Markdown, base_url);
    conv.run(html);
    conv.finish()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Text,
    Markdown,
}

struct List {
    ordered: bool,
    next: u32,
    // 列表项标记所在列
    indent: usize,
}

struct Table {
    rows: Vec<Vec<String>>,
    // 有合并单元格时退化为逐行拼接
    plain: bool,
}

struct Frame {
    name: String,
    // 这一支不出字
    quiet: bool,
    // 列表项内容起始列
    col: usize,
}

// 链接绝对化用的骨架
struct Base {
    scheme: String,
    authority: String,
    path: String,
}

impl Base {
    fn parse(url: &str) -> Self {
        let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        Self {
            scheme: scheme.to_string(),
            authority: authority.to_string(),
            path: path.split(['?', '#']).next().unwrap_or("/").to_string(),
        }
    }

    // 相对地址补全
    // 非网页地址不补
    fn resolve(&self, href: &str) -> Option<String> {
        let href = href.trim();
        if href.is_empty() || href.starts_with('#') {
            return None;
        }
        let head = href.split(['/', '?', '#']).next().unwrap_or("");
        let lower = head.to_lowercase();
        if head.contains(':') && lower != "http:" && lower != "https:" {
            return None;
        }
        if href.starts_with("//") {
            return Some(format!("{}:{href}", self.scheme));
        }
        if lower == "http:" || lower == "https:" {
            return Some(href.to_string());
        }
        if self.authority.is_empty() {
            return None;
        }
        let path = href.split('#').next().unwrap_or(href);
        if let Some(tail) = path.strip_prefix('?') {
            return Some(format!(
                "{}://{}{}?{}",
                self.scheme, self.authority, self.path, tail
            ));
        }
        Some(format!(
            "{}://{}/{}",
            self.scheme,
            self.authority,
            normalize(path)
        ))
    }
}

struct Conv {
    out: String,
    base: Base,
    mode: Mode,
    // 待落地的间隔
    pending: u8,
    stack: Vec<Frame>,
    pre: usize,
    // 语言与正文
    pre_buf: Option<(String, String)>,
    quote: usize,
    lists: Vec<List>,
    table: Option<Table>,
    cell: Option<String>,
    row: Vec<String>,
    code: Option<String>,
    // 地址与文字
    link: Option<(String, String)>,
    // 行内标记落笔处
    marks: Vec<usize>,
}

impl Conv {
    fn new(mode: Mode, base_url: &str) -> Self {
        Self {
            out: String::new(),
            base: Base::parse(base_url),
            mode,
            pending: 0,
            stack: Vec::new(),
            pre: 0,
            pre_buf: None,
            quote: 0,
            lists: Vec::new(),
            table: None,
            cell: None,
            row: Vec::new(),
            code: None,
            link: None,
            marks: Vec::new(),
        }
    }

    fn run(&mut self, html: &str) {
        let bytes = html.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if self.out.len() >= LIMIT_BYTES {
                break;
            }
            if bytes[i] != b'<' {
                let start = i;
                while i < bytes.len() && bytes[i] != b'<' {
                    i += 1;
                }
                self.text(&html[start..i]);
                continue;
            }
            let rest = &html[i..];
            if rest.starts_with("<!--") {
                i += match rest[4..].find("-->") {
                    Some(at) => at + 7,
                    None => rest.len(),
                };
                continue;
            }
            if rest.starts_with("<!") || rest.starts_with("<?") {
                i += rest.find('>').map_or(rest.len(), |at| at + 1);
                continue;
            }
            let closing = rest.starts_with("</");
            let Some((name, name_end)) = tag_name(rest, if closing { 2 } else { 1 }) else {
                self.text("<");
                i += 1;
                continue;
            };
            let Some((attrs, self_closing, end)) = attributes(rest, name_end) else {
                break;
            };
            i += end;
            if closing {
                self.close(&name);
                continue;
            }
            if has(RAW, &name) || name == "title" {
                i += raw_span(&html[i..], &name).1;
                continue;
            }
            self.open(&name, &attrs, self_closing);
        }
    }

    fn quiet(&self) -> bool {
        self.stack.last().map(|f| f.quiet).unwrap_or(false)
    }

    fn open(&mut self, name: &str, attrs: &[(String, String)], self_closing: bool) {
        let quiet = self.quiet() || name == "head" || is_hidden(attrs);
        if has(VOID, name) {
            if quiet {
                return;
            }
            match name {
                "br" => self.line_break(),
                "hr" => self.rule(),
                "img" => self.image(attrs),
                _ => {}
            }
            return;
        }
        let col = if quiet { 0 } else { self.enter(name, attrs) };
        // 自闭合的行内容器不留帧
        if self_closing && !has(BLOCK, name) {
            if !quiet {
                self.leave(name);
            }
            return;
        }
        self.stack.push(Frame {
            name: name.to_string(),
            quiet,
            col,
        });
    }

    fn enter(&mut self, name: &str, attrs: &[(String, String)]) -> usize {
        match name {
            "pre" => {
                self.block();
                if self.pre == 0 {
                    self.pre_buf = Some((String::new(), String::new()));
                }
                self.pre += 1;
            }
            "code" => {
                if self.pre > 0 {
                    if let Some((lang, _)) = &mut self.pre_buf {
                        *lang = lang_of(attrs);
                    }
                } else if self.cell.is_none() {
                    self.code = Some(String::new());
                }
            }
            "a" => {
                if self.pre == 0 && self.cell.is_none() {
                    self.link = Some((attr(attrs, "href"), String::new()));
                }
            }
            "ul" | "ol" => {
                self.block();
                self.lists.push(List {
                    ordered: name == "ol",
                    next: attr(attrs, "start").parse().unwrap_or(1),
                    indent: self.item_col(),
                });
            }
            "li" => return self.item(),
            "blockquote" => {
                self.block();
                self.quote += 1;
            }
            "table" => {
                self.block();
                self.table = Some(Table {
                    rows: Vec::new(),
                    plain: false,
                });
            }
            "tr" => {
                self.close_within("tr", &["table"]);
                self.row = Vec::new();
            }
            "th" | "td" => {
                self.close_within("td", &["tr", "table"]);
                self.close_within("th", &["tr", "table"]);
                if let Some(table) = self.table.as_mut() {
                    let merged = !attr(attrs, "colspan").is_empty()
                        || !attr(attrs, "rowspan").is_empty();
                    table.plain = table.plain || merged;
                    self.cell = Some(String::new());
                } else {
                    self.space();
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.block();
                if self.mode == Mode::Markdown {
                    let level = name.chars().nth(1).and_then(|c| c.to_digit(10)).unwrap_or(1);
                    self.gap();
                    self.out.push_str(&"#".repeat(level as usize));
                    self.out.push(' ');
                }
            }
            "b" | "strong" => self.mark("**"),
            "i" | "em" => self.mark("*"),
            "s" | "strike" | "del" => self.mark("~~"),
            _ if has(BLOCK, name) => self.block(),
            _ => {}
        }
        0
    }

    // 返回列表项内容起始列
    fn item(&mut self) -> usize {
        self.close_within("li", &["ul", "ol"]);
        let Some(list) = self.lists.last_mut() else {
            return 0;
        };
        let marker = if list.ordered {
            let marker = format!("{}. ", list.next);
            list.next += 1;
            marker
        } else {
            "- ".to_string()
        };
        let indent = list.indent;
        self.newline();
        self.gap();
        self.out.push_str(&" ".repeat(indent));
        self.out.push_str(&marker);
        indent + marker.len()
    }

    // 同层未闭合的标签
    fn open_within(&self, name: &str, fence: &[&str]) -> Option<usize> {
        for (at, frame) in self.stack.iter().enumerate().rev() {
            if frame.name == name {
                return Some(at);
            }
            if has(fence, &frame.name) {
                break;
            }
        }
        None
    }

    fn close_within(&mut self, name: &str, fence: &[&str]) {
        if let Some(at) = self.open_within(name, fence) {
            self.close_at(at);
        }
    }

    // 弹到最近的同名标签
    // 途中未闭合的一并弹出
    fn close(&mut self, name: &str) {
        if let Some(at) = self.stack.iter().rposition(|f| f.name == name) {
            self.close_at(at);
        }
    }

    fn close_at(&mut self, at: usize) {
        while self.stack.len() > at {
            let frame = self.stack.pop().unwrap();
            if !frame.quiet {
                self.leave(&frame.name);
            }
        }
    }

    fn leave(&mut self, name: &str) {
        match name {
            "pre" => {
                self.pre -= 1;
                if self.pre == 0 {
                    self.flush_pre();
                    self.block();
                }
            }
            "code" => self.flush_code(),
            "a" => self.flush_link(),
            "ul" | "ol" => {
                self.lists.pop();
                self.block();
            }
            "li" => self.newline(),
            "blockquote" => {
                self.quote -= 1;
                self.block();
            }
            "table" => {
                self.flush_table();
                self.block();
            }
            "tr" => self.finish_row(),
            "th" | "td" => self.finish_cell(),
            "b" | "strong" => self.unmark("**"),
            "i" | "em" => self.unmark("*"),
            "s" | "strike" | "del" => self.unmark("~~"),
            _ if has(BLOCK, name) => self.block(),
            _ => {}
        }
    }

    fn text(&mut self, raw: &str) {
        if raw.is_empty() || self.quiet() {
            return;
        }
        let decoded = decode(raw);
        if let Some(cell) = &mut self.cell {
            cell.push_str(&decoded);
            return;
        }
        if self.pre > 0 {
            if let Some((_, buf)) = &mut self.pre_buf {
                buf.push_str(&decoded);
            }
            return;
        }
        if let Some(code) = &mut self.code {
            code.push_str(&decoded);
            return;
        }
        if let Some((_, buf)) = &mut self.link {
            buf.push_str(&decoded);
            return;
        }
        for (idx, part) in decoded.split([' ', '\t', '\n', '\r', '\u{c}']).enumerate() {
            if idx > 0 {
                self.space();
            }
            if !part.is_empty() {
                self.inline(part);
            }
        }
    }

    // 转义后写出一段文字
    fn inline(&mut self, part: &str) {
        self.gap();
        if self.mode == Mode::Text {
            self.out.push_str(part);
            return;
        }
        let start = self.at_start();
        let mut chars = part.chars().peekable();
        let mut first = true;
        while let Some(ch) = chars.next() {
            let mut lead = false;
            if first && start {
                lead = matches!(ch, '#' | '-' | '+' | '=');
                if ch.is_ascii_digit() {
                    let mut look = chars.clone();
                    while look.peek().is_some_and(char::is_ascii_digit) {
                        look.next();
                    }
                    lead = look.peek() == Some(&'.');
                }
            }
            if lead || matches!(ch, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~') {
                self.out.push('\\');
            }
            self.out.push(ch);
            first = false;
        }
    }

    // 光标是否停在行首
    fn at_start(&self) -> bool {
        self.out.is_empty() || self.out.ends_with('\n') || self.out.ends_with("> ")
    }

    fn gap(&mut self) {
        if self.pending == 0 {
            if self.out.is_empty() && self.quote > 0 {
                self.out.push_str(&"> ".repeat(self.quote));
            }
            return;
        }
        if self.pending == 1 {
            self.out.push(' ');
            self.pending = 0;
            return;
        }
        for _ in 1..self.pending {
            self.out.push('\n');
        }
        self.pending = 0;
        if self.quote > 0 {
            self.out.push_str(&"> ".repeat(self.quote));
        }
    }

    fn space(&mut self) {
        if self.pending < 1 {
            self.pending = 1;
        }
    }

    fn newline(&mut self) {
        if self.pending < 2 {
            self.pending = 2;
        }
    }

    // 块边界
    fn block(&mut self) {
        if self.cell.is_some() {
            self.space();
            return;
        }
        self.flush_code();
        self.flush_link();
        self.pending = 3;
    }

    fn line_break(&mut self) {
        if let Some(cell) = &mut self.cell {
            cell.push(' ');
        } else if self.pre > 0 {
            if let Some((_, buf)) = &mut self.pre_buf {
                buf.push('\n');
            }
        } else if let Some((_, buf)) = &mut self.link {
            buf.push(' ');
        } else {
            self.newline();
        }
    }

    fn rule(&mut self) {
        self.block();
        if self.mode == Mode::Markdown {
            self.gap();
            self.out.push_str("---");
            self.block();
        }
    }

    fn image(&mut self, attrs: &[(String, String)]) {
        if self.mode == Mode::Text {
            return;
        }
        let alt = fold(&attr(attrs, "alt"))
            .replace('[', "\\[")
            .replace(']', "\\]");
        let Some(src) = self.base.resolve(&attr(attrs, "src")) else {
            return;
        };
        let piece = format!("![{alt}]({})", escape_url(&src));
        if let Some((_, buf)) = &mut self.link {
            buf.push_str(&piece);
        } else {
            self.gap();
            self.out.push_str(&piece);
        }
    }

    // 光标在链接缓冲或正文里的位置
    fn cursor(&self) -> usize {
        match &self.link {
            Some((_, buf)) => buf.len(),
            None => self.out.len(),
        }
    }

    fn mark(&mut self, mark: &str) {
        if self.mode == Mode::Text
            || self.pre > 0
            || self.cell.is_some()
            || self.code.is_some()
        {
            return;
        }
        self.marks.push(self.cursor());
        self.emit(mark);
    }

    // 标记之间没有内容就撤回
    fn unmark(&mut self, mark: &str) {
        if self.mode == Mode::Text
            || self.pre > 0
            || self.cell.is_some()
            || self.code.is_some()
        {
            return;
        }
        if let Some(at) = self.marks.pop() {
            if self.cursor() == at + mark.len() {
                if let Some((_, buf)) = &mut self.link {
                    buf.truncate(at);
                } else {
                    self.out.truncate(at);
                }
                return;
            }
        }
        self.emit(mark);
    }

    // 链接在收集文字时并入链接
    fn emit(&mut self, piece: &str) {
        if let Some((_, buf)) = &mut self.link {
            buf.push_str(piece);
            return;
        }
        self.gap();
        self.out.push_str(piece);
    }

    fn flush_code(&mut self) {
        let Some(text) = self.code.take() else {
            return;
        };
        let text = fold(&text);
        if text.is_empty() {
            return;
        }
        if self.mode == Mode::Text {
            self.emit(&text);
            return;
        }
        let mut run = 0;
        let mut longest = 0;
        for ch in text.chars() {
            run = if ch == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        // 首尾贴着反引号时用空格隔开
        let pad = if text.starts_with('`') || text.ends_with('`') {
            " "
        } else {
            ""
        };
        let fence = "`".repeat(longest + 1);
        self.emit(&format!("{fence}{pad}{text}{pad}{fence}"));
    }

    fn flush_link(&mut self) {
        let Some((href, text)) = self.link.take() else {
            return;
        };
        let text = fold(&text);
        if text.is_empty() {
            return;
        }
        let target = if self.mode == Mode::Markdown {
            self.base.resolve(&href)
        } else {
            None
        };
        let Some(url) = target else {
            self.inline(&text);
            return;
        };
        let label: String = text
            .chars()
            .map(|ch| {
                if matches!(ch, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~') {
                    format!("\\{ch}")
                } else {
                    ch.to_string()
                }
            })
            .collect();
        self.gap();
        self.out.push_str(&format!("[{label}]({})", escape_url(&url)));
    }

    fn flush_pre(&mut self) {
        let Some((lang, text)) = self.pre_buf.take() else {
            return;
        };
        let text = text.trim_matches('\n');
        if text.trim().is_empty() {
            return;
        }
        if self.mode == Mode::Text {
            self.gap();
            self.out.push_str(text);
            self.newline();
            return;
        }
        let mut run = 0;
        let mut longest = 0;
        for ch in text.chars() {
            run = if ch == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let fence = "`".repeat(longest.max(2) + 1);
        let mut piece = format!("{fence}{lang}\n");
        for line in text.lines() {
            piece.push_str(line);
            piece.push('\n');
        }
        piece.push_str(&fence);
        if self.quote > 0 {
            let prefix = "> ".repeat(self.quote);
            piece = piece
                .lines()
                .map(|line| format!("{prefix}{line}"))
                .collect::<Vec<_>>()
                .join("\n");
        }
        self.gap();
        self.out.push_str(&piece);
    }

    fn finish_cell(&mut self) {
        let Some(cell) = self.cell.take() else {
            return;
        };
        self.row.push(fold(&cell).replace('|', "\\|"));
    }

    fn finish_row(&mut self) {
        if self.row.is_empty() {
            return;
        }
        if let Some(table) = &mut self.table {
            table.rows.push(std::mem::take(&mut self.row));
        } else {
            self.row.clear();
        }
    }

    // 矩形表格写成 GFM
    // 其余逐行拼接
    fn flush_table(&mut self) {
        let Some(table) = self.table.take() else {
            return;
        };
        let Some(first) = table.rows.first() else {
            return;
        };
        let width = first.len();
        self.gap();
        if self.mode == Mode::Markdown
            && !table.plain
            && table.rows.iter().all(|r| r.len() == width)
        {
            for (idx, row) in table.rows.iter().enumerate() {
                self.out.push_str(&format!("| {} |\n", row.join(" | ")));
                if idx == 0 {
                    self.out.push_str(&format!("|{}|\n", " --- |".repeat(width)));
                }
            }
        } else {
            for row in &table.rows {
                self.out.push_str(&format!("{}\n", row.join(" | ")));
            }
        }
    }

    // 未闭合列表项的内容起始列
    fn item_col(&self) -> usize {
        self.open_within("li", &["ul", "ol"])
            .map(|at| self.stack[at].col)
            .unwrap_or(0)
    }

    // 未闭合的标签按文档结束补齐
    fn finish(mut self) -> String {
        while let Some(frame) = self.stack.pop() {
            if !frame.quiet {
                self.leave(&frame.name);
            }
        }
        let mut out = std::mem::take(&mut self.out);
        while out.contains("\n\n\n") {
            out = out.replace("\n\n\n", "\n\n");
        }
        out = out
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n");
        out.trim().to_string()
    }
}

// 静态表里查名字
fn has(list: &[&str], name: &str) -> bool {
    list.iter().any(|x| *x == name)
}

fn attr(attrs: &[(String, String)], name: &str) -> String {
    attrs
        .iter()
        .find(|(k, _)| k.as_str() == name)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

// 不可见的元素整支不出字
fn is_hidden(attrs: &[(String, String)]) -> bool {
    attrs.iter().any(|(k, _)| k.as_str() == "hidden")
        || attr(attrs, "aria-hidden") == "true"
        || {
            let style = attr(attrs, "style").replace(' ', "").to_lowercase();
            style.contains("display:none") || style.contains("visibility:hidden")
        }
}

// 从 class 里取语言名
fn lang_of(attrs: &[(String, String)]) -> String {
    for word in attr(attrs, "class").split_whitespace() {
        if let Some(rest) = word.strip_prefix("language-") {
            return rest.to_string();
        }
        if let Some(rest) = word.strip_prefix("lang-") {
            return rest.to_string();
        }
    }
    String::new()
}

// 从 start 读标签名
fn tag_name(rest: &str, start: usize) -> Option<(String, usize)> {
    let bytes = rest.as_bytes();
    if !bytes.get(start)?.is_ascii_alphabetic() {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b':')
    {
        i += 1;
    }
    Some((rest[start..i].to_ascii_lowercase(), i))
}

// 解析属性直到右尖括号
fn attributes(rest: &str, mut i: usize) -> Option<(Vec<(String, String)>, bool, usize)> {
    let bytes = rest.as_bytes();
    let mut out: Vec<(String, String)> = Vec::new();
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'>' {
            return Some((out, false, i + 1));
        }
        if byte == b'/' {
            if bytes.get(i + 1) == Some(&b'>') {
                return Some((out, true, i + 2));
            }
            i += 1;
            continue;
        }
        if byte.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !b"=/>".contains(&bytes[i]) {
            i += 1;
        }
        let name = rest[start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if bytes.get(i) == Some(&b'=') {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let quote = bytes.get(i).filter(|b| **b == b'"' || **b == b'\'');
            if let Some(&quote) = quote {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                value = rest[start..i].to_string();
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                value = rest[start..i].to_string();
            }
        }
        if !name.is_empty() {
            out.push((name, decode(&value)));
        }
    }
    None
}

// ASCII 不分大小写地查找
fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (0..=hay.len() - needle.len())
        .find(|&at| hay[at..at + needle.len()].eq_ignore_ascii_case(needle))
}

// 原始文本元素的内容终点与结束标签终点
fn raw_span(rest: &str, name: &str) -> (usize, usize) {
    let bytes = rest.as_bytes();
    let mut marker: Vec<u8> = b"</".to_vec();
    marker.extend_from_slice(name.as_bytes());
    let Some(at) = find_ci(bytes, &marker) else {
        return (rest.len(), rest.len());
    };
    match bytes[at..].iter().position(|&b| b == b'>') {
        Some(offset) => (at, at + offset + 1),
        None => (rest.len(), rest.len()),
    }
}

// 解码常见实体与数字实体
fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let stop = (i + 10).min(bytes.len());
            let semi = bytes[i + 1..stop]
                .iter()
                .position(|&b| b == b';')
                .map(|at| i + 1 + at);
            if let Some(semi) = semi {
                let name = &text[i + 1..semi];
                let mut value = None;
                if let Some(num) = name.strip_prefix('#') {
                    let code = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => num.parse::<u32>().ok(),
                    };
                    value = code.and_then(char::from_u32).map(|c| c.to_string());
                } else if let Some((_, v)) = ENTITIES.iter().find(|(k, _)| *k == name) {
                    value = Some((*v).to_string());
                }
                if let Some(value) = value {
                    out.push_str(&value);
                    i = semi + 1;
                    continue;
                }
            }
        }
        let ch = text[i..].chars().next().unwrap_or('&');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// 连续空白折叠成一个空格
fn fold(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// 链接目标里的括号与空格转义
fn escape_url(url: &str) -> String {
    url.replace('\\', "%5C")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace(' ', "%20")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
}

// 合并路径里的点段
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if path.ends_with('/') && !joined.is_empty() {
        format!("{joined}/")
    } else {
        joined
    }
}
