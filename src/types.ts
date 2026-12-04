export type Role = "user" | "assistant";

export type AgentMode = "readonly" | "work" | "strict";

export interface Part {
  kind: string;
  text: string;
  summary: string;
  detail: string;
  ok: boolean;
  tool_name?: string;
  tool_args?: string;
  children?: Part[];
  running?: boolean;
  meta?: string;
  reason?: string;
}

export interface Attachment {
  id: string;
  name: string;
  file: string;
  mime: string;
  size: number;
  inline: boolean;
}

export interface Message {
  id: string;
  session_id: string;
  role: Role;
  content: string;
  reasoning: string;
  parts: Part[];
  attachments?: Attachment[];
  created_at: number;
  model: string;
  elapsed_ms: number;
  output_ms: number;
  output_tokens: number;
}

export interface SendResult {
  user: Message;
  assistant: Message;
}

export interface Session {
  id: string;
  project_id: string;
  title: string;
  created_at: number;
  tools?: SessionTools;
  mode?: AgentMode;
}

export interface PromptInject {
  enabled: boolean;
  content: string;
  position: string;
}

export interface SessionTools {
  prompt_inject: PromptInject;
}

export interface ChangeSummary {
  id: string;
  message_id: string;
  path: string;
  existed: boolean;
  known: boolean;
  created_at: number;
}

export interface ChangeDiff {
  path: string;
  existed: boolean;
  known: boolean;
  diff: string;
}

export interface Project {
  id: string;
  name: string;
  dirs: string[];
  builtin: boolean;
}

export interface Provider {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  model: string;
  api_key: string;
  thinking: string;
  image: string;
  preset: string;
}

export interface SearchProvider {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  api_key: string;
  level: string;
  preset: string;
}

export interface SearchPreset {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  kinds: string[];
  levels: string[];
  key_optional: boolean;
  key_url: string;
}

export interface ModelSpec {
  id: string;
  thinking: string[];
  kinds: string[];
}

export interface ModelInfo {
  thinking: string[];
  kinds: string[];
}

export interface Preset {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  models: ModelSpec[];
  default_model: string;
}

export interface Settings {
  theme: string;
  system_prompt: string;
  subagent_prompt: string;
  strip_thinking: boolean;
  strip_duplicate_tool_results: boolean;
  web_search: boolean;
  search_provider: string;
  fetch_provider: string;
  readonly_prompt: string;
  work_prompt: string;
  strict_prompt: string;
}

export interface Snapshot {
  settings: Settings;
  providers: Provider[];
  search_providers: SearchProvider[];
  projects: Project[];
  sessions: Session[];
  messages: Message[];
}

export interface SearchHit {
  title: string;
  url: string;
  snippet: string;
  published?: string;
}

export interface FetchMeta {
  provider: string;
  url: string;
  title: string;
  content_type: string;
  chars: number;
  truncated: boolean;
  format: string;
  charset?: string;
  note?: string;
}

export type MainTab = "chat" | "plugins" | "settings";

export type Theme = "dark" | "light";

export type StreamEvent =
  | { type: "delta"; text: string }
  | { type: "reasoning"; text: string }
  | { type: "reasoningend" }
  | { type: "textstart" }
  | { type: "approvalstart"; id: string; tool: string; kind: string }
  | {
      type: "approvaldelta";
      id: string;
      summary: string;
      append: string;
      reason: string;
    }
  | {
      type: "approval";
      id: string;
      tool: string;
      summary: string;
      detail: string;
      kind: string;
      reason: string;
    }
  | {
      type: "toolstart";
      id: string;
      tool: string;
      summary: string;
      reason: string;
    }
  | { type: "tooldelta"; id: string; text: string }
  | {
      type: "toolend";
      id: string;
      summary: string;
      detail: string;
      meta: string;
      tool: string;
      ok: boolean;
      reason: string;
    }
  | {
      type: "usage";
      prompt_tokens: number;
      cached_tokens: number;
      context_window: number;
    }
  | { type: "subagentstart"; id: string; title: string }
  | { type: "subagentreasoning"; id: string; text: string }
  | { type: "subagentdelta"; id: string; text: string }
  | {
      type: "subagenttool";
      id: string;
      summary: string;
      detail: string;
      ok: boolean;
    }
  | { type: "subagentend"; id: string; ok: boolean }
  | { type: "done" }
  | { type: "error"; message: string };

export interface UsageStat {
  used: number;
  window: number;
  cached: number;
  hitRate: number | null;
}

export interface RollbackFile {
  kind: string;
  path: string;
  action: string;
  restorable: boolean;
  reason: string;
}

export interface RollbackPlan {
  messages: number;
  files: RollbackFile[];
  blocked: string[];
  restorable: boolean;
}

export interface RollbackReport {
  removed: number;
  restored: string[];
  deleted: string[];
  skipped: string[];
  failed: string[];
}
