import { useEffect, useState } from "react";
import type { ConfigInput, ConfigView } from "../types";
import { getConfig, saveConfig, testConnection } from "../lib/tauri";

type Props = {
  onBack: () => void;
  onSaved: () => void;
};

function Field(props: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  type?: string;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-xs font-medium text-slate-400">
        {props.label}
      </span>
      <input
        type={props.type ?? "text"}
        value={props.value}
        placeholder={props.placeholder}
        onChange={(e) => props.onChange(e.target.value)}
        className="w-full rounded-xl border border-slate-700/60 bg-slate-800/80 px-3 py-2 text-sm text-slate-100 placeholder:text-slate-500 focus:ring-2 focus:ring-cyan-500/50 focus:outline-none"
      />
    </label>
  );
}

export default function SettingsView(props: Props) {
  const [cfg, setCfg] = useState<ConfigInput>({
    chat_base_url: "",
    chat_api_key: "",
    chat_model: "",
    reflect_base_url: "",
    reflect_api_key: "",
    reflect_model: "",
    embed_base_url: "",
    embed_api_key: "",
    embed_model: "",
    chat_temperature: "0.9",
    night_start: "00:00",
    night_end: "08:00",
    min_interval: "90",
    toast_enabled: "1",
  });
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    (async () => {
      try {
        const v: ConfigView = await getConfig();
        setCfg({ ...v });
      } catch {
        /* defaults */
      }
    })();
  }, []);

  function set<K extends keyof ConfigInput>(k: K, v: string) {
    setCfg((c) => ({ ...c, [k]: v }));
  }

  function toastToggle(checked: boolean) {
    set("toast_enabled", checked ? "1" : "0");
  }

  async function handleSave() {
    try {
      await saveConfig(cfg);
      setMsg({ ok: true, text: "已保存" });
      window.setTimeout(() => props.onSaved(), 400);
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
  }

  async function handleTest(kind: "chat" | "embed") {
    setMsg(null);
    try {
      const res = await testConnection(kind, cfg);
      setMsg({ ok: true, text: res });
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
  }

  return (
    <div className="flex h-full flex-col bg-[#0b1928] text-slate-100">
      <header className="flex items-center gap-3 border-b border-slate-800 bg-slate-900/60 px-4 py-3">
        <button
          onClick={props.onBack}
          className="text-slate-400 transition hover:text-slate-100"
          aria-label="返回"
        >
          ←
        </button>
        <span className="font-bold tracking-wide">设置</span>
      </header>
      <main className="chat-scroll flex-1 overflow-y-auto px-4 py-4">
        <section className="mb-5">
          <h2 className="mb-2 text-sm font-semibold text-cyan-300">
            聊天模型（OpenAI 兼容）
          </h2>
          <div className="space-y-2">
            <Field
              label="Base URL"
              value={cfg.chat_base_url}
              onChange={(v) => set("chat_base_url", v)}
              placeholder="https://api.example.com/v1"
            />
            <Field
              label="API Key"
              value={cfg.chat_api_key}
              onChange={(v) => set("chat_api_key", v)}
              placeholder="sk-..."
              type="password"
            />
            <Field
              label="模型名"
              value={cfg.chat_model}
              onChange={(v) => set("chat_model", v)}
              placeholder="gpt-4o-mini"
            />
            <Field
              label="温度"
              value={cfg.chat_temperature ?? ""}
              onChange={(v) => set("chat_temperature", v)}
              placeholder="0.9"
            />
          </div>
        </section>

        <section className="mb-5">
          <h2 className="mb-2 text-sm font-semibold text-cyan-300">
            自省模型（可选，不填则使用聊天模型）
          </h2>
          <div className="space-y-2">
            <Field
              label="Base URL"
              value={cfg.reflect_base_url ?? ""}
              onChange={(v) => set("reflect_base_url", v)}
              placeholder="留空则使用聊天 Base URL"
            />
            <Field
              label="API Key"
              value={cfg.reflect_api_key ?? ""}
              onChange={(v) => set("reflect_api_key", v)}
              placeholder="留空则使用聊天 Key"
              type="password"
            />
            <Field
              label="模型名"
              value={cfg.reflect_model ?? ""}
              onChange={(v) => set("reflect_model", v)}
              placeholder="如 Qwen/Qwen2.5-7B-Instruct"
            />
          </div>
        </section>

        <section className="mb-5">
          <h2 className="mb-2 text-sm font-semibold text-cyan-300">
            记忆 Embedding（必填）
          </h2>
          <div className="space-y-2">
            <Field
              label="Base URL"
              value={cfg.embed_base_url}
              onChange={(v) => set("embed_base_url", v)}
              placeholder="https://api.example.com/v1"
            />
            <Field
              label="API Key"
              value={cfg.embed_api_key}
              onChange={(v) => set("embed_api_key", v)}
              placeholder="sk-..."
              type="password"
            />
            <Field
              label="模型名"
              value={cfg.embed_model}
              onChange={(v) => set("embed_model", v)}
              placeholder="BAAI/bge-m3"
            />
          </div>
        </section>

        <section className="mb-5">
          <h2 className="mb-2 text-sm font-semibold text-cyan-300">
            主动行为护栏
          </h2>
          <div className="space-y-2">
            <Field
              label="夜间静默开始（HH:MM）"
              value={cfg.night_start ?? ""}
              onChange={(v) => set("night_start", v)}
              placeholder="00:00"
            />
            <Field
              label="夜间静默结束（HH:MM）"
              value={cfg.night_end ?? ""}
              onChange={(v) => set("night_end", v)}
              placeholder="08:00"
            />
            <Field
              label="主动消息最小间隔（分钟）"
              value={cfg.min_interval ?? ""}
              onChange={(v) => set("min_interval", v)}
              placeholder="90"
            />
            <label className="flex items-center gap-2 rounded-xl bg-slate-800/60 px-3 py-2 text-sm">
              <input
                type="checkbox"
                checked={(cfg.toast_enabled ?? "1") === "1"}
                onChange={(e) => void toastToggle(e.target.checked)}
                className="h-4 w-4 accent-cyan-500"
              />
              <span>重要消息弹系统通知</span>
            </label>
          </div>
        </section>
      </main>
      <footer className="space-y-3 border-t border-slate-800 bg-slate-900/60 p-3">
        {msg && (
          <div
            className={`rounded-xl px-3 py-2 text-xs ${
              msg.ok
                ? "bg-emerald-900/40 text-emerald-300"
                : "bg-rose-900/40 text-rose-300"
            }`}
          >
            {msg.text}
          </div>
        )}
        <div className="flex gap-2">
          <button
            onClick={() => void handleTest("chat")}
            className="flex-1 rounded-xl border border-slate-600 px-3 py-2 text-xs text-slate-300 transition hover:bg-slate-700/50"
          >
            测试聊天
          </button>
          <button
            onClick={() => void handleTest("embed")}
            className="flex-1 rounded-xl border border-slate-600 px-3 py-2 text-xs text-slate-300 transition hover:bg-slate-700/50"
          >
            测试记忆
          </button>
          <button
            onClick={() => void handleSave()}
            className="flex-1 rounded-xl bg-cyan-500 px-3 py-2 text-xs font-semibold text-slate-900 transition hover:bg-cyan-400"
          >
            保存
          </button>
        </div>
      </footer>
    </div>
  );
}
