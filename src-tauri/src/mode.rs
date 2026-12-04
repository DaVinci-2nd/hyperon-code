use crate::tools;

pub const READONLY: &str = "readonly";
pub const WORK: &str = "work";
pub const STRICT: &str = "strict";

pub fn is_valid(mode: &str) -> bool {
    mode == READONLY || mode == WORK || mode == STRICT
}

// 工具审查规则
#[derive(Debug, Clone)]
pub struct Policy {
    pub label: &'static str,
    pub shell: bool,
    // 只读命令开关
    pub shell_readonly: bool,
    pub edits: bool,
    pub agent: bool,
    pub search: bool,
    // 审批通道
    pub review: bool,
    // 全量审批
    pub review_all: bool,
    // 理由参数
    pub reason: bool,
    // 工作目录沙箱
    pub sandbox: bool,
}

impl Policy {
    // 子代理只读策略
    pub fn subagent(sandbox: bool) -> Self {
        Self {
            label: "子代理",
            shell: false,
            shell_readonly: false,
            edits: false,
            agent: false,
            search: false,
            review: false,
            review_all: false,
            reason: false,
            sandbox,
        }
    }

    pub fn for_mode(mode: &str) -> Self {
        match mode {
            "readonly" => Self {
                label: "只读模式",
                shell: true,
                shell_readonly: true,
                edits: false,
                agent: true,
                search: true,
                review: true,
                review_all: false,
                reason: false,
                sandbox: false,
            },
            "strict" => Self {
                label: "严格模式",
                shell: true,
                shell_readonly: false,
                edits: true,
                agent: true,
                search: true,
                review: true,
                review_all: true,
                reason: true,
                sandbox: true,
            },
            _ => Self {
                label: "工作模式",
                shell: true,
                shell_readonly: false,
                edits: true,
                agent: true,
                search: true,
                review: true,
                review_all: false,
                reason: false,
                sandbox: false,
            },
        }
    }

    // 工具可见判定
    pub fn visible(&self, tool: &str) -> bool {
        match tool {
            "bash" => self.shell,
            "write" | "edit" => self.edits,
            "agent" => self.agent,
            "websearch" => self.search,
            _ => true,
        }
    }

    // 审批判定
    pub fn reviewed(&self, tool: &str) -> bool {
        self.review && (self.review_all || tools::needs_approval(tool))
    }
}
