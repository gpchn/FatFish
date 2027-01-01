import { useCallback, useEffect, useState } from "react";
import ChatView from "./components/ChatView";
import type { DisplayMsg, DisplayRole } from "./components/ChatView";
import SettingsView from "./components/SettingsView";
import {
  listenBubble,
  listenAction,
  listenError,
  listenTyping,
  listenDone,
  sendMessage,
  listMessages,
  notifyWindowFocused,
} from "./lib/tauri";
import type { MessageRow } from "./types";

export default function App() {
  const [view, setView] = useState<"chat" | "settings">("chat");
  const [messages, setMessages] = useState<DisplayMsg[]>([]);
  const [busy, setBusy] = useState(false);
  const [typing, setTyping] = useState(false);

  useEffect(() => {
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
            }))
        );
      } catch {
        /* ignore initial load failure */
      }

      const regs = await Promise.all([
        listenTyping((e) => {
          if (!cancelled) setTyping(e.typing);
        }),
        listenBubble((e) => {
          if (cancelled) return;
          setTyping(true);
          setMessages((ms) => [...ms, { role: "assistant", content: e.text }]);
        }),
        listenAction((e) => {
          if (!cancelled)
            setMessages((ms) => [...ms, { role: "tool", content: e.text }]);
        }),
        listenError((e) => {
          if (!cancelled)
            setMessages((ms) => [...ms, { role: "error", content: e.message }]);
        }),
        listenDone(() => {
          if (cancelled) return;
          setTyping(false);
          setBusy(false);
        }),
      ]);
      if (cancelled) {
        regs.forEach((f) => f());
      } else {
        unsubs.push(...regs);
      }
    })();

    return () => {
      cancelled = true;
      unsubs.forEach((f) => f());
    };
  }, []);

  useEffect(() => {
    const onFocus = () => {
      notifyWindowFocused().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  const handleSend = useCallback(async (text: string) => {
    const t = text.trim();
    if (!t) return;
    setBusy(true);
    setMessages((ms) => [...ms, { role: "user", content: t }]);
    try {
      await sendMessage(t);
    } catch (e) {
      setMessages((ms) => [...ms, { role: "error", content: String(e) }]);
      setBusy(false);
      setTyping(false);
    }
  }, []);

  return (
    <div className="h-full">
      {/* Keep ChatView mounted while in settings so draft & scroll survive. */}
      <div className={view === "chat" ? "h-full" : "hidden"}>
        <ChatView
          messages={messages}
          busy={busy}
          typing={typing}
          onSend={(t) => void handleSend(t)}
          onOpenSettings={() => setView("settings")}
        />
      </div>
      {view === "settings" && (
        <SettingsView onBack={() => setView("chat")} />
      )}
    </div>
  );
}
