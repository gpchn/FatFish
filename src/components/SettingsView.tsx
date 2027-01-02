import { useEffect, useState } from "react";
import type { ConfigInput, ConfigView } from "../types";
import { getConfig, listenConfigChanged, saveConfig, testConnection } from "../lib/tauri";
import LogViewer from "./LogViewer";

type FormState = Record<keyof ConfigView, string>;
type Category = "model" | "general" | "logs" | "about";

const DEFAULT_FORM: FormState = {
  chat_base_url: "",
  chat_api_key: "",
  chat_model: "",
  chat_temperature: "0.9",
  reflect_base_url: "",
  reflect_api_key: "",
  reflect_model: "",
  embed_base_url: "",
  embed_api_key: "",
  embed_model: "",
  night_start: "00:00",
  night_end: "08:00",
  min_interval: "90",
  toast_enabled: "1",
  autonomy_enabled: "1",
  daily_token_budget: "200000",
  interests: "",
  msg_toast_enabled: "0",
  quiet_seconds: "1",
  max_collect_seconds: "18",
};

type IconKind = "model" | "gear" | "info" | "logs";

function MenuIcon({ kind }: { kind: IconKind }) {
  const common = {
    width: 19,
    height: 19,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.7,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
  };
  if (kind === "model") {
    return (
      <svg {...common}>
        <circle cx="9" cy="10" r="6" />
        <path d="M4.5 16.5L3.5 19.5l3.5-1.2" />
        <circle cx="7" cy="10" r="0.6" fill="currentColor" />
        <circle cx="11" cy="10" r="0.6" fill="currentColor" />
        <path d="M17.5 11.5a5 5 0 0 1-4 6.5" />
      </svg>
    );
  }
  if (kind === "gear") {
    return (
      <svg {...common}>
        <circle cx="12" cy="12" r="3" />
        <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
      </svg>
    );
  }
  if (kind === "logs") {
    return (
      <svg {...common}>
        <polyline points="4 17 10 11 4 5" />
        <line x1="12" y1="19" x2="20" y2="19" />
      </svg>
    );
  }
  return (
    <svg {...common}>
      <circle cx="12" cy="12" r="9" />
      <line x1="12" y1="11" x2="12" y2="16" />
      <circle cx="12" cy="8" r="0.8" fill="currentColor" />
    </svg>
  );
}

function Switch({ on, onChange }: { on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      onClick={() => onChange(!on)}
      className={`relative h-[22px] w-10 shrink-0 rounded-full transition ${
        on ? "bg-[#07c160]" : "bg-[#8a8a8a]"
      }`}
    >
      <span
        className={`absolute top-[2px] left-[2px] h-[18px] w-[18px] rounded-full bg-white shadow transition-transform ${
          on ? "translate-x-[18px]" : "translate-x-0"
        }`}
      />
    </button>
  );
}

function PillButton({
  onClick,
  disabled,
  children,
}: {
  onClick?: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className="rounded-[5px] border px-3 py-1 text-xs transition hover:opacity-80 disabled:opacity-50 shrink-0"
      style={{
        background: "var(--wx-btn-bg)",
        color: "var(--wx-text)",
        borderColor: "var(--wx-btn-border)",
      }}
    >
      {children}
    </button>
  );
}

function GroupTitle({ children }: { children: React.ReactNode }) {
  return (
    <div className="px-1 pt-2 pb-2 text-[13px] font-medium text-[var(--wx-subtext)]">
      {children}
    </div>
  );
}

function Row({
  label,
  desc,
  last,
  children,
}: {
  label: string;
  desc?: string;
  last?: boolean;
  children: React.ReactNode;
}) {
  return (
    <div
      className={`flex items-center justify-between gap-4 py-3.5 px-1 ${
        last ? "" : "border-b"
      }`}
      style={last ? undefined : { borderColor: "var(--wx-border)" }}
    >
      <div className="min-w-0 flex-1">
        <div className="text-[13.5px] leading-snug text-[var(--wx-text)]">{label}</div>
        {desc && (
          <div className="mt-0.5 text-xs leading-snug text-[var(--wx-muted)]">{desc}</div>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}

const textInputStyle = {
  background: "var(--wx-input-bg)",
  color: "var(--wx-text)",
  borderColor: "var(--wx-input-border)",
} as const;

function WideInput({
  value,
  onChange,
  placeholder,
  secret,
}: {
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  secret?: boolean;
}) {
  const [show, setShow] = useState(false);
  return (
    <div className="relative flex items-center">
      <input
        type={secret && !show ? "password" : "text"}
        value={value}
        placeholder={placeholder}
        spellCheck={false}
        onChange={(e) => onChange(e.target.value)}
        style={textInputStyle}
        className={`w-[290px] rounded-[5px] border px-2.5 py-1.5 text-[12.5px] focus:border-[#07c160] placeholder:text-[var(--wx-muted)] ${
          secret ? "pr-11" : ""
        }`}
      />
      {secret && (
        <button
          type="button"
          onClick={() => setShow((s) => !s)}
          className="absolute right-1.5 text-[11px] text-[var(--wx-muted)] hover:opacity-80"
        >
          {show ? "隐藏" : "显示"}
        </button>
      )}
    </div>
  );
}

function SmallInput({
  value,
  onChange,
  width = "w-20",
  placeholder,
}: {
  value: string;
  onChange: (v: string) => void;
  width?: string;
  placeholder?: string;
}) {
  return (
    <input
      value={value}
      placeholder={placeholder}
      onChange={(e) => onChange(e.target.value)}
      style={textInputStyle}
      className={`${width} rounded-[4px] border px-2 py-1 text-center text-[12.5px] focus:border-[#07c160]`}
    />
  );
}

type TestState = { loading: boolean; ok?: boolean; text?: string };

export default function SettingsView({ onBack }: { onBack: () => void }) {
  const [cat, setCat] = useState<Category>("model");
  const [form, setForm] = useState<FormState>(DEFAULT_FORM);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [saveMsg, setSaveMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [chatTest, setChatTest] = useState<TestState>({ loading: false });
  const [embedTest, setEmbedTest] = useState<TestState>({ loading: false });

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    const load = async () => {
      try {
        const v: ConfigView = await getConfig();
        if (!cancelled) setForm({ ...DEFAULT_FORM, ...v });
      } catch {
        /* defaults */
      } finally {
        if (!cancelled) setLoading(false);
      }
    };
    void load();
    listenConfigChanged(() => void load())
      .then((u) => {
        if (cancelled) u();
        else unlisten = u;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, []);

  function set<K extends keyof ConfigView>(k: K, v: string) {
    setForm((f) => ({ ...f, [k]: v }));
  }

  async function runTest(kind: "chat" | "embed") {
    const setter = kind === "chat" ? setChatTest : setEmbedTest;
    setter({ loading: true });
    try {
      const text = await testConnection(kind, { ...form } as ConfigInput);
      setter({ loading: false, ok: true, text });
    } catch (e) {
      setter({ loading: false, ok: false, text: String(e) });
    }
  }

  async function handleSave() {
    setSaving(true);
    setSaveMsg(null);
    try {
      await saveConfig({ ...form } as ConfigInput);
      setSaveMsg({ ok: true, text: "已保存" });
    } catch (e) {
      setSaveMsg({ ok: false, text: String(e) });
    } finally {
      setSaving(false);
    }
  }

  const menu: { id: Category; label: string; icon: IconKind }[] = [
    { id: "model", label: "模型接口", icon: "model" },
    { id: "general", label: "通用", icon: "gear" },
    { id: "logs", label: "运行日志", icon: "logs" },
    { id: "about", label: "关于", icon: "info" },
  ];

  return (
    <div
      className="flex h-full w-full flex-col text-[var(--wx-text)]"
      style={{ background: "var(--wx-chat)" }}
    >
      <div className="flex min-h-0 flex-1">
        {/* Left menu */}
        <aside
          className="flex w-[176px] shrink-0 flex-col pt-3 select-none"
          style={{ background: "var(--wx-menu-bg)" }}
        >
          {menu.map((m) => {
            const active = cat === m.id;
            return (
              <button
                key={m.id}
                type="button"
                onClick={() => setCat(m.id)}
                className={`flex items-center gap-2.5 px-4 py-3 text-[13.5px] transition ${
                  active
                    ? "bg-[#07c160] text-white"
                    : "text-[var(--wx-subtext)] hover:bg-black/5"
                }`}
              >
                <MenuIcon kind={m.icon} />
                <span>{m.label}</span>
              </button>
            );
          })}
        </aside>

        {/* Right pane */}
        <div className="relative flex min-w-0 flex-1 flex-col">
          {cat === "logs" ? (
            <div className="min-h-0 flex-1">
              <LogViewer />
            </div>
          ) : (
          <div className="slim-scroll flex-1 overflow-y-auto px-8 pt-4 pb-24">
            {loading ? (
              <div className="py-20 text-center text-xs text-[var(--wx-muted)]">正在加载…</div>
            ) : cat === "model" ? (
              <>
                <GroupTitle>聊天模型</GroupTitle>
                <Row label="Base URL" desc="OpenAI 兼容接口地址（/chat/completions）">
                  <WideInput value={form.chat_base_url} onChange={(v) => set("chat_base_url", v)} placeholder="https://api.openai.com/v1" />
                </Row>
                <Row label="API Key">
                  <WideInput secret value={form.chat_api_key} onChange={(v) => set("chat_api_key", v)} placeholder="sk-..." />
                </Row>
                <Row label="模型与温度">
                  <div className="flex items-center gap-2">
                    <WideInput value={form.chat_model} onChange={(v) => set("chat_model", v)} placeholder="模型名" />
                    <SmallInput value={form.chat_temperature} onChange={(v) => set("chat_temperature", v)} width="w-16" placeholder="0.9" />
                  </div>
                </Row>
                <Row label="连接测试" desc="验证当前填写的聊天接口能否正常响应" last>
                  <PillButton disabled={chatTest.loading} onClick={() => void runTest("chat")}>
                    {chatTest.loading ? "测试中…" : "测试连接"}
                  </PillButton>
                </Row>
                {chatTest.text && (
                  <div className={`py-1.5 text-xs break-words ${chatTest.ok ? "text-[#07c160]" : "text-[#e64340]"}`}>
                    {chatTest.text}
                  </div>
                )}

                <div className="mt-5">
                  <GroupTitle>记忆 Embedding（必填）</GroupTitle>
                </div>
                <Row label="Base URL" desc="用于语义记忆的 /embeddings 接口地址">
                  <WideInput value={form.embed_base_url} onChange={(v) => set("embed_base_url", v)} placeholder="https://api.siliconflow.cn/v1" />
                </Row>
                <Row label="API Key">
                  <WideInput secret value={form.embed_api_key} onChange={(v) => set("embed_api_key", v)} placeholder="sk-..." />
                </Row>
                <Row label="模型名">
                  <WideInput value={form.embed_model} onChange={(v) => set("embed_model", v)} placeholder="BAAI/bge-m3" />
                </Row>
                <Row label="连接测试" last>
                  <PillButton disabled={embedTest.loading} onClick={() => void runTest("embed")}>
                    {embedTest.loading ? "测试中…" : "测试连接"}
                  </PillButton>
                </Row>
                {embedTest.text && (
                  <div className={`py-1.5 text-xs break-words ${embedTest.ok ? "text-[#07c160]" : "text-[#e64340]"}`}>
                    {embedTest.text}
                  </div>
                )}
              </>
            ) : cat === "general" ? (
              <>
                <GroupTitle>自主生活</GroupTitle>
                <Row
                  label="开启自主生活"
                  desc="空闲时它按兴趣联网查真实资料、记笔记、写日记"
                >
                  <Switch
                    on={form.autonomy_enabled === "1"}
                    onChange={(v) => set("autonomy_enabled", v ? "1" : "0")}
                  />
                </Row>
                <Row
                  label="每日自主活动额度"
                  desc={`已用预算估算值记在本地；设为 0 则今天不再自主探索`}
                >
                  <div className="flex items-center gap-1.5 text-xs text-[var(--wx-muted)]">
                    <SmallInput
                      value={form.daily_token_budget}
                      onChange={(v) => set("daily_token_budget", v)}
                      width="w-24"
                    />
                    <span>token 上限</span>
                  </div>
                </Row>
                <Row label="兴趣清单" desc="多个话题用逗号分隔，它自己也会通过工具往里加" last>
                  <WideInput value={form.interests} onChange={(v) => set("interests", v)} placeholder="例如：数码科技, 足球" />
                </Row>

                <div className="mt-5">
                  <GroupTitle>对话节奏</GroupTitle>
                </div>
                <Row label="回话静默窗口（秒）" desc="你停顿满这么久才判断要不要接话；你还在打字会自动顺延" last={false}>
                  <SmallInput value={form.quiet_seconds} onChange={(v) => set("quiet_seconds", v)} width="w-16" placeholder="3" />
                </Row>
                <Row label="最长攒话时间（秒）" desc="连续连发最多攒这么久，到点进入回复判断" last>
                  <SmallInput value={form.max_collect_seconds} onChange={(v) => set("max_collect_seconds", v)} width="w-16" placeholder="18" />
                </Row>

                <div className="mt-5">
                  <GroupTitle>主动消息与免打扰</GroupTitle>
                </div>
                <Row label="夜间免打扰" desc="这段时间不主动找你闲聊">
                  <div className="flex items-center gap-1.5 text-xs text-[var(--wx-muted)]">
                    <SmallInput value={form.night_start} onChange={(v) => set("night_start", v)} width="w-16" />
                    <span>至</span>
                    <SmallInput value={form.night_end} onChange={(v) => set("night_end", v)} width="w-16" />
                  </div>
                </Row>
                <Row label="主动消息最小间隔">
                  <div className="flex items-center gap-1.5 text-xs text-[var(--wx-muted)]">
                    <span>至少间隔</span>
                    <SmallInput value={form.min_interval} onChange={(v) => set("min_interval", v)} width="w-16" />
                    <span>分钟</span>
                  </div>
                </Row>
                <Row label="新消息 Toast 通知" desc="大肥鱼回复时弹 Windows 通知（多条合并为一条）">
                  <Switch on={form.msg_toast_enabled === "1"} onChange={(v) => set("msg_toast_enabled", v ? "1" : "0")} />
                </Row>
                <Row label="重要消息桌面通知" desc="到点提醒弹 Windows 通知" last>
                  <Switch on={form.toast_enabled === "1"} onChange={(v) => set("toast_enabled", v ? "1" : "0")} />
                </Row>

                <div className="mt-5">
                  <GroupTitle>自省模型（可选）</GroupTitle>
                </div>
                <Row label="模型名" desc="高频自省判断用的便宜模型，留空沿用聊天模型">
                  <WideInput value={form.reflect_model} onChange={(v) => set("reflect_model", v)} placeholder="留空沿用聊天模型" />
                </Row>
                <Row label="Base URL">
                  <WideInput value={form.reflect_base_url} onChange={(v) => set("reflect_base_url", v)} placeholder="留空沿用聊天 Base URL" />
                </Row>
                <Row label="API Key" last>
                  <WideInput secret value={form.reflect_api_key} onChange={(v) => set("reflect_api_key", v)} placeholder="留空沿用聊天 Key" />
                </Row>
              </>
            ) : (
              <>
                <GroupTitle>关于</GroupTitle>
                <Row label="应用名称" last>
                  <span className="text-xs text-[var(--wx-muted)]">大肥鱼 FatFish 0.1.0</span>
                </Row>
                <div className="mt-4">
                  <GroupTitle>存储与安全说明</GroupTitle>
                </div>
                <Row label="数据存储方式" desc="聊天记录、记忆和配置保存在本地 SQLite，便携目录 data\ 下">
                  <span />
                </Row>
                <Row label="密钥说明" desc="API Key 在本地数据库中明文保存，请勿把 data 目录分享给别人" last>
                  <span />
                </Row>
              </>
            )}
          </div>
          )}

          {/* Sticky save bar */}
          {cat !== "logs" && (
          <div
            className="absolute bottom-0 left-0 right-0 flex items-center justify-end gap-3 border-t px-6 py-2.5"
            style={{
              background: "var(--wx-header)",
              borderColor: "var(--wx-border)",
            }}
          >
            {saveMsg && (
              <span className={`mr-auto text-xs ${saveMsg.ok ? "text-[#07c160]" : "text-[#e64340]"}`}>
                {saveMsg.text}
              </span>
            )}
            <button
              type="button"
              onClick={onBack}
              className="rounded-[4px] border px-5 py-1.5 text-[13px] transition hover:opacity-80"
              style={{
                background: "var(--wx-btn-bg)",
                color: "var(--wx-text)",
                borderColor: "var(--wx-btn-border)",
              }}
            >
              关闭
            </button>
            <button
              type="button"
              onClick={() => void handleSave()}
              disabled={saving || loading}
              className="rounded-[4px] bg-[#07c160] px-6 py-1.5 text-[13px] font-medium text-white transition hover:bg-[#06ad56] disabled:opacity-50"
            >
              {saving ? "保存中…" : "保存"}
            </button>
          </div>
          )}
        </div>
      </div>
    </div>
  );
}
