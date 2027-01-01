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
  notifyTyping,
  openSettingsWindow,
} from "./lib/tauri";
import type { MessageRow } from "./types";

interface QueuedItem {
  role: DisplayRole;
  content: string;
}

const IS_SETTINGS_WINDOW =
  new URLSearchParams(window.location.search).get("window") === "settings";

function typingDurationMs(text: string): number {
  const chars = Array.from(text).length;
  return Math.min(2800, Math.max(550, 260 + chars * 115));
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
  const busyRef = useRef(false);
  const inFlightRef = useRef<{ item: QueuedItem; startMs: number; durMs: number } | null>(null);
  // True when old turn's backend chat:done has not arrived yet and should be swallowed.
  const skipNextDoneRef = useRef(false);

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
            if (doneRef.current && !skipNextDoneRef.current) {
              setTyping(false);
              busyRef.current = false;
              setBusy(false);
              doneRef.current = false;
              break;
            }
            setTyping(false);
            await sleep(100);
            continue;
          }

          if (item.role !== "assistant") {
            queueRef.current.shift();
            setTyping(false);
            setMessages((ms) => [...ms, { role: item.role, content: item.content, ts: Date.now() }]);
            continue;
          }

          const dur = typingDurationMs(item.content);
          inFlightRef.current = { item, startMs: Date.now(), durMs: dur };
          setTyping(true);
          await sleep(dur);
          setTyping(false);
          inFlightRef.current = null;

          if (queueRef.current[0] === item) {
            queueRef.current.shift();
            setMessages((ms) => [...ms, { role: "assistant", content: item.content, ts: Date.now() }]);
          }
        }
      } finally {
        inFlightRef.current = null;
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
          if (skipNextDoneRef.current) return; // discard remaining bubbles of superseded turn
          enqueue({ role: "assistant", content: e.text });
        }),
        listenAction((e) => {
          if (cancelled) return;
          if (skipNextDoneRef.current) return;
          enqueue({ role: "tool", content: e.text });
        }),
        listenError((e) => {
          if (cancelled) return;
          queueRef.current.push({ role: "error", content: e.message });
          pump();
        }),
        listenDone(() => {
          if (cancelled) return;
          if (skipNextDoneRef.current) {
            // Old turn's done: consume it and keep collecting state for the new user burst.
            skipNextDoneRef.current = false;
            return;
          }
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

  const lastTypeSentRef = useRef(0);
  const handleTyping = useCallback(() => {
    const now = Date.now();
    if (now - lastTypeSentRef.current > 1200) {
      lastTypeSentRef.current = now;
      notifyTyping().catch(() => {});
    }
  }, []);

  const handleClearLocal = useCallback(() => {
    queueRef.current = [];
    doneRef.current = true;
    skipNextDoneRef.current = false;
    setMessages([]);
    setTyping(false);
    setBusy(false);
    busyRef.current = false;
    pump();
  }, [pump]);

  const handleSend = useCallback(
    async (text: string) => {
      const t = text.trim();
      if (!t) return;

      if (busyRef.current) {
        // Barge-in: decide by time-to-send whether in-flight bubble still goes out.
        const now = Date.now();
        const inf = inFlightRef.current;
        const remaining = inf ? inf.startMs + inf.durMs - now : 0;
        if (!doneRef.current) {
          // Old turn still generating -> its remaining bubbles and its done will be discarded.
          skipNextDoneRef.current = true;
        }
        // Keep only in-flight bubble if it is about to go out (<0.8s remaining); drop others.
        queueRef.current = queueRef.current.filter(
          (q) => inf && q === inf.item && remaining < 800
        );
        doneRef.current = false;
        setTyping(false);
        setMessages((ms) => [...ms, { role: "user", content: t, ts: Date.now() }]);
        pump();
      } else {
        queueRef.current = [];
        doneRef.current = false;
        skipNextDoneRef.current = false;
        busyRef.current = true;
        setBusy(true);
        setTyping(false);
        setMessages((ms) => [...ms, { role: "user", content: t, ts: Date.now() }]);
        pump();
      }

      try {
        await sendMessage(t);
      } catch (e) {
        queueRef.current.push({ role: "error", content: String(e) });
        doneRef.current = true;
        busyRef.current = false;
        setBusy(false);
        pump();
      }
    },
    [pump]
  );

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
        onTyping={handleTyping}
        onOpenSettings={() => void openSettingsWindow()}
        onClearLocal={handleClearLocal}
      />
    </div>
  );
}
