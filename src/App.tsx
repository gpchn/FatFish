import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import ChatView from "./components/ChatView";
import type { DisplayMsg, DisplayRole, ThemeMode } from "./components/ChatView";
import SettingsView from "./components/SettingsView";
import {
  listenBubble,
  listenAction,
  listenError,
  listenDone,
  sendMessage,
  listMessages,
  notifyWindowFocused,
  openSettingsWindow,
} from "./lib/tauri";
import type { MessageRow } from "./types";

interface QueuedItem {
  role: DisplayRole;
  content: string;
}

const IS_SETTINGS_WINDOW =
  new URLSearchParams(window.location.search).get("window") === "settings";

function naturalPauseMs(nextText: string): number {
  const chars = Array.from(nextText).length;
  return Math.min(3600, Math.max(700, 500 + chars * 110));
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function useThemeSync() {
  const [theme, setTheme] = useState<ThemeMode>(() =>
    localStorage.getItem("wx-theme") === "light" ? "light" : "dark"
  );
  useEffect(() => {
    const sync = () =>
      setTheme(localStorage.getItem("wx-theme") === "light" ? "light" : "dark");
    window.addEventListener("storage", sync);
    window.addEventListener("focus", sync);
    const timer = window.setInterval(sync, 1500);
    return () => {
      window.removeEventListener("storage", sync);
      window.removeEventListener("focus", sync);
      window.clearInterval(timer);
    };
  }, []);
  return theme;
}

function SettingsWindowRoot() {
  const theme = useThemeSync();
  const win = getCurrentWindow();
  return (
    <div className={`flex h-full flex-col ${theme === "dark" ? "wx-dark" : "wx-light"}`}>
      <div
        data-tauri-drag-region
        className="flex h-8 shrink-0 items-center justify-end pr-2 select-none"
        style={{ background: "var(--wx-chat)" }}
      >
        <button
          type="button"
          onClick={() => void win.hide()}
          title="关闭"
          aria-label="关闭"
          className="flex h-7 w-8 items-center justify-center rounded text-[var(--wx-icon)] transition hover:bg-black/20 hover:text-[var(--wx-text)]"
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
            <line x1="5" y1="5" x2="19" y2="19" />
            <line x1="19" y1="5" x2="5" y2="19" />
          </svg>
        </button>
      </div>
      <div className="min-h-0 flex-1">
        <SettingsView onBack={() => void win.hide()} />
      </div>
    </div>
  );
}

export default function App() {
  const [messages, setMessages] = useState<DisplayMsg[]>([]);
  const [busy, setBusy] = useState(false);
  const [typing, setTyping] = useState(false);
  const theme = useThemeSync();

  const [themeLocal, setThemeLocal] = useState<ThemeMode>(theme);
  useEffect(() => setThemeLocal(theme), [theme]);

  const queueRef = useRef<QueuedItem[]>([]);
  const doneRef = useRef(false);
  const runningTurnRef = useRef(false);
  const emittedInTurnRef = useRef(0);
  const busyRef = useRef(false);

  const toggleTheme = useCallback(() => {
    setThemeLocal((t) => {
      const next = t === "dark" ? "light" : "dark";
      localStorage.setItem("wx-theme", next);
      return next;
    });
  }, []);

  const pump = useCallback(() => {
    if (runningTurnRef.current) return;
    runningTurnRef.current = true;
    (async () => {
      try {
        while (true) {
          const item = queueRef.current[0];
          if (!item) {
            if (doneRef.current) {
              // Turn fully delivered.
              setTyping(false);
              busyRef.current = false;
              setBusy(false);
              emittedInTurnRef.current = 0;
              doneRef.current = false;
              break;
            }
            // Queue empty but turn still in progress:
            // Keep silent before the FIRST bubble (thinking); show typing AFTER first bubble.
            if (emittedInTurnRef.current > 0) {
              setTyping(true);
              await sleep(180);
              continue;
            }
            await sleep(120);
            continue;
          }

          // Non-bubble rows (tool summary / error) display immediately.
          if (item.role !== "assistant") {
            queueRef.current.shift();
            setTyping(false);
            setMessages((ms) => [...ms, { role: item.role, content: item.content, ts: Date.now() }]);
            continue;
          }

          if (emittedInTurnRef.current === 0) {
            // First bubble appears as soon as ready.
            queueRef.current.shift();
            setTyping(false);
            setMessages((ms) => [...ms, { role: "assistant", content: item.content, ts: Date.now() }]);
            emittedInTurnRef.current += 1;
            continue;
          }

          // Subsequent bubbles: natural typing pause scaled by next bubble length.
          const pause = naturalPauseMs(item.content);
          setTyping(true);
          await sleep(pause);
          setTyping(false);
          // Pop the bubble we peeked at (guard: still same first element).
          if (queueRef.current[0] === item) {
            queueRef.current.shift();
          }
          setMessages((ms) => [...ms, { role: "assistant", content: item.content, ts: Date.now() }]);
          emittedInTurnRef.current += 1;
        }
      } finally {
        runningTurnRef.current = false;
      }
    })();
  }, []);

  const enqueue = useCallback(
    (item: QueuedItem) => {
      queueRef.current.push(item);
      pump();
    },
    [pump]
  );

  useEffect(() => {
    if (IS_SETTINGS_WINDOW) return;
    let cancelled = false;
    const unsubs: Array<() => void> = [];

    (async () => {
      try {
        const initial: MessageRow[] = await listMessages(500);
        if (cancelled) return;
        setMessages(
          initial
            .filter((r) => r.role !== "error")
            .map((r) => ({
              role: (r.role === "tool" ? "tool" : r.role === "user" ? "user" : "assistant") as DisplayRole,
              content: r.content,
              ts: r.ts,
            }))
        );
      } catch {
        /* ignore */
      }

      const regs = await Promise.all([
        listenBubble((e) => {
          if (cancelled) return;
          enqueue({ role: "assistant", content: e.text });
        }),
        listenAction((e) => {
          if (cancelled) return;
          enqueue({ role: "tool", content: e.text });
        }),
        listenError((e) => {
          if (cancelled) return;
          queueRef.current.push({ role: "error", content: e.message });
          pump();
        }),
        listenDone(() => {
          if (cancelled) return;
          doneRef.current = true;
          pump();
        }),
      ]);
      if (cancelled) regs.forEach((f) => f());
      else unsubs.push(...regs);
    })();

    return () => {
      cancelled = true;
      unsubs.forEach((f) => f());
    };
  }, [enqueue, pump]);

  useEffect(() => {
    if (IS_SETTINGS_WINDOW) return;
    const onFocus = () => {
      notifyWindowFocused().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  const handleClearLocal = useCallback(() => {
    queueRef.current = [];
    doneRef.current = true;
    emittedInTurnRef.current = 0;
    setMessages([]);
    setTyping(false);
    setBusy(false);
    busyRef.current = false;
    pump();
  }, [pump]);

  const handleSend = useCallback(async (text: string) => {
    const t = text.trim();
    if (!t || busyRef.current) return;
    queueRef.current = [];
    doneRef.current = false;
    emittedInTurnRef.current = 0;
    busyRef.current = true;
    setBusy(true);
    setTyping(false);
    setMessages((ms) => [...ms, { role: "user", content: t, ts: Date.now() }]);
    pump();
    try {
      await sendMessage(t);
    } catch (e) {
      queueRef.current.push({ role: "error", content: String(e) });
      doneRef.current = true;
      pump();
    }
  }, [pump]);

  if (IS_SETTINGS_WINDOW) {
    return <SettingsWindowRoot />;
  }

  return (
    <div className={`h-full ${themeLocal === "dark" ? "wx-dark" : "wx-light"}`}>
      <ChatView
        messages={messages}
        busy={busy}
        typing={typing}
        theme={themeLocal}
        onToggleTheme={toggleTheme}
        onSend={(t) => void handleSend(t)}
        onOpenSettings={() => void openSettingsWindow()}
        onClearLocal={handleClearLocal}
      />
    </div>
  );
}
