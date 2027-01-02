import { useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import avatarUrl from "../assets/avatar.png";
import ChatInfoPanel from "./ChatInfoPanel";
import {
  clearUserAvatar,
  getUserAvatar,
  handleWindowDragMouseDown,
  readSticker,
  saveUserAvatar,
} from "../lib/tauri";

export type DisplayRole = "user" | "assistant" | "tool" | "error";

export interface DisplayMsg {
  role: DisplayRole;
  content: string;
  ts?: number;
}

export type ThemeMode = "light" | "dark";

interface Props {
  messages: DisplayMsg[];
  typing: boolean;
  theme: ThemeMode;
  onToggleTheme: () => void;
  onSend: (text: string) => void;
  onTyping: (active: boolean) => void;
  onOpenSettings: () => void;
  onClearLocal: () => void;
}

const S = 1.7;

function SelfAvatar({ avatarUrl, onClick }: { avatarUrl: string; onClick?: () => void }) {
  return (
    <img
      src={avatarUrl}
      alt="我的头像"
      title="点击更换头像"
      draggable={false}
      onClick={onClick}
      className="h-10 w-10 shrink-0 cursor-pointer rounded-[5px] bg-white object-cover select-none"
    />
  );
}

function avatarMime(ext: string): string {
  const e = ext.toLowerCase();
  if (e === "gif") return "image/gif";
  if (e === "webp") return "image/webp";
  if (e === "jpg" || e === "jpeg") return "image/jpeg";
  return "image/png";
}

const PRESET_AVATARS = import.meta.glob(
  "../assets/user-avatar/*.{png,jpg,jpeg,gif,webp}",
  { eager: true, query: "?url", import: "default" }
) as Record<string, string>;

const PRESET_LIST = Object.entries(PRESET_AVATARS)
  .map(([path, url]) => ({ name: path.split("/").pop() ?? path, url }))
  .sort((a, b) => a.name.localeCompare(b.name));

const DEFAULT_AVATAR_URL =
  PRESET_LIST.find((p) => p.name === "user-avatar.jpg")?.url ?? PRESET_LIST[0]?.url ?? "";

function useUserAvatar() {
  const [url, setUrl] = useState(DEFAULT_AVATAR_URL);
  const [pickerOpen, setPickerOpen] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const replaceUrl = (next: string) => {
    setUrl((prev) => {
      if (prev.startsWith("blob:")) URL.revokeObjectURL(prev);
      return next;
    });
  };

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const data = await getUserAvatar();
        if (!alive) return;
        if (data && data.bytes.length > 0) {
          const blobUrl = URL.createObjectURL(
            new Blob([new Uint8Array(data.bytes)], { type: avatarMime(data.ext) })
          );
          replaceUrl(blobUrl);
          return;
        }
      } catch {
        /* ignore */
      }
      const saved = localStorage.getItem("wx-avatar-preset");
      const preset = PRESET_LIST.find((p) => p.name === saved);
      if (alive && preset) replaceUrl(preset.url);
    })();
    return () => {
      alive = false;
    };
  }, []);

  const openPicker = () => setPickerOpen(true);
  const closePicker = () => setPickerOpen(false);

  const pickPreset = async (name: string) => {
    const preset = PRESET_LIST.find((p) => p.name === name);
    if (!preset) return;
    localStorage.setItem("wx-avatar-preset", name);
    try {
      await clearUserAvatar();
    } catch {
      /* ignore */
    }
    replaceUrl(preset.url);
    setPickerOpen(false);
  };

  const onFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file || !file.type.startsWith("image/")) return;
    const ext = file.name.split(".").pop()?.toLowerCase() || "png";
    try {
      const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
      await saveUserAvatar(bytes, ext);
      localStorage.removeItem("wx-avatar-preset");
      replaceUrl(URL.createObjectURL(file));
      setPickerOpen(false);
    } catch {
      /* ignore */
    }
  };

  return {
    url,
    openPicker,
    closePicker,
    pickerOpen,
    presets: PRESET_LIST,
    pickPreset,
    inputRef,
    onFileChange,
  };
}

function RailButton({
  active,
  onClick,
  label,
  children,
}: {
  active?: boolean;
  onClick?: () => void;
  label: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-label={label}
      className={`flex h-9 w-9 items-center justify-center rounded-md transition hover:opacity-75 ${
        active ? "text-[#07c160]" : "text-[var(--wx-icon)]"
      }`}
    >
      {children}
    </button>
  );
}

const STICKER_PREFIX = "[[sticker:";

function parseSticker(content: string): string | null {
  if (content.startsWith(STICKER_PREFIX) && content.endsWith("]]")) {
    return content.slice(STICKER_PREFIX.length, -2) || null;
  }
  return null;
}

const stickerCache = new Map<string, Promise<string>>();

function loadStickerUrl(name: string): Promise<string> {
  let p = stickerCache.get(name);
  if (!p) {
    p = readSticker(name).then((bytes) => {
      const ext = name.split(".").pop()?.toLowerCase() ?? "";
      const mime =
        ext === "gif" ? "image/gif" :
        ext === "webp" ? "image/webp" :
        ext === "jpg" || ext === "jpeg" ? "image/jpeg" : "image/png";
      return URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: mime }));
    });
    p.catch(() => stickerCache.delete(name));
    stickerCache.set(name, p);
  }
  return p;
}

function StickerImage({ name }: { name: string }) {
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let alive = true;
    loadStickerUrl(name)
      .then((u) => {
        if (alive) setUrl(u);
      })
      .catch(() => {
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [name]);
  if (failed) {
    return <span className="text-xs text-[var(--wx-muted)]">[表情包加载失败: {name}]</span>;
  }
  if (!url) {
    return <span className="text-xs text-[var(--wx-muted)]">[表情包]</span>;
  }
  return (
    <img
      src={url}
      alt={name}
      draggable={false}
      className="max-h-36 max-w-36 rounded-[4px] object-contain select-none"
    />
  );
}

function Bubble({
  role,
  content,
  userAvatarUrl,
  onAvatarClick,
}: {
  role: DisplayRole;
  content: string;
  userAvatarUrl: string;
  onAvatarClick: () => void;
}) {
  const sticker = parseSticker(content);
  if (sticker && (role === "assistant" || role === "user")) {
    return (
      <div className="msg-in flex items-start justify-start gap-3 px-5">
        {role === "assistant" && (
          <img
            src={avatarUrl}
            alt="对方头像"
            draggable={false}
            className="h-10 w-10 shrink-0 rounded-[5px] bg-white object-cover select-none"
          />
        )}
        <StickerImage name={sticker} />
      </div>
    );
  }

  if (role === "tool" || role === "error") {
    return (
      <div className="flex justify-center px-10 py-0.5">
        <span
          className={`max-w-full rounded px-2 py-0.5 text-center text-[11px] leading-relaxed break-words ${
            role === "tool"
              ? "bg-[var(--wx-pill)] text-[var(--wx-muted)]"
              : "bg-[#e64340]/15 text-[#e64340]"
          }`}
        >
          {content}
        </span>
      </div>
    );
  }

  if (role === "user") {
    return (
      <div className="msg-in flex items-start justify-end gap-3 px-5">
        <div
          className="relative max-w-[62%] rounded-[5px] px-3 py-2 text-[14px] leading-[1.55] whitespace-pre-wrap break-words"
          style={{ background: "var(--wx-self-bubble)", color: "var(--wx-self-text)" }}
        >
          {content}
          <span
            className="absolute top-3.5 -right-[5px] h-0 w-0"
            style={{
              borderTop: "5px solid transparent",
              borderBottom: "5px solid transparent",
              borderLeft: "6px solid var(--wx-self-bubble)",
            }}
          />
        </div>
        <SelfAvatar avatarUrl={userAvatarUrl} onClick={onAvatarClick} />
      </div>
    );
  }

  return (
    <div className="msg-in flex items-start justify-start gap-3 px-5">
      <img
        src={avatarUrl}
        alt="对方头像"
        draggable={false}
        className="h-10 w-10 shrink-0 rounded-[5px] bg-white object-cover select-none"
      />
      <div
        className="relative max-w-[62%] rounded-[5px] px-3 py-2 text-[14px] leading-[1.55] whitespace-pre-wrap break-words"
        style={{
          background: "var(--wx-peer-bubble)",
          color: "var(--wx-peer-text)",
          border: "1px solid var(--wx-peer-border)",
        }}
      >
        {content}
        <span
          className="absolute top-3.5 -left-[5px] h-0 w-0"
          style={{
            borderTop: "5px solid transparent",
            borderBottom: "5px solid transparent",
            borderRight: "6px solid var(--wx-peer-bubble)",
          }}
        />
      </div>
    </div>
  );
}

function fmtTime(ts?: number): string {
  if (!ts) return "";
  const d = new Date(ts);
  const now = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (d.toDateString() === now.toDateString()) return `${hh}:${mm}`;
  const yest = new Date(now.getTime() - 86400000);
  if (d.toDateString() === yest.toDateString()) return `昨天 ${hh}:${mm}`;
  return `${d.getMonth() + 1}月${d.getDate()}日 ${hh}:${mm}`;
}

function fmtSessionTime(ts?: number): string {
  if (!ts) return "";
  const d = new Date(ts);
  const now = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (d.toDateString() === now.toDateString()) return `${hh}:${mm}`;
  const yest = new Date(now.getTime() - 86400000);
  if (d.toDateString() === yest.toDateString()) return `昨天 ${hh}:${mm}`;
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

export default function ChatView({
  messages,
  typing,
  theme,
  onToggleTheme,
  onSend,
  onTyping,
  onOpenSettings,
  onClearLocal,
}: Props) {
  const [input, setInput] = useState("");
  const {
    url: userAvatarUrl,
    openPicker: pickUserAvatar,
    closePicker,
    pickerOpen,
    presets: avatarPresets,
    pickPreset,
    inputRef: avatarInputRef,
    onFileChange: onAvatarFileChange,
  } = useUserAvatar();
  const [query, setQuery] = useState("");
  const [pinned, setPinned] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const w = getCurrentWindow();
    w.isMaximized().then(setMaximized).catch(() => {});
    const un = w.onResized(() => {
      w.isMaximized().then(setMaximized).catch(() => {});
    });
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  }, []);

  async function togglePin() {
    const w = getCurrentWindow();
    const next = !pinned;
    try {
      await w.setAlwaysOnTop(next);
      setPinned(next);
    } catch {
      /* ignore */
    }
  }

  async function toggleMax() {
    const w = getCurrentWindow();
    try {
      await w.toggleMaximize();
      const m = await w.isMaximized();
      setMaximized(m);
    } catch {
      /* ignore */
    }
  }
  const taRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages, typing]);

  useEffect(() => {
    const ta = taRef.current;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${Math.min(Math.max(ta.scrollHeight, 22), 90)}px`;
  }, [input]);

  const lastMsg = messages.length > 0 ? messages[messages.length - 1] : undefined;
  const preview = useMemo(() => {
    if (!lastMsg) return "";
    if (parseSticker(lastMsg.content)) return "[表情包]";
    return lastMsg.content.replace(/\s+/g, " ").slice(0, 22);
  }, [lastMsg]);

  const [infoOpen, setInfoOpen] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");

  const visibleMessages = useMemo(() => {
    const q = searchQuery.trim();
    if (!searchOpen || !q) return messages;
    return messages.filter((m) => m.content.includes(q));
  }, [messages, searchOpen, searchQuery]);

  function handleSend() {
    const t = input.trim();
    if (!t) return;
    setInput("");
    onTyping(false);
    onSend(t);
  }

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  }

  const showSession = query.trim() === "" || "大肥鱼".includes(query.trim());

  return (
    <div
      className="flex h-full w-full flex-col overflow-hidden text-[var(--wx-text)]"
      style={{ background: "var(--wx-chat)" }}
    >
      {/* 0. Custom frameless window bar (pin / minimize / maximize / close) */}
      <div
        onMouseDown={handleWindowDragMouseDown}
        className="flex h-[30px] shrink-0 items-center justify-between pl-3 pr-0 select-none"
        style={{ background: "var(--wx-chat)" }}
      >
        <span className="text-[11px] text-[var(--wx-muted)]">
          {""}
        </span>
        <div className="flex h-full items-center">
          <button
            type="button"
            onClick={() => void togglePin()}
            title={pinned ? "取消窗口置顶" : "窗口置顶"}
            aria-label="窗口置顶"
            className={`flex h-full w-11 items-center justify-center transition ${
              pinned ? "text-[#07c160]" : "text-[var(--wx-icon)] hover:bg-black/10"
            }`}
          >
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="M12 17v5" />
              <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1v4.76z" />
            </svg>
          </button>
          <button
            type="button"
            onClick={() => void getCurrentWindow().minimize()}
            title="最小化"
            aria-label="最小化"
            className="flex h-full w-11 items-center justify-center text-[var(--wx-icon)] transition hover:bg-black/10"
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
              <line x1="5" y1="12" x2="19" y2="12" />
            </svg>
          </button>
          <button
            type="button"
            onClick={() => void toggleMax()}
            title={maximized ? "向下还原" : "最大化"}
            aria-label="最大化"
            className="flex h-full w-11 items-center justify-center text-[var(--wx-icon)] transition hover:bg-black/10"
          >
            {maximized ? (
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6">
                <rect x="7" y="7" width="12" height="12" rx="1" />
                <path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1" />
              </svg>
            ) : (
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6">
                <rect x="4.5" y="4.5" width="15" height="15" rx="1" />
              </svg>
            )}
          </button>
          <button
            type="button"
            onClick={() => void getCurrentWindow().close()}
            title="关闭到托盘"
            aria-label="关闭"
            className="flex h-full w-11 items-center justify-center text-[var(--wx-icon)] transition hover:bg-[#e81123] hover:text-white"
          >
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
              <line x1="5" y1="5" x2="19" y2="19" />
              <line x1="19" y1="5" x2="5" y2="19" />
            </svg>
          </button>
        </div>
      </div>

      <div className="flex min-h-0 flex-1">
      {/* 1. Far-left rail */}
      <aside
        className="flex w-[56px] shrink-0 flex-col items-center justify-between py-4 select-none"
        style={{ background: "var(--wx-rail)" }}
      >
        <div className="flex flex-col items-center">
          <img
            src={userAvatarUrl}
            alt="我的头像"
            title="点击更换头像"
            onClick={pickUserAvatar}
            className="mb-4 h-10 w-10 cursor-pointer rounded-[5px] bg-white object-cover shadow-sm"
          />
          <input
            ref={avatarInputRef}
            type="file"
            accept="image/png,image/jpeg,image/gif,image/webp"
            className="hidden"
            onChange={(e) => void onAvatarFileChange(e)}
          />
          <div className="flex flex-col items-center gap-3">
            {/* 1. Single solid green WeChat bubble */}
            <RailButton active label="聊天">
              <svg width="25" height="25" viewBox="0 0 24 24" fill="currentColor">
                <path d="M11.5 3.5c-4.97 0-9 3.25-9 7.25 0 2.2 1.16 4.16 2.98 5.47L3.8 19.5l3.62-1.62c1.28.42 2.65.64 4.08.64 4.97 0 9-3.26 9-7.27s-4.03-7.75-9-7.75z" />
              </svg>
            </RailButton>

            {/* 2. Single person outline + two horizontal lines */}
            <RailButton label="通讯录">
              <svg width="25" height="25" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.45" strokeLinecap="round" strokeLinejoin="round">
                <circle cx="9.5" cy="8" r="3.2" />
                <path d="M3.2 19.5C3.4 15.7 5.9 13.8 9.5 13.8C13.1 13.8 15.6 15.7 15.8 19.5Z" />
                <line x1="18" y1="9.5" x2="22" y2="9.5" />
                <line x1="18" y1="13" x2="22" y2="13" />
              </svg>
            </RailButton>

            {/* 3. Isometric cube outline */}
            <RailButton label="收藏">
              <svg width="25" height="25" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.45" strokeLinecap="round" strokeLinejoin="round">
                <path d="M12 2.8 20.5 7.5v9L12 21.2 3.5 16.5v-9L12 2.8z" />
                <polyline points="3.6 7.6 12 12.2 20.4 7.6" />
                <line x1="12" y1="12.2" x2="12" y2="21.1" />
              </svg>
            </RailButton>

            {/* 4. Compass circle with diagonal needle */}
            <RailButton label="发现">
              <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.45" strokeLinecap="round" strokeLinejoin="round">
                <circle cx="12" cy="12" r="9" />
                <line x1="8.6" y1="15.4" x2="15.4" y2="8.6" />
              </svg>
            </RailButton>
          </div>
        </div>

        <div className="flex flex-col items-center gap-1.5">
          <RailButton onClick={onToggleTheme} label={theme === "dark" ? "切换浅色模式" : "切换深色模式"}>
            {theme === "dark" ? (
              <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                <circle cx="12" cy="12" r="4.5" />
                <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
              </svg>
            ) : (
              <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />
              </svg>
            )}
          </RailButton>
          <RailButton label="手机联动">
            <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
              <rect x="6" y="2.5" width="12" height="19" rx="2" />
              <line x1="10" y1="18.5" x2="14" y2="18.5" />
            </svg>
          </RailButton>
          <RailButton onClick={onOpenSettings} label="菜单与设置">
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round">
              <line x1="4" y1="7" x2="20" y2="7" />
              <line x1="4" y1="12" x2="20" y2="12" />
              <line x1="4" y1="17" x2="20" y2="17" />
            </svg>
          </RailButton>
        </div>
      </aside>

      {/* 2. Session list column */}
      <aside
        className="flex w-[236px] shrink-0 flex-col select-none"
        style={{ background: "var(--wx-list)" }}
      >
        <div className="flex items-center gap-2 px-3 pt-3.5 pb-2.5">
          <div
            className="flex h-8 flex-1 items-center gap-1.5 rounded-[5px] border px-2.5"
            style={{
              background: "var(--wx-search-bg)",
              borderColor: "var(--wx-border)",
            }}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--wx-muted)" strokeWidth="2" strokeLinecap="round">
              <circle cx="11" cy="11" r="7.5" />
              <path d="m20 20-3.8-3.8" />
            </svg>
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索"
              className="w-full bg-transparent text-[13px] text-[var(--wx-text)] placeholder:text-[var(--wx-muted)]"
            />
          </div>
          <button
            type="button"
            title="发起新聊天"
            aria-label="发起新聊天"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[5px] text-[var(--wx-icon)] hover:opacity-80"
          >
            <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="12" cy="12" r="9" />
              <line x1="12" y1="8" x2="12" y2="16" />
              <line x1="8" y1="12" x2="16" y2="12" />
            </svg>
          </button>
        </div>

        <div className="slim-scroll flex-1 overflow-y-auto">
          {showSession && (
            <div
              className="flex cursor-default items-center gap-3 px-3 py-3"
              style={{ background: "var(--wx-list-active)" }}
            >
              <img
                src={avatarUrl}
                alt="会话头像"
                className="h-10 w-10 shrink-0 rounded-[5px] bg-white object-cover"
              />
              <div className="min-w-0 flex-1">
                <div className="flex items-baseline justify-between gap-2">
                  <span className="truncate text-[14px] text-white">
                    {typing ? "正在输入…" : "大肥鱼"}
                  </span>
                  {lastMsg?.ts && (
                    <span className="shrink-0 text-[11px] text-white/85">
                      {fmtSessionTime(lastMsg.ts)}
                    </span>
                  )}
                </div>
                <div className="mt-0.5 truncate text-[12px] text-white/85">
                  {typing ? "对方正在输入…" : preview}
                </div>
              </div>
            </div>
          )}
        </div>
      </aside>

      {/* 3. Main chat pane + optional right info drawer */}
      <div className="flex min-w-0 flex-1" style={{ background: "var(--wx-chat)" }}>
      <div className="flex min-w-0 flex-1 flex-col">
        <header
          className="flex h-[48px] shrink-0 items-center justify-between px-5"
          style={{ background: "var(--wx-header)" }}
        >
          <div className="flex items-center text-[15px] font-medium text-[var(--wx-subtext)]">
            <span>{typing ? "对方正在输入…" : "大肥鱼"}</span>
          </div>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={onOpenSettings}
              title="聊天设置"
              className="flex h-8 items-center gap-0.5 rounded px-1.5 text-[var(--wx-icon)] hover:opacity-75"
            >
              <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                <path d="M21 11.5a8 8 0 0 1-11.6 7.1L4 20l1.4-5.4A8 8 0 1 1 21 11.5z" />
              </svg>
              <span className="text-[10px]">▾</span>
            </button>
            <button type="button" title="语音通话（未开启）" className="flex h-8 w-8 items-center justify-center rounded text-[var(--wx-icon)] hover:opacity-75">
              <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                <path d="M22 16.9v3a2 2 0 0 1-2.2 2 19.8 19.8 0 0 1-8.6-3.1 19.5 19.5 0 0 1-6-6A19.8 19.8 0 0 1 2.1 4.2 2 2 0 0 1 4.1 2h3a2 2 0 0 1 2 1.7c.1 1 .4 2 .7 2.9a2 2 0 0 1-.5 2.1L8.1 9.9a16 16 0 0 0 6 6l1.2-1.2a2 2 0 0 1 2.1-.5c.9.3 1.9.6 2.9.7a2 2 0 0 1 1.7 2z" />
              </svg>
            </button>
            <button
              type="button"
              onClick={() => setInfoOpen((v) => !v)}
              title="聊天信息"
              aria-label="聊天信息"
              className="flex h-8 w-9 items-center justify-center rounded text-[var(--wx-icon)] hover:opacity-75"
            >
              <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor">
                <circle cx="5" cy="12" r="1.7" />
                <circle cx="12" cy="12" r="1.7" />
                <circle cx="19" cy="12" r="1.7" />
              </svg>
            </button>
          </div>
        </header>

        <main ref={scrollRef} className="slim-scroll flex-1 space-y-4 overflow-y-auto py-4">
          {visibleMessages.length === 0 && searchOpen && searchQuery.trim() !== "" && (
            <div className="mt-24 text-center text-xs text-[var(--wx-time)]">
              没有找到相关聊天内容
            </div>
          )}

          {visibleMessages.map((m, i) => {
            const prevTs = i > 0 ? visibleMessages[i - 1].ts : undefined;
            const showTime =
              !!m.ts && (i === 0 || !prevTs || m.ts - prevTs > 5 * 60 * 1000);
            return (
              <div key={`${i}-${m.role}`} className="space-y-4">
                {showTime && (
                  <div className="text-center text-[12px] text-[var(--wx-time)]">{fmtTime(m.ts)}</div>
                )}
                <Bubble
                  role={m.role}
                  content={m.content}
                  userAvatarUrl={userAvatarUrl}
                  onAvatarClick={pickUserAvatar}
                />
              </div>
            );
          })}
        </main>

        {/* Bottom composer: bordered rounded box like screenshot */}
        <footer className="shrink-0 px-3 pb-2.5">
          <div
            className="flex h-[138px] flex-col justify-between rounded-[6px] border p-2.5"
            style={{
              background: "var(--wx-input-bg)",
              borderColor: "var(--wx-input-border)",
            }}
          >
            <textarea
              ref={taRef}
              value={input}
              onChange={(e) => {
                setInput(e.target.value);
                onTyping(e.target.value.trim() !== "");
              }}
              onKeyDown={onKeyDown}
              rows={2}
              style={{ caretColor: "#07c160" }}
              className="slim-scroll flex-1 resize-none bg-transparent px-1 text-[14px] leading-[1.5] text-[var(--wx-text)]"
            />

            <div className="flex items-center justify-between">
              <div className="flex items-center gap-3 text-[var(--wx-icon)]">
                <button type="button" title="表情" className="hover:opacity-75">
                  <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                    <circle cx="12" cy="12" r="9" />
                    <path d="M8.5 14s1.2 1.5 3.5 1.5 3.5-1.5 3.5-1.5" />
                    <circle cx="9" cy="9.5" r="0.8" fill="currentColor" />
                    <circle cx="15" cy="9.5" r="0.8" fill="currentColor" />
                  </svg>
                </button>
                <button type="button" title="收藏/小程序" className="hover:opacity-75">
                  <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                    <path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z" />
                    <polyline points="3.27 6.96 12 12.01 20.73 6.96" />
                    <line x1="12" y1="22.08" x2="12" y2="12" />
                  </svg>
                </button>
                <button type="button" title="文件" className="hover:opacity-75">
                  <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                    <path d="M3 8a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8z" />
                  </svg>
                </button>
                <button type="button" title="截图" className="flex items-center gap-0.5 hover:opacity-75">
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                    <circle cx="6" cy="6" r="3" />
                    <circle cx="6" cy="18" r="3" />
                    <line x1="20" y1="4" x2="8.12" y2="15.88" />
                    <line x1="14.47" y1="14.48" x2="20" y2="20" />
                    <line x1="8.12" y1="8.12" x2="12" y2="12" />
                  </svg>
                  <span className="text-[10px]">▾</span>
                </button>
                <button type="button" title="语音输入（未开启）" className="hover:opacity-75">
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S} strokeLinecap="round" strokeLinejoin="round">
                    <rect x="9" y="2" width="6" height="12" rx="3" />
                    <path d="M5 10a7 7 0 0 0 14 0M12 17v5" />
                  </svg>
                </button>
              </div>

              <div className="flex items-center gap-2.5">
                <button type="button" title="快捷输入" className="text-[var(--wx-icon)] hover:opacity-75">
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={S}>
                    <circle cx="12" cy="12" r="8.5" />
                    <circle cx="12" cy="12" r="2.5" />
                  </svg>
                </button>
                <button
                  onClick={handleSend}
                  disabled={!input.trim()}
                  className="rounded-[4px] px-4 py-1.5 text-[13px] transition disabled:cursor-not-allowed"
                  style={
                    !input.trim()
                      ? {
                          background: "var(--wx-send-idle-bg)",
                          color: "var(--wx-send-idle-text)",
                        }
                      : { background: "#07c160", color: "#ffffff" }
                  }
                >
                  发送
                </button>
              </div>
            </div>
          </div>
        </footer>
      </div>
      {infoOpen && (
        <ChatInfoPanel
          searchOpen={searchOpen}
          onToggleSearch={() => {
            setSearchOpen((v) => {
              if (v) setSearchQuery("");
              return !v;
            });
          }}
          searchQuery={searchQuery}
          onSearchChange={setSearchQuery}
          onCleared={onClearLocal}
        />
      )}
      </div>
      </div>

      {pickerOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/40"
          onClick={closePicker}
        >
          <div
            className="w-[360px] max-w-[90vw] rounded-lg border p-4 shadow-xl"
            style={{ background: "var(--wx-chat)", borderColor: "var(--wx-border)" }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="mb-3 flex items-center justify-between">
              <span className="text-[14px] font-medium text-[var(--wx-text)]">更换头像</span>
              <button
                type="button"
                onClick={closePicker}
                className="text-[12px] text-[var(--wx-muted)] hover:opacity-75"
              >
                关闭
              </button>
            </div>
            <div className="grid max-h-[240px] grid-cols-4 gap-3 overflow-y-auto">
              {avatarPresets.map((p) => (
                <button
                  key={p.name}
                  type="button"
                  title={p.name}
                  onClick={() => void pickPreset(p.name)}
                  className="h-16 w-16 overflow-hidden rounded-[6px] border-2 transition hover:opacity-85"
                  style={{ borderColor: p.url === userAvatarUrl ? "#07c160" : "transparent" }}
                >
                  <img
                    src={p.url}
                    alt={p.name}
                    draggable={false}
                    className="h-full w-full object-cover"
                  />
                </button>
              ))}
            </div>
            <div className="mt-4 flex items-center justify-between">
              <button
                type="button"
                onClick={() => avatarInputRef.current?.click()}
                className="rounded-[5px] bg-[#07c160] px-4 py-1.5 text-[13px] text-white hover:bg-[#06ad56]"
              >
                上传自定义图片
              </button>
              <span className="text-[11px] text-[var(--wx-muted)]">
                支持 png/jpg/gif/webp，≤5MB
              </span>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
