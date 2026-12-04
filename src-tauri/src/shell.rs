// 只读命令白名单
const SAFE: &[&str] = &[
    "get-childitem", "get-content", "get-item", "get-itemproperty", "get-location",
    "get-command", "get-date", "get-filehash", "get-member", "select-string", "select-object",
    "sort-object", "measure-object", "group-object", "where-object", "compare-object",
    "test-path", "resolve-path", "format-table", "format-list", "format-wide", "out-string",
    "out-host", "out-null", "out-default", "write-output", "set-location", "push-location",
    "pop-location", "ls", "dir", "gci", "cat", "type", "gc", "sls", "pwd", "gl", "cd", "sl",
    "echo", "ft", "fl", "fw", "sort", "group", "measure", "select", "where", "cmp", "git", "rg",
    "findstr", "whoami", "hostname", "tree",
];

// 只读子命令
const GIT_SAFE: &[&str] = &[
    "status", "log", "diff", "show", "branch", "blame", "ls-files", "ls-tree", "rev-parse",
    "rev-list", "describe", "remote", "tag", "shortlog", "grep", "cat-file", "name-rev", "reflog",
    "worktree", "merge-base", "show-ref", "diff-tree", "count-objects",
];

// 禁用选项
const GIT_WRITE_OPTS: &[&str] = &[
    "-c", "--config-env", "--exec-path", "--output", "--git-dir", "--work-tree", "--upload-pack",
    "--ext-diff", "--textconv",
];

// 分支写选项
const GIT_BRANCH_WRITE: &[&str] = &[
    "-d", "-D", "-m", "-M", "-u", "-f", "--edit", "--set-upstream-to", "--unset-upstream",
    "--create", "--delete", "--move", "--force", "--copy",
];

// 标签写选项
const GIT_TAG_WRITE: &[&str] = &[
    "-a", "-s", "-u", "-f", "-d", "-D", "-m", "-F", "--annotate", "--sign", "--force", "--delete",
    "--message", "--file",
];

// 只读位置词
const GIT_FORMS: &[(&str, &[&str])] = &[
    ("branch", &[]),
    ("tag", &[]),
    ("worktree", &["list"]),
    ("reflog", &["show"]),
    ("remote", &["show"]),
];

// 写操作黑名单
const WRITE: &[&str] = &[
    "out-file", "set-content", "add-content", "clear-content", "new-item", "remove-item",
    "copy-item", "move-item", "rename-item", "set-item", "set-itemproperty", "new-object",
    "add-type", "invoke-expression", "invoke-command", "invoke-webrequest", "invoke-restmethod",
    "start-process", "start-job", "start-service", "stop-service", "compress-archive",
    "expand-archive", "tee-object", "export-csv", "set-executionpolicy", "install-module",
    "rm", "del", "erase", "rd", "rmdir", "mv", "move", "copy", "cp", "cpi", "mi", "ren", "rni",
    "touch", "ni", "sp", "ac", "sc", "clc", "iex", "icm", "iwr", "irm", "saps", "sasv", "spsv",
    "start", "tee", "wget", "curl",
];

fn deny() -> String {
    "只读模式 命令不允许".to_string()
}

// 语句切分
pub fn statements(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if q == '"' && c == '`' && i + 1 < chars.len() {
                    cur.push(c);
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                cur.push(c);
                if c == q {
                    quote = None;
                }
                i += 1;
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    cur.push(c);
                    i += 1;
                }
                '\n' | ';' | '|' => {
                    out.push(std::mem::take(&mut cur));
                    i += 1;
                }
                '#' if cur.is_empty() || cur.ends_with(' ') || cur.ends_with('\t') => {
                    out.push(std::mem::take(&mut cur));
                    while i < chars.len() && chars[i] != '\n' {
                        i += 1;
                    }
                }
                _ => {
                    cur.push(c);
                    i += 1;
                }
            },
        }
    }
    out.push(cur);
    out
}

// 词元切分
pub fn tokens(segment: &str) -> Vec<(String, Option<char>)> {
    let chars: Vec<char> = segment.chars().collect();
    let mut out: Vec<(String, Option<char>)> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            quote = Some('\'');
            has = true;
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        cur.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                cur.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if c == '"' {
            quote = Some('"');
            has = true;
            i += 1;
            while i < chars.len() {
                if chars[i] == '`' && i + 1 < chars.len() {
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                cur.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if c.is_whitespace() {
            if has {
                out.push((std::mem::take(&mut cur), quote));
                quote = None;
                has = false;
            }
            i += 1;
            continue;
        }
        cur.push(c);
        has = true;
        i += 1;
    }
    if has {
        out.push((cur, quote));
    }
    out
}

// 动态语法检测
fn dynamic(segment: &str) -> bool {
    let chars: Vec<char> = segment.chars().collect();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if q == '"' && c == '`' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '(' | ')' | '{' | '}' | '$' | '[' | ']' | '&' | '@' | '`' | '=' | ',' => {
                    return true
                }
                _ => {}
            },
        }
        i += 1;
    }
    false
}

// 输出重定向检测
fn writes_stream(segment: &str) -> bool {
    let chars: Vec<char> = segment.chars().collect();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if q == '"' && c == '`' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '>' => {
                    if chars.get(i + 1) != Some(&'&') {
                        return true;
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    false
}

// 命令名归一
pub fn command_name(token: &str) -> String {
    let lower = token.to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

// 子命令核对
fn git_check(tokens: &[(String, Option<char>)]) -> Result<(), String> {
    let mut sub: Option<String> = None;
    let mut args: Vec<String> = Vec::new();
    for (token, _) in tokens.iter().skip(1) {
        let lower = token.to_lowercase();
        if GIT_WRITE_OPTS.contains(&lower.as_str()) {
            return Err(deny());
        }
        if sub.is_none() {
            if token.starts_with('-') {
                continue;
            }
            sub = Some(lower);
            continue;
        }
        args.push(lower);
    }
    let Some(sub) = sub else {
        return Err(deny());
    };
    if !GIT_SAFE.contains(&sub.as_str()) {
        return Err(deny());
    }
    let write_opts: &[&str] = match sub.as_str() {
        "branch" => GIT_BRANCH_WRITE,
        "tag" => GIT_TAG_WRITE,
        _ => &[],
    };
    if args.iter().any(|a| write_opts.contains(&a.as_str())) {
        return Err(deny());
    }
    // 只读位置词核对
    if let Some((_, allowed)) = GIT_FORMS.iter().find(|(name, _)| *name == sub.as_str()) {
        if let Some(first) = args.iter().find(|a| !a.starts_with('-')) {
            if !allowed.contains(&first.as_str()) {
                return Err(deny());
            }
        }
    }
    Ok(())
}

// 只读命令核对
pub fn readonly_check(command: &str) -> Result<(), String> {
    for segment in statements(command) {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        // 动态语法点源拒绝
        if dynamic(segment) || segment.starts_with('.') {
            return Err(deny());
        }
        let tokens = tokens(segment);
        let Some((head, _)) = tokens.first() else {
            continue;
        };
        let head = command_name(head);
        if !SAFE.contains(&head.as_str()) {
            return Err(deny());
        }
        if head == "git" {
            git_check(&tokens)?;
        }
        for (token, quote) in &tokens {
            // 双引号插值拒绝
            if *quote == Some('"') && token.contains('$') {
                return Err(deny());
            }
            if quote.is_some() {
                continue;
            }
            let lower = command_name(token);
            if WRITE.contains(&lower.as_str()) {
                return Err(deny());
            }
        }
        if writes_stream(segment) {
            return Err(deny());
        }
    }
    Ok(())
}
