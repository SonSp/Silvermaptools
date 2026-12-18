# SilverMapTools

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6?style=flat-square)](https://github.com/SonSp/Silvermaptools/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=flat-square)](LICENSE)
[![Build](https://img.shields.io/github/actions/workflow/status/SonSp/Silvermaptools/release.yml?branch=main&style=flat-square)](https://github.com/SonSp/Silvermaptools/actions)

一款面向《白银之城》（*Silver Palace*）的 **零注入、外部视觉识别** 桌面悬浮小地图伴侣。

将 **实时小地图视觉定位跟随** 与 **本地全收集数据包（BYOD）** 相结合，为单屏玩家提供 60FPS 丝滑悬浮小地图、不遮挡视野的外置侧边截图预览、31 项细粒度筛选以及画外最近点位边缘指引——无需频繁 `Alt+Tab` 切屏，也不接触任何游戏进程或内存。

---

## 界面预览

| 紧凑悬浮小地图（`5ms` 实时追踪） | 外置侧边独立预览窗（悬停不遮挡地图） |
| :---: | :---: |
| ![紧凑悬浮小地图](docs/images/preview-mini.png) | ![外置侧边预览窗](docs/images/preview-sidecard.png) |

| 展开大地图 & 31 项细粒度分类筛选 | 画外最近未完成点位边缘箭头指引 |
| :---: | :---: |
| ![31项细粒度筛选](docs/images/preview-filter.png) | ![画外边缘指引](docs/images/preview-guide.png) |

---

## 核心特性

- **零注入反作弊安全边界**：
  - 与游戏进程**绝对隔离**：无 DLL 注入、无内存读写、无渲染 Hook、无模拟键鼠输入、无底层全局钩子（`SetWindowsHookEx`）。
  - 仅通过 Windows 原生 **Windows Graphics Capture (WGC)** 只读捕获游戏窗口左上角小地图区域（与 OBS 窗口捕获同类系统接口），配合标准 `RegisterHotKey` 全局快捷键与独立置顶透明窗体渲染。
- **自研 60FPS Canvas 渲染引擎**：
  - 弃用重型 DOM 地图框架，采用视口裁剪 + `requestAnimationFrame` 60FPS 平滑插值渲染，支持 **上北下南** 与 **地图随视角旋转** 双模式。
- **纯 Rust 多尺度视觉定位（局部追踪 ~3–6ms）**：
  - 无外部 OpenCV C++ 依赖，20 Hz 实时识别位置与朝向；打开游戏大地图或菜单时自动暂停防漂移，回到游戏画面后自动恢复。
- **极简高效的交互体验**：
  - **悬停预览**：鼠标移到点位上，主窗体外侧自动停靠显示实机截图、奖励与密码/备注；
  - **左键固定**：固定侧边预览窗，可直接点击「标记为已收集」；
  - **右键秒勾**：右键任意点位直接切换「已收集 / 未收集」；
  - **画外指引**：当最近的未收集点位不在当前视野内时，画布内边缘自动显示带分类图标的金色指引箭头。
- **完整 31 项筛选 + 坊间流言同步**：
  - 完整支持 4 大类 31 个子分类开关、隐藏已收集、待确认点位开关，以及坊间流言的金色虚线范围框与同点多条流言列表。

---

## 快速开始（BYOD 本地数据包模式）

> 为尊重上游作者与游戏美术素材版权，本开源仓库**不包含**任何游戏底图、点位坐标或实机截图资源。

1. **下载本工具**：前往 [Releases](https://github.com/SonSp/Silvermaptools/releases) 下载最新 `SilverMapTools-windows-x64.exe`。
2. **准备本地数据包**：前往上游项目 **[Gucia Library · 白银之城全收集地图](https://github.com/Mercynuonuo/gucia-library-map)** 下载玩家包并解压到本地任意文件夹（需包含 `index.html`、`data.js`、`assets/map.webp`）。
3. **设置游戏窗口**：将《白银之城》显示模式设为 **无边框窗口化**（默认适配 16:9 分辨率左上角圆形小地图）。
4. **启动使用**：运行 `SilverMapTools-windows-x64.exe`，首次启动时选择刚才解压的数据包文件夹即可自动开始追踪。

---

## 快捷键与操作

| 快捷键 / 操作 | 功能说明 |
| :--- | :--- |
| `Alt + M` | 显示 / 隐藏悬浮窗 |
| `Alt + F` | 展开大地图 (`980×680`) ↔ 收起小窗 (`430×440`) |
| `Alt + T` | 开启 / 关闭 **鼠标穿透**（开启后鼠标点击直接落入游戏） |
| `Alt + R` | 强制重新全局定位 |
| `左键拖动` / `滚轮` | 自由浏览地图（手动拖动后自动暂停跟随，点顶栏 `跟随` 一键回正） |
| `右键点位` | 一键快速勾选 / 取消「已收集」 |

---

## 从源码编译（Windows）

环境要求：Rust 工具链（`rustc` / `cargo`）+ Visual Studio C++ 构建工具 + WebView2（Windows 10/11 通常已内置）。

```powershell
git clone https://github.com/SonSp/Silvermaptools.git
cd Silvermaptools
cargo build --release
```

编译产物位于 `target\release\silvermaptools.exe`。

---

## 上游致谢与免责声明

- **上游数据包来源**：点位数据格式与本地数据包来自 **[Gucia Library (gucia-library-map)](https://github.com/Mercynuonuo/gucia-library-map)**（创作者：五号 / Hyperlayer），感谢其整理的详尽全收集点位与实机截图。
- **交互灵感参考**：悬浮小地图实时视觉跟随交互参考了 **[alkapa.gg](https://alkapa.gg/en/silver-palace/map)**。
- **数据与隐私**：收集进度与软件配置仅保存在本地 `%APPDATA%\SilverMapTools\`，不连接任何第三方服务器。
- **开源许可**：本项目原创源码采用 [MIT License](LICENSE) 开源；本项目为非官方玩家辅助工具，仅通过系统级录屏接口进行纯外部只读图像识别，不修改任何游戏文件或内存数据。
