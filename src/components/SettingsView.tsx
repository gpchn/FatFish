import { useEffect, useState } from "react";
import type { ConfigInput, ConfigView } from "../types";
import { getConfig, saveConfig, testConnection } from "../lib/tauri";

type FormState = Record<keyof ConfigView, string>;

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
};

function Field({
  label,
  required,
  value,
  onChange,
  placeholder,
  secret,
  type = "text",
}: {
  label: string;
  required?: boolean;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  secret?: boolean;
  type?: string;
}) {
  const [show, setShow] = useState(false);
  const inputType = secret ? (show ? "text" : "password") : type;
  return (
    <label className="block">
      <span className="mb-1 block text-xs text-[#555]">
        {label}
        {required && <span className="ml-1 text-[#e64340]">*</span>}
      </span>
      <div className="relative">
        <input
          type={inputType}
          value={value}
          placeholder={placeholder}
          onChange={(e) => onChange(e.target.value)}
          spellCheck={false}
          className={`w-full rounded-[4px] border border-[#d9d9d9] bg-white px-2.5 py-1.5 text-[13px] text-[#191919] placeholder:text-[#b5b5b5] focus:border-[#07c160] focus:outline-none ${
            secret ? "pr-12" : ""
          }`}
        />
        {secret && (
          <button
            type="button"
            onClick={() => setShow((s) => !s)}
            className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded px-1.5 py-0.5 text-[11px] text-[#888] hover:bg-black/5"
          >
            {show ? "隐藏" : "显示"}
          </button>
        )}
      </div>
    </label>
  );
}

function Section({
  title,
  desc,
  children,
}: {
  title: string;
  desc?: string;
  children: React.ReactNode;
}) {
  return (
    <section className="rounded-[6px] border border-[#e8e8e8] bg-white p-4">
      <div className="mb-3 text-[13px] font-medium text-[#191919]">{title}</div>
      {desc && <p className="mb-3 -mt-1.5 text-xs leading-relaxed text-[#888]">{desc}</p>}
      <div className="space-y-3">{children}</div>
    </section>
  );
}

type TestState = { loading: boolean; ok?: boolean; text?: string };

function TestButton({
  state,
  label,
  onClick,
}: {
  state: TestState;
  label: string;
  onClick: () => void;
}) {
  return (
    <div>
      <button
        type="button"
        disabled={state.loading}
        onClick={onClick}
        className="rounded-[4px] border border-[#d9d9d9] bg-[#f7f7f7] px-3 py-1.5 text-xs text-[#333] transition hover:bg-[#efefef] disabled:opacity-50"
      >
        {state.loading ? "测试中…" : label}
      </button>
      {state.text && (
        <div
          className={`mt-2 text-xs leading-relaxed break-words ${
            state.ok ? "text-[#07c160]" : "text-[#e64340]"
          }`}
        >
          {state.text}
        </div>
      )}
    </div>
  );
}

export default function SettingsView({ onBack }: { onBack: () => void }) {
  const [form, setForm] = useState<FormState>(DEFAULT_FORM);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [saveMsg, setSaveMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [chatTest, setChatTest] = useState<TestState>({ loading: false });
  const [embedTest, setEmbedTest] = useState<TestState>({ loading: false });
  const [showReflect, setShowReflect] = useState(false);

  useEffect(() => {
    (async () => {
      try {
        const v: ConfigView = await getConfig();
        setForm({ ...DEFAULT_FORM, ...v });
        if (v.reflect_model?.trim()) setShowReflect(true);
      } catch {
        /* defaults */
      } finally {
        setLoading(false);
      }
    })();
  }, []);

  function set<K extends keyof ConfigView>(k: K, v: string) {
    setForm((f) => ({ ...f, [k]: v }));
  }

  function toInput(): ConfigInput {
    return { ...form };
  }

  async function runTest(kind: "chat" | "embed") {
    const setter = kind === "chat" ? setChatTest : setEmbedTest;
    setter({ loading: true });
    try {
      const text = await testConnection(kind, toInput());
      setter({ loading: false, ok: true, text });
    } catch (e) {
      setter({ loading: false, ok: false, text: String(e) });
    }
  }

  async function handleSave() {
    setSaving(true);
    setSaveMsg(null);
    try {
      await saveConfig(toInput());
      setSaveMsg({ ok: true, text: "已保存" });
      window.setTimeout(() => onBack(), 500);
    } catch (e) {
      setSaveMsg({ ok: false, text: String(e) });
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="flex h-full flex-col bg-[#f5f5f5] text-[#191919]">
      <header className="flex shrink-0 items-center gap-2 border-b border-[#e5e5e5] bg-[#f7f7f7] px-3 py-2.5">
        <button
          onClick={onBack}
          aria-label="返回"
          className="flex h-8 w-8 items-center justify-center rounded-[4px] text-[#333] hover:bg-black/[0.06]"
        >
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <path d="M15 18l-6-6 6-6" />
          </svg>
        </button>
        <span className="text-[15px] font-medium">设置</span>
      </header>

      <main className="slim-scroll flex-1 space-y-3 overflow-y-auto p-3.5">
        {loading ? (
          <div className="py-16 text-center text-xs text-[#999]">正在加载…</div>
        ) : (
          <>
            <Section title="聊天模型" desc="OpenAI 兼容接口（/chat/completions）">
              <Field
                label="Base URL"
                required
                value={form.chat_base_url}
                onChange={(v) => set("chat_base_url", v)}
                placeholder="https://api.openai.com/v1"
              />
              <Field
                label="API Key"
                required
                secret
                value={form.chat_api_key}
                onChange={(v) => set("chat_api_key", v)}
                placeholder="sk-..."
              />
              <div className="grid grid-cols-[1fr_84px] gap-2.5">
                <Field
                  label="模型名"
                  required
                  value={form.chat_model}
                  onChange={(v) => set("chat_model", v)}
                  placeholder="gpt-4o-mini / deepseek-chat"
                />
                <Field
                  label="温度"
                  value={form.chat_temperature}
                  onChange={(v) => set("chat_temperature", v)}
                  placeholder="0.9"
                />
              </div>
              <TestButton
                state={chatTest}
                label="测试连接"
                onClick={() => void runTest("chat")}
              />
            </Section>

            <Section
              title="记忆 Embedding"
              desc="用于语义记忆检索，接口需支持 /embeddings。"
            >
              <Field
                label="Base URL"
                required
                value={form.embed_base_url}
                onChange={(v) => set("embed_base_url", v)}
                placeholder="https://api.siliconflow.cn/v1"
              />
              <Field
                label="API Key"
                required
                secret
                value={form.embed_api_key}
                onChange={(v) => set("embed_api_key", v)}
                placeholder="sk-..."
              />
              <Field
                label="模型名"
                required
                value={form.embed_model}
                onChange={(v) => set("embed_model", v)}
                placeholder="BAAI/bge-m3"
              />
              <TestButton
                state={embedTest}
                label="测试连接"
                onClick={() => void runTest("embed")}
              />
            </Section>

            <Section title="主动消息">
              <div className="grid grid-cols-2 gap-2.5">
                <Field
                  label="夜间免打扰开始"
                  value={form.night_start}
                  onChange={(v) => set("night_start", v)}
                  placeholder="00:00"
                />
                <Field
                  label="夜间免打扰结束"
                  value={form.night_end}
                  onChange={(v) => set("night_end", v)}
                  placeholder="08:00"
                />
              </div>
              <Field
                label="最小间隔（分钟）"
                type="number"
                value={form.min_interval}
                onChange={(v) => set("min_interval", v)}
                placeholder="90"
              />
              <div className="flex items-center justify-between py-1">
                <span className="text-[13px] text-[#333]">重要消息桌面通知</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.toast_enabled === "1"}
                  onClick={() =>
                    set("toast_enabled", form.toast_enabled === "1" ? "0" : "1")
                  }
                  className={`relative h-5.5 w-10 rounded-full transition ${
                    form.toast_enabled === "1" ? "bg-[#07c160]" : "bg-[#cccccc]"
                  }`}
                >
                  <span
                    className={`absolute top-0.5 left-0.5 h-4.5 w-4.5 rounded-full bg-white shadow transition-transform ${
                      form.toast_enabled === "1" ? "translate-x-[18px]" : "translate-x-0"
                    }`}
                  />
                </button>
              </div>
            </Section>

            <section className="rounded-[6px] border border-[#e8e8e8] bg-white">
              <button
                type="button"
                onClick={() => setShowReflect((s) => !s)}
                className="flex w-full items-center justify-between px-4 py-3 text-[13px] text-[#333]"
              >
                <span>自省模型（可选）</span>
                <span className="text-xs text-[#999]">{showReflect ? "收起" : "展开"}</span>
              </button>
              {showReflect && (
                <div className="space-y-3 border-t border-[#eee] px-4 pt-3 pb-4">
                  <p className="text-xs text-[#888]">用于后台判断，不填则沿用聊天模型。</p>
                  <Field
                    label="Base URL"
                    value={form.reflect_base_url}
                    onChange={(v) => set("reflect_base_url", v)}
                    placeholder="留空则使用聊天 Base URL"
                  />
                  <Field
                    label="API Key"
                    secret
                    value={form.reflect_api_key}
                    onChange={(v) => set("reflect_api_key", v)}
                    placeholder="留空则使用聊天 Key"
                  />
                  <Field
                    label="模型名"
                    value={form.reflect_model}
                    onChange={(v) => set("reflect_model", v)}
                    placeholder="如 Qwen/Qwen2.5-7B-Instruct"
                  />
                </div>
              )}
            </section>
          </>
        )}
      </main>

      <footer className="border-t border-[#e5e5e5] bg-[#fafafa] px-4 py-3">
        {saveMsg && (
          <div
            className={`mb-2 text-xs ${
              saveMsg.ok ? "text-[#07c160]" : "text-[#e64340]"
            }`}
          >
            {saveMsg.text}
          </div>
        )}
        <button
          onClick={() => void handleSave()}
          disabled={saving || loading}
          className="w-full rounded-[4px] bg-[#07c160] py-2 text-[13px] font-medium text-white transition hover:bg-[#06ad56] disabled:opacity-50"
        >
          {saving ? "保存中…" : "保存"}
        </button>
      </footer>
    </div>
  );
}
