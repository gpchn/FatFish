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

function Badge({ text, tone }: { text: string; tone: "req" | "opt" }) {
  return (
    <span
      className={`ml-2 rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
        tone === "req"
          ? "bg-amber-400/15 text-amber-300"
          : "bg-slate-500/15 text-slate-400"
      }`}
    >
      {text}
    </span>
  );
}

function Field({
  label,
  value,
  onChange,
  placeholder,
  secret,
  type = "text",
}: {
  label: string;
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
      <span className="mb-1.5 block text-xs text-slate-400">{label}</span>
      <div className="relative">
        <input
          type={inputType}
          value={value}
          placeholder={placeholder}
          onChange={(e) => onChange(e.target.value)}
          spellCheck={false}
          className={`w-full rounded-xl border border-white/[0.07] bg-[#0e1726] px-3 py-2.5 text-[13px] text-slate-100 placeholder:text-slate-600 transition focus:border-teal-400/40 focus:ring-2 focus:ring-teal-400/10 focus:outline-none ${
            secret ? "pr-12" : ""
          }`}
        />
        {secret && (
          <button
            type="button"
            onClick={() => setShow((s) => !s)}
            className="absolute top-1/2 right-2 -translate-y-1/2 rounded-md px-2 py-1 text-[11px] text-slate-400 hover:bg-white/5 hover:text-slate-200"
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
  badge,
  desc,
  children,
}: {
  title: string;
  badge?: React.ReactNode;
  desc?: string;
  children: React.ReactNode;
}) {
  return (
    <section className="rounded-2xl border border-white/[0.06] bg-[#141f31]/80 p-4 shadow-sm">
      <div className="mb-3 flex items-center text-[13.5px] font-semibold text-slate-100">
        {title}
        {badge}
      </div>
      {desc && <p className="mb-3 -mt-1 text-xs leading-relaxed text-slate-400">{desc}</p>}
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
    <div className="pt-0.5">
      <button
        type="button"
        disabled={state.loading}
        onClick={onClick}
        className="flex w-full items-center justify-center gap-2 rounded-xl border border-teal-400/20 bg-teal-400/[0.06] px-3 py-2 text-xs font-medium text-teal-200 transition hover:bg-teal-400/15 disabled:opacity-50"
      >
        {state.loading && (
          <span className="h-3 w-3 animate-spin rounded-full border-2 border-teal-300/30 border-t-teal-300" />
        )}
        {state.loading ? "正在连接…" : label}
      </button>
      {state.text && (
        <div
          className={`mt-2 rounded-lg px-2.5 py-1.5 text-xs leading-relaxed break-words ${
            state.ok
              ? "bg-emerald-500/10 text-emerald-300"
              : "bg-rose-500/10 text-rose-200"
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
      setSaveMsg({ ok: true, text: "保存成功，马上回到大肥鱼身边～" });
      window.setTimeout(() => onBack(), 650);
    } catch (e) {
      setSaveMsg({ ok: false, text: String(e) });
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="app-bg flex h-full flex-col text-slate-100">
      <header className="glass flex items-center gap-3 border-b border-white/[0.06] px-3.5 py-3">
        <button
          onClick={onBack}
          aria-label="返回"
          className="flex h-8 w-8 items-center justify-center rounded-xl text-slate-300 transition hover:bg-white/10 hover:text-white"
        >
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <path d="M15 18l-6-6 6-6" />
          </svg>
        </button>
        <span className="text-[15px] font-semibold">设置</span>
        <span className="ml-auto text-[11px] text-slate-500">OpenAI 兼容接口</span>
      </header>

      <main className="slim-scroll flex-1 space-y-3.5 overflow-y-auto px-3.5 py-4">
        {loading ? (
          <div className="py-20 text-center text-xs text-slate-500">正在读取配置…</div>
        ) : (
          <>
            <Section
              title="聊天模型"
              badge={<Badge text="必填" tone="req" />}
              desc="大肥鱼的大脑，接口需兼容 OpenAI /chat/completions。"
            >
              <Field
                label="Base URL"
                value={form.chat_base_url}
                onChange={(v) => set("chat_base_url", v)}
                placeholder="https://api.openai.com/v1"
              />
              <Field
                label="API Key"
                secret
                value={form.chat_api_key}
                onChange={(v) => set("chat_api_key", v)}
                placeholder="sk-..."
              />
              <div className="grid grid-cols-[1fr_88px] gap-2.5">
                <Field
                  label="模型名"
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
                label="测试聊天连接"
                onClick={() => void runTest("chat")}
              />
            </Section>

            <Section
              title="记忆 Embedding"
              badge={<Badge text="必填" tone="req" />}
              desc="把对话向量化以实现语义记忆，不配置鱼会拒绝开口哦。"
            >
              <Field
                label="Base URL"
                value={form.embed_base_url}
                onChange={(v) => set("embed_base_url", v)}
                placeholder="https://api.siliconflow.cn/v1"
              />
              <Field
                label="API Key"
                secret
                value={form.embed_api_key}
                onChange={(v) => set("embed_api_key", v)}
                placeholder="sk-..."
              />
              <Field
                label="模型名"
                value={form.embed_model}
                onChange={(v) => set("embed_model", v)}
                placeholder="BAAI/bge-m3"
              />
              <TestButton
                state={embedTest}
                label="测试记忆连接"
                onClick={() => void runTest("embed")}
              />
            </Section>

            <Section
              title="主动行为"
              desc="决定它什么时候主动找你说话，以及怎么不打扰你。"
            >
              <div className="grid grid-cols-2 gap-2.5">
                <Field
                  label="夜间静默开始"
                  value={form.night_start}
                  onChange={(v) => set("night_start", v)}
                  placeholder="00:00"
                />
                <Field
                  label="夜间静默结束"
                  value={form.night_end}
                  onChange={(v) => set("night_end", v)}
                  placeholder="08:00"
                />
              </div>
              <Field
                label="主动消息最小间隔（分钟）"
                type="number"
                value={form.min_interval}
                onChange={(v) => set("min_interval", v)}
                placeholder="90"
              />
              <div className="flex items-center justify-between rounded-xl border border-white/[0.05] bg-[#0e1726] px-3 py-2.5">
                <div>
                  <div className="text-xs text-slate-200">重要消息弹系统通知</div>
                  <div className="mt-0.5 text-[11px] text-slate-500">任务汇报等重要事会发 Windows toast</div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.toast_enabled === "1"}
                  onClick={() =>
                    set("toast_enabled", form.toast_enabled === "1" ? "0" : "1")
                  }
                  className={`relative h-6 w-11 shrink-0 rounded-full transition ${
                    form.toast_enabled === "1" ? "bg-teal-500" : "bg-slate-600/60"
                  }`}
                >
                  <span
                    className={`absolute top-0.5 left-0.5 h-5 w-5 rounded-full bg-white shadow transition-transform ${
                      form.toast_enabled === "1" ? "translate-x-5" : "translate-x-0"
                    }`}
                  />
                </button>
              </div>
            </Section>

            <section className="rounded-2xl border border-white/[0.06] bg-[#141f31]/80">
              <button
                type="button"
                onClick={() => setShowReflect((s) => !s)}
                className="flex w-full items-center justify-between px-4 py-3 text-[13px] font-medium text-slate-200"
              >
                <span>
                  自省模型
                  <Badge text="可选 · 省钱" tone="opt" />
                </span>
                <span className="text-slate-500">{showReflect ? "收起 ▲" : "展开 ▼"}</span>
              </button>
              {showReflect && (
                <div className="space-y-3 border-t border-white/[0.05] px-4 pt-3 pb-4">
                  <p className="text-xs leading-relaxed text-slate-400">
                    高频判断"要不要主动说话"用的便宜小模型。不填则沿用聊天模型。
                  </p>
                  <Field
                    label="Base URL（留空沿用聊天）"
                    value={form.reflect_base_url}
                    onChange={(v) => set("reflect_base_url", v)}
                    placeholder="留空则使用聊天 Base URL"
                  />
                  <Field
                    label="API Key（留空沿用聊天）"
                    secret
                    value={form.reflect_api_key}
                    onChange={(v) => set("reflect_api_key", v)}
                    placeholder="留空则使用聊天 Key"
                  />
                  <Field
                    label="模型名"
                    value={form.reflect_model}
                    onChange={(v) => set("reflect_model", v)}
                    placeholder="Qwen/Qwen2.5-7B-Instruct"
                  />
                </div>
              )}
            </section>
          </>
        )}
      </main>

      <footer className="glass space-y-2.5 border-t border-white/[0.06] p-3.5">
        {saveMsg && (
          <div
            className={`rounded-xl px-3 py-2 text-xs leading-relaxed ${
              saveMsg.ok
                ? "bg-emerald-500/10 text-emerald-300"
                : "bg-rose-500/10 text-rose-200"
            }`}
          >
            {saveMsg.text}
          </div>
        )}
        <button
          onClick={() => void handleSave()}
          disabled={saving || loading}
          className="w-full rounded-xl bg-gradient-to-r from-teal-400 to-sky-500 py-2.5 text-sm font-semibold text-slate-950 shadow-lg shadow-teal-500/20 transition hover:brightness-110 disabled:opacity-40"
        >
          {saving ? "保存中…" : "保存设置"}
        </button>
      </footer>
    </div>
  );
}
