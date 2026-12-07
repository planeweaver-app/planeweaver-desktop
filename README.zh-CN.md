[English](README.md) · [Español](README.es.md) · 中文

# planeweaver-desktop

Planeweaver 桌面客户端：运行在共享投影之上的 GPUI 窗口。它加载战斗地图、绘制战争
迷雾、放置标记、在第二块屏幕上显示玩家视图，并把画面推送到 Cast 接收端。

投影部分——文档、迷雾、绘制列表和 wgpu 渲染器——来自
[`planeweaver-core`](https://github.com/planeweaver-app/planeweaver-core)。本仓库是窗口、
界面外壳、平台捕获和投屏发送器。

| Crate | 作用 |
|---|---|
| `pw-desktop` | GPUI 外壳、界面与 `planeweaver` 可执行文件 |
| `pw-app` | 没有窗口的应用：状态、工具、面板、会话 |
| `pw-capture` | 通过一个 trait 封装屏幕枚举与捕获 |
| `pw-cast` | 接收端模型与投屏 trait（不含发送器） |

`tools/planeweaver-cast` 是投屏发送器：**独立的 cargo workspace，有自己的
lockfile**，因此 `tvpipe` 永远不会进入本仓库的主 `Cargo.lock`。
`tools/cast-matrix` 是设备测试矩阵，同样独立。`vendor/` 中的
`gpui-pre-windows` 分支让 Linux→Windows 交叉构建能识别目标；它的 shader 字节
已签入。

## 构建

稳定版 Rust 1.100 或更新版本、可用的 GPU 驱动；Linux 上还需要 X11/XKB 和
PipeWire 的开发头文件。

```sh
tools/dev/build.sh                 # 应用和投屏发送器，一次一个
tools/dev/cargo.sh test --workspace
```

默认构建输出 `target/release/planeweaver`；发送器保留自己的 target。
Linux→Windows 交叉发布使用 `tools/dev/xwin-release.sh`；Windows 原生构建是
`build.ps1`。

完整行为、快捷键与验证钩子见
[`crates/pw-desktop/README.md`](crates/pw-desktop/README.md)。

## 许可

AGPL-3.0-or-later。美术资源为 CC BY 4.0；名称与图标适用
[商标政策](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md)。
