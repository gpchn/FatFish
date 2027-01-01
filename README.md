# 大肥鱼（FatFish）

一个基于 **Tauri 2 + Rust + React + TypeScript** 的 AI 角色扮演框架：傲娇毒舌、有记忆、有主动性的桌面伴侣（仅支持 Windows，不做桌宠 / Live2D）。

详细设计见 [`docs/DESIGN.md`](docs/DESIGN.md)。

## 功能

- **纯 Rust 大脑**：OpenAI 兼容 API（自填 Base URL / Key / 模型名），不内置密钥。
- **三层记忆**：SQLite 对话史 + LLM 自动提取事实表 + embedding 向量语义检索（embedding API 必填）。
- **主动性**：24/7 托盘常驻，随机间隔自省决定是否主动找你说话，可执行轻量任务（抓网页、搜索、写日记）。
- **多气泡拟人输出**：回复按短句拆成多个气泡依次发出，气泡之间显示"正在输入…"。

## 本地运行（开发模式）

要求：Windows 10/11（带 WebView2）、Rust 工具链（MSVC）、Node 18+。

```powershell
npm install
npm run tauri dev
```

> `npm run tauri dev` 会先启动 Vite（127.0.0.1:1420），再编译 Rust 并打开窗口。
> 首次编译 Rust 依赖较久（约 5–15 分钟）。
>
> **如果 crates.io 连不上（国内网络超时）**：在 `src-tauri/.cargo/config.toml` 配置镜像即可，例如：
> ```toml
> [source.crates-io]
> replace-with = 'rsproxy-sparse'
> [source.rsproxy-sparse]
> registry = "sparse+https://rsproxy.cn/index/"
> ```

## 打包

```powershell
npm run tauri build
```

## 数据与配置位置

便携模式：全部数据保存在 **exe 同级 `data\` 目录**：

- `data\fatfish.db` — SQLite（消息、事实、向量、配置与 API Key，明文存储）
- `data\persona.md` — 人格模板，可直接编辑调教性格
- `data\diary\` — 鱼写的日记（Markdown）

首次使用：打开右上角 ⚙ 设置，填写**聊天模型**和**记忆 Embedding（必填）**，可点测试按钮确认连通。
