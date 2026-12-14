[English](README.md) · [Español](README.es.md) · 中文

# planeweaver-desktop

桌面就是产品本身。一个战役——它的地图、它的角色、它的笔记——应当放在同一个地方，
而每位玩家都应当把自己的角色卡握在自己手里。Planeweaver 正在被建造来做成这件事，
而桌面客户端是今天唯一跑起来的那部分。

桌面客户端把战斗地图投影到第二块屏幕上——电视、投影仪、一台闲置的显示器——
同时主持人把战争迷雾、标记和笔记留在笔记本电脑上。迷雾是一张单元格网格，
画笔修改的就是这张网格；玩家看到的是文档的一份**已发布快照**，而不是主持人正在
编辑的工作副本，所以投影上永远不会出现还没画完的笔触。

![桌面客户端运行在战斗地图上，迷雾已经画好，队伍在地图上](docs/media/desktop-client.png)

## 获取

第一个预发布版本是 **v0.1.0-rc.1**。发布后，它的文件会出现在本仓库的
Releases 页面上，[`docs/release-notes/v0.1.0-rc.1.md`](docs/release-notes/v0.1.0-rc.1.md)
会逐一说明每个文件，以及哪些功能还不能用。目前没有稳定版，没有包管理器里的包，
也没有自动更新。

要从源码构建，见[构建](#构建)。

## 今天的桌面是什么样

桌面客户端打开一个战役，并从它开始主持整场游戏。下面清单里的每一项都已经在
运行的应用里。

- **战役、地图、角色与笔记放在同一个地方。** 一个战役就是一个文件夹：它的地图、
  它的角色、它的笔记。开始界面列出所有战役，打开其中一个，并显示它的地图、
  角色与笔记以及各自的数量。

  ![开始界面里的一个战役，带着它的六张地图](docs/media/campaign-library.png)

  开始界面是同一个窗口的另一种模式，不是第二个应用：战役列表、素材库和键盘提示，
  就在地图自己的文件夹旁边。

  ![开始界面：战役列表、素材库和键盘提示](docs/media/start-screen.png)

- **真正的战争迷雾。** 用画笔、圆形或方形揭露或遮盖，尺寸任意，可撤销。迷雾是一张
  单元格网格，每格两个状态位，因此在 7000 像素的地图上，4096×4096 的迷雾只占
  12 MB，绘制耗时与笔触成正比，而不是与整张地图成正比。

- **带着角色的标记。** 一个标记有图像、标签、以格为单位的尺寸、旋转，以及一个
  标记玩家能否看见的开关。图库从地图自己的 `tokens/` 文件夹里读取图像。

  ![标记面板：图库、本地图上的标记，以及标签编辑器](docs/media/token-panel.png)

- **作为快照的玩家视图。** 主持人自己的视图把迷雾画成半透明，这样他可以透过
  迷雾看见地图、规划下一个房间。玩家的画面显示的是*已发布*的迷雾，完全不透明，
  而且只有玩家能看见的标记：被标记为隐藏的标记根本不会出现在画面上，而不是被
  调暗。

  ![玩家的画面：只有探查过的房间，其余全黑](docs/media/players-view.png)

- **第二块屏幕，或者一台电视。** 分享面板把玩家的画面送到另一块屏幕，或者送到
  Chromecast 接收端。在支持放置窗口的平台上（Windows、macOS、X11，以及通过
  IPC 的 niri，niri 在单显示器上也会全屏），玩家窗口会在选定的第二块显示器上
  以全屏打开；在其他 Wayland 合成器上，Planeweaver 会请求全屏，由合成器决定
  输出，因此面板会说明如何用合成器的快捷键或窗口规则移动窗口。在任一窗口中按
  F11 可切换全屏。投屏发送器在无窗口
  的情况下渲染已发布的视图，并直接与接收端对话，所以电视收到的是投影，而不是
  一张恰好包含投影的窗口截图。已经验证过的接收端是 Google TV。

  ![分享面板，屏幕与接收端在同一个列表中](docs/media/share-panel.png)

- **离线优先。** 玩一场游戏不需要账号、不需要云、不需要网络。战役就是磁盘上的
  一个文件夹。

## 平台正在变成什么

桌面客户端就是那张桌子。平台剩下的部分，是为了让每位玩家在桌子运行期间都能握着
自己的角色卡——而这部分还没有写出来。

- **手机伴侣。** 每位玩家在自己的手机上打开自己的角色：角色卡、咒语、自己的笔记，
  以及他在共享地图上移动的标记。手机向桌面索取这一场游戏；它不保存战役的副本，
  也永远不会看到玩家不该看到的东西。这是接下来的工作，这里没有它的截图，因为
  它还不存在。
- **网页客户端与在线游戏。** 同一份文档，渲染到浏览器的画布上，让不在同一个屋
  里的桌子也能玩同一个战役。可选的服务器保存文档并推送实时游戏；桌面客户端从
  不依赖它，也从不为它停下等待。
- **跨设备同步的角色。** 主持人改一次，所有玩家都能在自己的屏幕上看到同一张角色
  卡，桌上的标记也跟着角色卡走。

各个部分是怎么连起来的：

![Planeweaver 平台：主持人的笔记本电脑、投影仪、每位玩家的手机和一场在线游戏，
全部架在同一个内核之上](docs/media/platform.png)

## 内部结构

投影部分——文档、迷雾、绘制列表和 wgpu 渲染器——来自
[`planeweaver-core`](https://github.com/planeweaver-app/planeweaver-core)。本仓库是
窗口、界面外壳、平台捕获和投屏发送器。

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

### 依赖

- Rust 1.100.1 或更新版本，通过 [rustup](https://rustup.rs) 安装。仓库在
  `rust-toolchain.toml` 中固定了这个工具链。
- 可用的 GPU 驱动：Vulkan 或 OpenGL。
- Linux 上需要 X11/XKB、PipeWire 和 fontconfig 的开发头文件。CI 任务安装的正是：
  ```sh
  sudo apt-get install libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
      libxcb-xkb-dev libx11-dev libx11-xcb-dev libpipewire-0.3-dev \
      libfontconfig1-dev mesa-vulkan-drivers
  ```
- Windows 上需要 MSVC 工具链（装有 “Desktop development with C++” 的
  Visual Studio Build Tools）和 [`build.ps1`](build.ps1)。
- macOS 上在 release 构建之后运行
  [`packaging/macos/bundle.sh`](packaging/macos/bundle.sh)。该 bundle 未签名，
  也没有在 macOS 上运行过。

### 构建

第一次构建会从 GitHub 拉取 `Cargo.toml` 中固定的核心 crate 版本，除此之外不需要
额外配置。

```sh
tools/dev/build.sh                 # the app and the cast sender, one at a time
tools/dev/cargo.sh test --workspace
```

默认构建输出 `target/release/planeweaver`；发送器保留自己的 target。
Linux→Windows 交叉发布使用 `tools/dev/xwin-release.sh`；Windows 原生构建是
`build.ps1`。

### 运行

```sh
cargo run -p pw-desktop                      # the start screen: campaigns and their maps
cargo run -p pw-desktop -- map.png           # that map, in the editor
cargo run -p pw-desktop -- map.png --grid 140
cargo run -p pw-desktop -- --player-window   # a second window for the projector
cargo run -p pw-desktop -- --player-view     # start in the players' view
cargo run -p pw-desktop -- --maps ~/maps     # the library panel
cargo run -p pw-desktop -- --list-displays   # the screens, with their names
cargo run -p pw-desktop -- --dump shot.png   # the map and fog, offscreen, no chrome
```

完整行为、快捷键与验证钩子见
[`crates/pw-desktop/README.md`](crates/pw-desktop/README.md)。每一张图片的来历见
[`docs/media/`](docs/media/README.md)。

## 状态

桌面客户端能用，而且它的作者每天都在用。**第一个公开构建是 `v0.1.0-rc.1`
预发布版**，面向 Linux、Windows 和 macOS；它的
[发布说明](docs/release-notes/v0.1.0-rc.1.md) 如实列出了它做了什么、还有什么不能用。
手机伴侣、网页客户端和在线游戏是正在建设中的平台，不是你现在就能跑起来的软件。

## 许可

AGPL-3.0-or-later；完整文本见 [`LICENSE`](LICENSE)。美术资源（包括 Planeweaver
标志）为 CC BY 4.0，© Daniel Cancelas；名称与图标适用
[商标政策](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md)。
图片中的战斗地图是 DiceGrimorium 的 *Spooky Mausoleum*，不适用本许可。

安全问题请通过 GitHub 的私密漏洞报告提交；见 [`SECURITY.md`](SECURITY.md)。
