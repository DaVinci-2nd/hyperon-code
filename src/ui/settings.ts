import * as api from "../api";
import { searchSpec, state } from "../state";
import type { ModelInfo, Provider, SearchProvider, Settings } from "../types";
import { el, field, openModal, option } from "./dom";

const THINK_OPTIONS: Array<[string, string]> = [
  ["off", "关闭"],
  ["low", "低"],
  ["medium", "中"],
  ["high", "高"],
  ["max", "最高"],
];

const THINK_DEFAULT: string[] = ["off", "low", "medium", "high", "max"];

const IMAGE_OPTIONS: Array<[string, string]> = [
  ["off", "关闭"],
  ["low", "低"],
  ["high", "高"],
];

const PROTOCOL_OPTIONS: Array<[string, string]> = [
  ["openai", "OpenAI 兼容"],
  ["anthropic", "Anthropic"],
  ["gemini", "Gemini"],
];

const SEARCH_LEVEL_LABEL: Record<string, string> = {
  fast: "快速",
  standard: "标准",
  advanced: "深度",
};

async function reloadProviders(): Promise<void> {
  const snap = await api.loadAll();
  state.providers = snap.providers;
}

async function reloadSearchProviders(): Promise<void> {
  const snap = await api.loadAll();
  state.searchProviders = snap.search_providers;
  state.settings = snap.settings;
}

function canSearch(p: SearchProvider): boolean {
  return searchSpec(p.protocol)?.kinds.includes("search") === true;
}

function canExtract(p: SearchProvider): boolean {
  return searchSpec(p.protocol)?.kinds.includes("extract") === true;
}

// 与后端的回落规则一致
function defaultSearchId(): string {
  if (state.searchProviders.some((p) => p.id === state.settings.search_provider)) {
    return state.settings.search_provider;
  }
  return state.searchProviders.find(canSearch)?.id ?? "";
}

function providerSelect(
  providers: SearchProvider[],
  current: string,
  emptyLabel: string,
  onChange: (value: string) => Promise<void>
): HTMLSelectElement {
  const select = el("select", "setting-select");
  select.appendChild(option(emptyLabel, ""));
  providers.forEach((p) => {
    const opt = option(p.name, p.id);
    if (p.id === current) opt.selected = true;
  });
  select.addEventListener("change", () => {
    void onChange(select.value);
  });
  return select;
}

function openProviderForm(existing: Provider | null, onDone: () => void): void {
  const body = el("div", "form");

  const presetRow = el("div", "preset-grid");
  const fields = el("div", "form");
  body.appendChild(el("div", "form-title", "预设"));
  body.appendChild(presetRow);
  body.appendChild(el("div", "form-title", "配置"));
  body.appendChild(fields);

  const nameInput = el("input", "input");
  const protocolSelect = el("select", "input");
  PROTOCOL_OPTIONS.forEach(([v, l]) => protocolSelect.appendChild(option(l, v)));
  const baseInput = el("input", "input");
  baseInput.placeholder = "https://api.example.com/v1";
  const keyInput = el("input", "input");
  keyInput.type = "password";
  keyInput.placeholder = "API Key";

  const thinkSelect = el("select", "input");
  const imageSelect = el("select", "input");
  IMAGE_OPTIONS.forEach(([v, l]) => imageSelect.appendChild(option(l, v)));

  let currentPreset = "";

  fields.appendChild(field("名称", nameInput));
  fields.appendChild(field("协议", protocolSelect));

  const modelWrap = el("div", "form");
  const modelSelect = el("select", "input");
  const customModel = el("input", "input");
  customModel.placeholder = "自定义模型名";
  modelWrap.appendChild(field("模型", modelSelect));
  modelWrap.appendChild(field("或手填", customModel));
  fields.appendChild(modelWrap);

  fields.appendChild(field("接口地址", baseInput));
  fields.appendChild(field("API Key", keyInput));
  fields.appendChild(field("思考强度", thinkSelect));
  const imageField = field("图像强度", imageSelect);
  fields.appendChild(imageField);

  // 视觉项默认取高
  let visualChoice = "high";

  // 依据模型能力收窄表单选项
  const applySpec = (spec: { thinking: string[]; kinds: string[] } | null): void => {
    const levels = spec && spec.thinking.length > 0 ? spec.thinking : THINK_DEFAULT;
    const prev = thinkSelect.value;
    thinkSelect.replaceChildren();
    levels.forEach((lv) => {
      const found = THINK_OPTIONS.find(([v]) => v === lv);
      thinkSelect.appendChild(option(found ? found[1] : lv, lv));
    });
    thinkSelect.value = levels.includes(prev)
      ? prev
      : levels.includes("medium")
        ? "medium"
        : levels[levels.length - 1];

    const visual = spec === null || spec.kinds.includes("image");
    imageField.style.display = visual ? "" : "none";
    if (visual) {
      imageSelect.value = visualChoice;
    } else {
      if (imageSelect.value !== "off") visualChoice = imageSelect.value;
      imageSelect.value = "off";
    }
  };

  const specOf = (modelId: string) => {
    const preset = state.presets.find((p) => p.id === currentPreset);
    return preset ? preset.models.find((m) => m.id === modelId) ?? null : null;
  };

  // 手填模型的能力查询异步返回
  let specEpoch = 0;

  const syncSpec = (): void => {
    const epoch = ++specEpoch;
    const hand = customModel.value.trim();
    if (hand) {
      const known = specOf(hand);
      if (known) {
        applySpec(known);
        return;
      }
      api
        .modelInfo(protocolSelect.value, hand)
        .then((info: ModelInfo) => {
          if (epoch === specEpoch) applySpec(info);
        })
        .catch(() => {
          if (epoch === specEpoch) applySpec(null);
        });
      return;
    }
    const picked = modelSelect.value;
    applySpec(picked ? specOf(picked) : null);
  };

  const fillPreset = (id: string): void => {
    currentPreset = id;
    const preset = state.presets.find((p) => p.id === id);
    if (!preset) return;
    nameInput.value = preset.name;
    protocolSelect.value = preset.protocol;
    baseInput.value = preset.base_url;
    modelSelect.replaceChildren();
    preset.models.forEach((m) => modelSelect.appendChild(option(m.id, m.id)));
    if (preset.default_model) modelSelect.value = preset.default_model;
    customModel.value = "";
    presetRow.querySelectorAll(".preset-card").forEach((c) => {
      c.classList.toggle("is-active", (c as HTMLElement).dataset.id === id);
    });
    syncSpec();
  };

  state.presets.forEach((p) => {
    const card = el("button", "preset-card", p.name);
    card.dataset.id = p.id;
    card.addEventListener("click", () => fillPreset(p.id));
    presetRow.appendChild(card);
  });

  if (existing) {
    currentPreset = existing.preset;
    nameInput.value = existing.name;
    protocolSelect.value = existing.protocol;
    baseInput.value = existing.base_url;
    keyInput.value = existing.api_key;
    const preset = state.presets.find((p) => p.id === existing.preset);
    if (preset) {
      modelSelect.replaceChildren();
      preset.models.forEach((m) => modelSelect.appendChild(option(m.id, m.id)));
    }
    if (preset && preset.models.some((m) => m.id === existing.model)) {
      modelSelect.value = existing.model;
      customModel.value = "";
    } else {
      customModel.value = existing.model;
    }
    imageSelect.value = existing.image;
    visualChoice = existing.image;
    presetRow.querySelectorAll(".preset-card").forEach((c) => {
      c.classList.toggle(
        "is-active",
        (c as HTMLElement).dataset.id === existing.preset
      );
    });
    applySpec(specOf(existing.model));
    // 保存的档位仍在能力集内则恢复
    const savedLevels = Array.from(thinkSelect.options).map((o) => o.value);
    if (savedLevels.includes(existing.thinking)) {
      thinkSelect.value = existing.thinking;
    }
  } else if (state.presets.length > 0) {
    fillPreset(state.presets[0].id);
  }

  modelSelect.addEventListener("change", syncSpec);
  customModel.addEventListener("change", syncSpec);
  protocolSelect.addEventListener("change", syncSpec);

  openModal(existing ? "修改模型" : "添加模型", body, [
    { label: "取消", onClick: (close) => close() },
    {
      label: "保存",
      primary: true,
      onClick: async (close) => {
        const provider: Provider = {
          id: existing ? existing.id : "",
          name: nameInput.value.trim() || "未命名",
          protocol: protocolSelect.value,
          base_url: baseInput.value.trim(),
          model: (customModel.value.trim() || modelSelect.value || "").trim(),
          api_key: keyInput.value.trim(),
          thinking: thinkSelect.value,
          image: imageSelect.value,
          preset: currentPreset,
        };
        if (existing) {
          await api.updateProvider(provider);
        } else {
          await api.addProvider(provider);
        }
        await reloadProviders();
        close();
        onDone();
      },
    },
  ]);
}

function buildPromptPane(): HTMLElement {
  const pane = el("div", "settings-pane");

  const head = el("div", "settings-head");
  head.appendChild(el("div", "settings-title", "提示词"));
  pane.appendChild(head);

  pane.appendChild(el("div", "prompt-label", "系统提示词"));
  const area = el("textarea", "prompt-area");
  area.value = state.settings.system_prompt;
  pane.appendChild(area);

  pane.appendChild(el("div", "prompt-label", "只读模式提示词"));
  const readonlyArea = el("textarea", "prompt-area short");
  readonlyArea.value = state.settings.readonly_prompt;
  pane.appendChild(readonlyArea);

  pane.appendChild(el("div", "prompt-label", "工作模式提示词"));
  const workArea = el("textarea", "prompt-area short");
  workArea.value = state.settings.work_prompt;
  pane.appendChild(workArea);

  pane.appendChild(el("div", "prompt-label", "严格模式提示词"));
  const strictArea = el("textarea", "prompt-area short");
  strictArea.value = state.settings.strict_prompt;
  pane.appendChild(strictArea);

  pane.appendChild(el("div", "prompt-label", "子代理系统提示词"));
  const subArea = el("textarea", "prompt-area short");
  subArea.value = state.settings.subagent_prompt;
  pane.appendChild(subArea);

  const bar = el("div", "settings-actions");
  const save = el("button", "btn btn-primary", "保存");
  save.addEventListener("click", async () => {
    state.settings.system_prompt = area.value;
    state.settings.readonly_prompt = readonlyArea.value;
    state.settings.work_prompt = workArea.value;
    state.settings.strict_prompt = strictArea.value;
    state.settings.subagent_prompt = subArea.value;
    await api.saveSettings(state.settings);
    save.textContent = "已保存";
    setTimeout(() => {
      save.textContent = "保存";
    }, 1200);
  });
  bar.appendChild(save);
  pane.appendChild(bar);

  return pane;
}

function settingRow(
  name: string,
  desc: string,
  control: HTMLElement
): HTMLElement {
  const row = el("div", "setting-row");
  const textWrap = el("div", "setting-text");
  textWrap.appendChild(el("div", "setting-name", name));
  textWrap.appendChild(el("div", "setting-desc", desc));
  row.appendChild(textWrap);
  row.appendChild(control);
  return row;
}

function switchRow(
  name: string,
  desc: string,
  on: boolean,
  onChange: (value: boolean) => Promise<void>
): HTMLElement {
  const toggle = el("button", "switch");
  if (on) toggle.classList.add("is-on");
  toggle.addEventListener("click", async () => {
    const next = !toggle.classList.contains("is-on");
    toggle.classList.toggle("is-on", next);
    await onChange(next);
  });
  return settingRow(name, desc, toggle);
}

function buildSendPane(): HTMLElement {
  const pane = el("div", "settings-pane");

  const head = el("div", "settings-head");
  head.appendChild(el("div", "settings-title", "发送"));
  pane.appendChild(head);

  pane.appendChild(
    switchRow(
      "发送时剔除思考内容",
      "把历史 AI 思考的中间部分在发送时置空，本地记录保留",
      state.settings.strip_thinking,
      async (value) => {
        state.settings.strip_thinking = value;
        await api.saveSettings(state.settings);
      }
    )
  );

  pane.appendChild(
    switchRow(
      "发送时剔除重复的返回结果",
      "历史里完全相同的工具结果只保留第一次，其余用占位替代",
      state.settings.strip_duplicate_tool_results,
      async (value) => {
        state.settings.strip_duplicate_tool_results = value;
        await api.saveSettings(state.settings);
      }
    )
  );

  return pane;
}

export function buildSettings(onChange: () => void): HTMLElement {
  const wrap = el("div", "settings");

  const side = el("div", "settings-side");
  const tabs: Array<[string, () => HTMLElement]> = [
    ["模型供应", () => buildProviderPane(onChange)],
    ["联网搜索", () => buildSearchPane(onChange)],
    ["提示词", buildPromptPane],
    ["发送", buildSendPane],
  ];

  const paneHost = el("div", "settings-pane-host");

  // 所在子页跟随全局状态
  const initial = Math.max(
    0,
    tabs.findIndex(([key]) => key === state.settingsTab)
  );

  const activate = (index: number): void => {
    state.settingsTab = tabs[index][0];
    side.querySelectorAll(".settings-tab").forEach((t, i) => {
      t.classList.toggle("is-active", i === index);
    });
    paneHost.replaceChildren(tabs[index][1]());
  };

  tabs.forEach(([label], i) => {
    const item = el("button", "settings-tab", label);
    if (i === initial) item.classList.add("is-active");
    item.addEventListener("click", () => activate(i));
    side.appendChild(item);
  });
  wrap.appendChild(side);

  paneHost.appendChild(tabs[initial][1]());
  wrap.appendChild(paneHost);

  return wrap;
}

function buildProviderPane(onChange: () => void): HTMLElement {
  const pane = el("div", "settings-pane");

  const head = el("div", "settings-head");
  head.appendChild(el("div", "settings-title", "模型供应"));
  const add = el("button", "btn btn-primary", "＋ 添加模型");
  add.addEventListener("click", () => openProviderForm(null, onChange));
  head.appendChild(add);
  pane.appendChild(head);

  const grid = el("div", "provider-grid");
  if (state.providers.length === 0) {
    grid.appendChild(el("div", "empty-hint", "还没有配置模型"));
  }
  state.providers.forEach((p) => {
    const card = el("div", "provider-card");
    const top = el("div", "provider-top");
    top.appendChild(el("div", "provider-name", p.name));
    const actions = el("div", "provider-actions");
    const edit = el("button", "icon-btn", "✎");
    edit.title = "修改";
    edit.addEventListener("click", () => openProviderForm(p, onChange));
    actions.appendChild(edit);
    const del = el("button", "icon-btn", "×");
    del.title = "删除";
    del.addEventListener("click", async () => {
      await api.deleteProvider(p.id);
      await reloadProviders();
      onChange();
    });
    actions.appendChild(del);
    top.appendChild(actions);
    card.appendChild(top);
    card.appendChild(el("div", "provider-model", p.model));
    card.appendChild(el("div", "provider-meta", p.base_url));
    card.appendChild(
      el(
        "div",
        "provider-meta",
        `思考 ${p.thinking} · 图像 ${p.image} · ${p.protocol}`
      )
    );
    grid.appendChild(card);
  });
  pane.appendChild(grid);

  return pane;
}

function buildSearchPane(onChange: () => void): HTMLElement {
  const pane = el("div", "settings-pane");

  const head = el("div", "settings-head");
  head.appendChild(el("div", "settings-title", "联网搜索"));
  const add = el("button", "btn btn-primary", "＋ 添加供应商");
  add.addEventListener("click", () => openSearchProviderForm(null, onChange));
  head.appendChild(add);
  pane.appendChild(head);

  const save = async (patch: Partial<Settings>): Promise<void> => {
    Object.assign(state.settings, patch);
    await api.saveSettings(state.settings);
    onChange();
  };

  pane.appendChild(
    switchRow(
      "启用联网搜索",
      "把联网搜索工具提供给模型，关闭后读取网页也只走本地直取",
      state.settings.web_search,
      async (value) => {
        await save({ web_search: value });
      }
    )
  );

  pane.appendChild(
    settingRow(
      "默认搜索",
      "联网搜索使用的供应商，自动即第一个可搜索的供应商",
      providerSelect(
        state.searchProviders.filter(canSearch),
        state.settings.search_provider,
        "自动",
        async (value) => {
          await save({ search_provider: value });
        }
      )
    )
  );

  pane.appendChild(
    settingRow(
      "网页解析",
      "读取网页时改用的解析服务，本地直取不需要 Key",
      providerSelect(
        state.searchProviders.filter(canExtract),
        state.settings.fetch_provider,
        "本地直取",
        async (value) => {
          await save({ fetch_provider: value });
        }
      )
    )
  );

  const grid = el("div", "provider-grid");
  if (state.searchProviders.length === 0) {
    grid.appendChild(el("div", "empty-hint", "还没有配置搜索供应商"));
  }
  const picked = defaultSearchId();
  state.searchProviders.forEach((p) => {
    const card = el("div", "provider-card");
    const top = el("div", "provider-top");
    top.appendChild(el("div", "provider-name", p.name));
    const actions = el("div", "provider-actions");
    const edit = el("button", "icon-btn", "✎");
    edit.title = "修改";
    edit.addEventListener("click", () => openSearchProviderForm(p, onChange));
    actions.appendChild(edit);
    const del = el("button", "icon-btn", "×");
    del.title = "删除";
    del.addEventListener("click", async () => {
      await api.deleteSearchProvider(p.id);
      await reloadSearchProviders();
      onChange();
    });
    actions.appendChild(del);
    top.appendChild(actions);
    card.appendChild(top);
    const spec = searchSpec(p.protocol);
    card.appendChild(el("div", "provider-model", spec ? spec.name : p.protocol));
    card.appendChild(
      el("div", "provider-meta", p.base_url || spec?.base_url || "未填接口地址")
    );
    const roles: string[] = [];
    if (canSearch(p)) {
      roles.push(p.id === picked ? "默认搜索" : "可搜索");
    }
    if (canExtract(p)) {
      roles.push(p.id === state.settings.fetch_provider ? "默认解析" : "可解析");
    }
    card.appendChild(el("div", "provider-meta", roles.join(" · ") || "能力未知"));
    grid.appendChild(card);
  });
  pane.appendChild(grid);

  return pane;
}

function openSearchProviderForm(
  existing: SearchProvider | null,
  onDone: () => void
): void {
  const body = el("div", "form");

  const presetRow = el("div", "preset-grid");
  const fields = el("div", "form");
  body.appendChild(el("div", "form-title", "预设"));
  body.appendChild(presetRow);
  body.appendChild(el("div", "form-title", "配置"));
  body.appendChild(fields);

  const nameInput = el("input", "input");
  const protocolSelect = el("select", "input");
  // 协议下拉按预设去重
  state.searchPresets.forEach((p) => {
    if (!p.protocol) return;
    const seen = Array.from(protocolSelect.options).some(
      (o) => o.value === p.protocol
    );
    if (!seen) protocolSelect.appendChild(option(p.name, p.protocol));
  });
  const baseInput = el("input", "input");
  const keyInput = el("input", "input");
  keyInput.type = "password";
  const keyBtn = el("button", "btn", "申请 Key");
  const levelSelect = el("select", "input");

  let currentPreset = "";

  fields.appendChild(field("名称", nameInput));
  fields.appendChild(field("协议", protocolSelect));
  fields.appendChild(field("接口地址", baseInput));
  fields.appendChild(field("API Key", keyInput));
  fields.appendChild(keyBtn);
  const levelField = field("搜索深度", levelSelect);
  fields.appendChild(levelField);

  // 地址与 Key 提示跟着协议走
  const applyProtocol = (id: string): void => {
    const spec = searchSpec(id);
    baseInput.placeholder = spec?.base_url || "https://api.example.com";
    keyInput.placeholder = spec?.key_optional ? "API Key 可留空" : "API Key";
    keyBtn.hidden = !spec?.key_url;
    const levels = spec?.levels ?? [];
    const prev = levelSelect.value;
    levelSelect.replaceChildren();
    levels.forEach((lv) => {
      levelSelect.appendChild(option(SEARCH_LEVEL_LABEL[lv] ?? lv, lv));
    });
    levelSelect.value = levels.includes(prev)
      ? prev
      : levels.includes("standard")
        ? "standard"
        : (levels[levels.length - 1] ?? "");
    levelField.style.display = levels.length > 0 ? "" : "none";
  };

  const fillPreset = (id: string): void => {
    currentPreset = id;
    presetRow.querySelectorAll(".preset-card").forEach((c) => {
      c.classList.toggle("is-active", (c as HTMLElement).dataset.id === id);
    });
    const preset = state.searchPresets.find((p) => p.id === id);
    if (!preset) return;
    nameInput.value = id === "custom" ? "" : preset.name;
    if (preset.protocol) protocolSelect.value = preset.protocol;
    baseInput.value = "";
    applyProtocol(protocolSelect.value);
  };

  state.searchPresets.forEach((p) => {
    const card = el("button", "preset-card", p.name);
    card.dataset.id = p.id;
    card.addEventListener("click", () => fillPreset(p.id));
    presetRow.appendChild(card);
  });

  if (existing) {
    currentPreset = existing.preset;
    nameInput.value = existing.name;
    protocolSelect.value = existing.protocol;
    baseInput.value = existing.base_url;
    keyInput.value = existing.api_key;
    applyProtocol(existing.protocol);
    levelSelect.value = existing.level;
    presetRow.querySelectorAll(".preset-card").forEach((c) => {
      c.classList.toggle(
        "is-active",
        (c as HTMLElement).dataset.id === existing.preset
      );
    });
  } else if (state.searchPresets.length > 0) {
    fillPreset(state.searchPresets[0].id);
  }

  protocolSelect.addEventListener("change", () => {
    currentPreset = "";
    presetRow
      .querySelectorAll(".preset-card")
      .forEach((c) => c.classList.remove("is-active"));
    applyProtocol(protocolSelect.value);
  });
  keyBtn.addEventListener("click", () => {
    const spec = searchSpec(protocolSelect.value);
    if (spec?.key_url) void api.openUrl(spec.key_url);
  });

  openModal(existing ? "修改搜索供应商" : "添加搜索供应商", body, [
    { label: "取消", onClick: (close) => close() },
    {
      label: "保存",
      primary: true,
      onClick: async (close) => {
        const provider: SearchProvider = {
          id: existing ? existing.id : "",
          name: nameInput.value.trim() || "未命名",
          protocol: protocolSelect.value,
          base_url: baseInput.value.trim(),
          api_key: keyInput.value.trim(),
          level: levelSelect.value || "standard",
          preset: currentPreset,
        };
        if (existing) {
          await api.updateSearchProvider(provider);
        } else {
          const added = await api.addSearchProvider(provider);
          // 首个可搜索的供应商顺带设为默认
          if (!state.settings.search_provider && canSearch(added)) {
            state.settings.search_provider = added.id;
            await api.saveSettings(state.settings);
          }
        }
        await reloadSearchProviders();
        close();
        onDone();
      },
    },
  ]);
}
