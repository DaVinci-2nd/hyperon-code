import type {
  AgentMode,
  MainTab,
  Message,
  Preset,
  Project,
  Provider,
  SearchPreset,
  SearchProvider,
  Session,
  Settings,
  Theme,
} from "./types";

export const state = {
  theme: "dark" as Theme,
  tab: "chat" as MainTab,
  settingsTab: "providers" as string,
  rightTab: "tools" as string,

  projects: [] as Project[],
  sessions: [] as Session[],
  providers: [] as Provider[],
  presets: [] as Preset[],
  searchProviders: [] as SearchProvider[],
  searchPresets: [] as SearchPreset[],
  messages: [] as Message[],

  settings: {
    theme: "dark",
    system_prompt: "",
    subagent_prompt: "",
    strip_thinking: true,
    strip_duplicate_tool_results: true,
    web_search: true,
    search_provider: "",
    fetch_provider: "",
    readonly_prompt: "",
    work_prompt: "",
    strict_prompt: "",
  } as Settings,

  currentProjectId: null as string | null,
  currentSessionId: null as string | null,
  currentProviderId: "",
  thinkingLevel: "medium" as string,

  streaming: false,
};

export function currentProject(): Project | null {
  return state.projects.find((p) => p.id === state.currentProjectId) ?? null;
}

export function currentSession(): Session | null {
  return state.sessions.find((s) => s.id === state.currentSessionId) ?? null;
}

export function currentProvider(): Provider | null {
  return state.providers.find((p) => p.id === state.currentProviderId) ?? null;
}

export const MODES: AgentMode[] = ["readonly", "work", "strict"];

export const MODE_LABEL: Record<AgentMode, string> = {
  readonly: "模式：只读",
  work: "模式：工作",
  strict: "模式：严格",
};

// 会话模式
export function sessionMode(): AgentMode {
  const mode = currentSession()?.mode;
  return mode && MODES.includes(mode) ? mode : "work";
}

// 协议决定了能力与端点
export function searchSpec(protocol: string): SearchPreset | null {
  return state.searchPresets.find((p) => p.protocol === protocol) ?? null;
}

export function sessionsOf(projectId: string): Session[] {
  return state.sessions
    .filter((s) => s.project_id === projectId)
    .sort((a, b) => b.created_at - a.created_at);
}

export function newestSessionOf(projectId: string): Session | null {
  const list = sessionsOf(projectId);
  return list.length > 0 ? list[0] : null;
}

const LAST_KEY = "hyperon.lastSelection";

export function rememberSelection(): void {
  try {
    localStorage.setItem(
      LAST_KEY,
      JSON.stringify({
        project: state.currentProjectId,
        session: state.currentSessionId,
      })
    );
  } catch {
    /* 忽略 */
  }
}

export function recallSelection(): { project: string | null; session: string | null } {
  try {
    const raw = localStorage.getItem(LAST_KEY);
    if (!raw) return { project: null, session: null };
    const parsed = JSON.parse(raw) as { project?: string | null; session?: string | null };
    return {
      project: parsed.project ?? null,
      session: parsed.session ?? null,
    };
  } catch {
    return { project: null, session: null };
  }
}

const COMPOSER_KEY = "hyperon.composer";

export function rememberComposer(): void {
  try {
    localStorage.setItem(
      COMPOSER_KEY,
      JSON.stringify({
        model: state.currentProviderId,
        thinking: state.thinkingLevel,
      })
    );
  } catch {
    /* 忽略 */
  }
}

export function recallComposer(): { model: string | null; thinking: string | null } {
  try {
    const raw = localStorage.getItem(COMPOSER_KEY);
    if (!raw) return { model: null, thinking: null };
    const parsed = JSON.parse(raw) as { model?: string | null; thinking?: string | null };
    return {
      model: parsed.model ?? null,
      thinking: parsed.thinking ?? null,
    };
  } catch {
    return { model: null, thinking: null };
  }
}
