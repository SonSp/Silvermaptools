# SilverMapTools

《白银之城》（*Silver Palace*）**零注入**外部视觉悬浮小地图伴侣。

结合 **实时小地图视觉定位跟随** 与 **本地全节点数据包（BYOD）**，为单屏玩家提供 60FPS 丝滑悬浮小地图、侧边实机截图预览、31 项细粒度筛选与画外最近点位边缘指引。

---

## 核心特性

- **零注入反作弊安全边界**：
  - 与游戏进程**绝对隔离**，无 DLL 注入、无内存读写、无渲染 Hook、无模拟键鼠输入、无底层键盘钩子（`SetWindowsHookEx`）。
  - 仅使用 Windows 原生 **Windows Graphics Capture (WGC)** 只读采集游戏窗口左上角小地图区域（与 OBS 窗口捕获同类系统接口），配合标准 `RegisterHotKey` 全局快捷键与外部置顶透明窗口渲染。
- **自研 60FPS Canvas 渲染引擎**：
  - 弃用重型 DOM，采用视口裁剪 + `requestAnimationFrame` 60FPS 平滑插值渲染，支持**上北下南**与**地图随视角旋转**双模式。
- **纯 Rust 多尺度视觉定位（~3ms 局部追踪）**：
  - 无外部 OpenCV C++ 依赖，20 Hz 实时捕捉位置与朝向角；支持打开菜单/过图自动暂停防漂移。
- **外置侧边独立预览窗**：
  - 鼠标悬停点位时自动停靠在主窗体左/右外侧显示实机截图与备注，不遮挡地图；左键固定可勾选收集，右键点位可直接秒切换「已收集」。
- **完整 31 项细粒度分类筛选 + 坊间流言同步**：
  - 支持全部 31 个子分类开关、隐藏已收集、待确认点位开关、流言金色虚线参考范围框与同点多条流言列表。
- **画外最近未完成点位边缘指引**：
  - 当最近未收集点位在视野之外时，画布内边缘自动显示带分类图标的金色指引箭头；进入视野后自动隐藏。

---

## 快速开始（BYOD 本地数据包模式）

> 为尊重上游作者与游戏美术素材版权，本开源仓库**不包含**任何游戏底图、点位数据或实机截图。

1. 前往 [Releases](https://github.com/SonSp/Silvermaptools/releases) 下载最新 `SilverMapTools-windows-x64.exe`。
2. 自备一份 **Gucia Library**（白银之城全收集地图）玩家数据包并解压到本地任意文件夹（需包含 `index.html`、`data.js`、`assets/map.webp`）。
3. 将《白银之城》游戏设为**无边框窗口化**（建议 1080P 及以上 16:9 分辨率，小地图位于左上角）。
4. 运行 `SilverMapTools-windows-x64.exe`，首次启动时选择刚才解压的数据包文件夹即可自动开始追踪。

---

## 快捷键说明

| 快捷键 | 功能 |
| :--- | :--- |
| `Alt + M` | 显示 / 隐藏悬浮窗 |
| `Alt + F` | 展开大地图 (`980×680`) ↔ 收起小窗 (`430×440`) |
| `Alt + T` | 开启 / 关闭 **鼠标穿透**（开启后点击直接落入游戏） |
| `Alt + R` | 强制重新全局定位 |

---

## 从源码编译（Windows）

环境要求：Rust 工具链（`rustc` / `cargo`）+ Visual Studio C++ 构建工具 + WebView2（Windows 10/11 通常已自带）。

```powershell
git clone https://github.com/SonSp/Silvermaptools.git
cd Silvermaptools
cargo build --release
```

编译产物位于 `target\release\silvermaptools.exe`。

---

## 开源许可与免责声明

- 本项目源码采用 [MIT License](LICENSE) 开源。
- 收集进度与设置保存在本地 `%APPDATA%\SilverMapTools\`，不连接任何第三方远端服务器。
- 本工具为非官方玩家开源辅助项目，仅通过系统级录屏 API 进行纯外部只读图像识别，不修改任何游戏文件或内存数据。
