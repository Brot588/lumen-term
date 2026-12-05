<p align="center"><img src="assets/logo.png" width="96" alt="Lumen logo"></p>

# Lumen（流明）

> [!WARNING]
> **项目仍在开发中，功能和配置可能随时变化，请谨慎使用。**
> 当前版本 1.0.23，不建议直接用于生产环境；升级前请阅读 CHANGELOG。

> [!NOTE]
> **项目已暂停，仓库仅保留源码。**
> 未完成项（清晰透明渲染、Linux/macOS 后端等）留待以后继续。

一个用 Rust 写的小型终端模拟器，Windows 优先：**多标签、可拖动分屏、无边框、壁纸或 Acrylic 背景、真彩色、中文输入、TOML 配置**。

## 特性

- **ConPTY 原生**：直接跑 PowerShell 7 / Windows PowerShell / cmd，交互式程序正常
- **字体回退链**：`font_families = ["Cascadia Mono", "Consolas"]` 按顺序加载；也能从系统字体注册表找任意已安装字体
- **图标字体**：自动回退到已安装的 Nerd Font（Caskaydia / JetBrains Mono NF）、Segoe UI Symbol、Segoe UI Emoji，fastfetch 等图标不再显示方块
- **细线符号**：Braille / Box Drawing / Block 字符优先用 Cascadia Mono 渲染，fastfetch 的 Ubuntu logo 和边框线不会变粗或错位
- **裸域名链接**：`example.com/path` 也能识别（带 TLD 白名单，避免把 `file.txt` 当链接）
- **OSC 8 超链接**：`ls --hyperlink`、git 等输出的链接可直接点击
- **鼠标上报**：支持 1000/1002/1003 + SGR 1006；vim/htop/tmux 可正常点按，按住 Shift 可强制走文本选择
- **WSL 起始目录**：通过 `wsl.exe -d <发行版> --cd /home/<user>` 打开，直接进入 Linux 家目录，不再继承 Windows 桌面路径。
- **多显示器保护**：恢复窗口时如果落在屏幕外，会自动移回最近显示器
- **字体精确匹配**：`Arial` 不会优先命中 `Arial Black`
- **多标签**：`Ctrl+Shift+T` 新建，`Ctrl+Tab` 切换，拖拽排序、右键菜单/重命名
- **搜索**：`Ctrl+F` 搜索当前窗格历史，实时高亮与跳转
- **可拖动分屏**：上下 / 左右二分，拖动分隔条调整比例，双击恢复 50/50
- **Acrylic 真透明**：`--acrylic` 调用 DWM 模糊，桌面在窗口后真实虚化
- **壁纸背景**：`--bg` 按 cover 铺满并压暗
- **TOML 配置**：字体、字号、主题、壁纸、Acrylic 强度、光标、回滚行数、shell
- **配置热加载**：改字号/字体/主题/壁纸/光标，保存后 1 秒内生效
- **5 套内置配色**：catppuccin / tokyonight / nord / gruvbox / dracula
- **真彩色**：16 / 256 / 24 位色，粗体、斜体、下划线、反显、暗色
- **中文渲染与 IME**：Cascadia Mono + 微软雅黑回退；输入法候选跟随光标，预编辑文本内联显示
- **滚动历史**：5000 行，滚轮翻看；`vim` / `less` 备用屏幕正常
- **无边框窗口**：顶部悬停出现迷你窗控，顶部空白区拖动，边缘缩放
- **选择复制**：拖选 / 双击选词 / 三击选行，`Ctrl+Shift+C` 复制，`Ctrl+V` 粘贴
- **右键菜单**：终端区可复制/粘贴/全选/清屏/新建标签/分屏
- **响铃提示**：BEL 触发窗口边框闪烁
- **链接识别**：`http(s)://`、`file://`、`ssh://`、`www.` 自动高亮，悬停显示完整地址，`Ctrl+点击` 打开
- **布局记忆**：退出时保存窗口大小/位置、标签、分屏比例，下次启动原样恢复
- **目录恢复**：记录每个窗格的当前目录，重启后从原目录启动；新分屏继承当前目录
- **退出与崩溃**：Shell 退出可一键重启；panic 写崩溃日志并在下次启动提示

## 构建

需要 Rust 1.80+：

```powershell
cd lumen-term
cargo build --release
```

产物：`target\release\lumen.exe`（约 5.6 MB，无需运行时，release 版不会弹控制台窗口）。

发布包：

```powershell
.\package.ps1
```

生成 `dist\lumen-1.0.0-windows-x64.zip` 和 `SHA256SUMS.txt`。CI 配置见
`.github/workflows/ci.yml`（fmt / clippy / test / build）。

## 运行

```powershell
# 深色纯色背景
.\target\release\lumen.exe

# 壁纸背景
.\target\release\lumen.exe --bg "C:\Windows\Web\Wallpaper\Windows\img0.jpg"

# Acrylic 毛玻璃（Win11）
.\target\release\lumen.exe --acrylic

# 指定配置文件
.\target\release\lumen.exe --config .\lumen.toml
```

### 参数

| 参数 | 说明 |
|---|---|
| `--config <path>` | 指定 TOML 配置文件 |
| `--bg <path>` | 背景图片（png/jpg），自动 cover 裁剪并压暗 |
| `--acrylic` | 启用 DWM Acrylic 模糊（与 `--bg` 二选一） |
| `--theme <name>` | `catppuccin` / `tokyonight` / `nord` / `gruvbox` / `dracula` |
| `--font-size <pt>` | 等宽字号，默认 15 |
| `--font-path <ttf>` | 自定义等宽字体文件 |
| `--shell <path>` | 指定 shell（默认自动找 pwsh） |
| `--no-profile` | PowerShell 不加载 profile |
| `--run "<command>"` | 首个窗格启动后执行一条命令 |
| `-h, --help` | 帮助 |

## 配置文件

查找顺序：`--config` → `lumen.exe` 同目录的 `lumen.toml` → `%APPDATA%\lumen\config.toml`。

```toml
font_family = "Cascadia Mono"
# font_path = "C:/Users/me/Fonts/JetBrainsMono-Regular.ttf"
font_size = 15
theme = "catppuccin"

background = "C:/Windows/Web/Wallpaper/Windows/img0.jpg"
acrylic = false
# acrylic_tint = 64   # 0-255，越大越暗
# acrylic_fill = 40

cursor_shape = "block"   # block | bar | underline
cursor_blink = false
scrollback_lines = 5000

no_profile = false
# shell = "C:/Program Files/PowerShell/7/pwsh.exe"
# run = "cd C:/code"
```

完整示例见 [lumen.example.toml](lumen.example.toml)。命令行参数会覆盖配置文件。

## 布局记忆与目录恢复

退出时会保存窗口大小/位置、标签页、分屏树（含比例）和每个窗格的当前目录到：

```
%APPDATA%\lumen\state.json
```

下次启动自动恢复。想在便携模式或测试时改位置，可以设置环境变量：

```powershell
$env:LUMEN_STATE_DIR = "D:\DSH\lumen-term\.state"
.\lumen.exe
```

## 标签栏

默认始终显示（单标签也显示）。按 `Ctrl+Shift+B`，或在终端区右键菜单里选「隐藏标签栏」可以收起；
再按一次恢复。状态写入 `tab_bar = true/false`，新建标签时会自动重新显示。

## 单实例

重复启动 `lumen.exe` 不会开第二个窗口，而是聚焦已有窗口（写配置不会互相覆盖）。
需要多开时设置环境变量 `LUMEN_MULTI_INSTANCE=1`。

## 终端配置（Profiles）

点击标签栏的 `+` 会弹出配置菜单，可以直接选择：

- PowerShell 7
- Windows PowerShell
- 命令提示符
- 已安装的 WSL 发行版（如 Ubuntu，启动 `wsl.exe -d Ubuntu`）

`Ctrl+Shift+T` 使用默认配置；默认值写在 `lumen.toml`：

```toml
default_profile = "pwsh"       # 或 "wsl:Ubuntu" / "cmd"
```

每个标签会记住自己的配置，重启后按原配置恢复；设置面板里的「默认配置」可以循环切换。

## 设置面板

右上角三条横线的按钮，或 `F1` / `Ctrl+,` 打开设置：

- 主题：catppuccin / tokyonight / nord / gruvbox / dracula，即时切换
- 背景：深色 / 桌面壁纸 / Acrylic（Acrylic 需重启）
- 字号：`−` / `+`，即时生效
- 光标：block / bar / underline

修改会自动写回 `lumen.toml`，下次启动保持。设置面板还包含标签栏、回滚、内边距、PowerShell 配置开关和 Shell 切换。

## 自定义主题

`theme` 除了内置名字，也可以指向 16 色 TOML 文件：

```toml
theme = "C:/themes/my.toml"
```

```toml
palette = [
  "#3b4252", "#bf616a", "#a3be8c", "#ebcb8b",
  "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0",
  "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b",
  "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4",
]
```

示例见 `themes/example.toml`。相对路径按当前工作目录解析，建议写绝对路径。

## 默认壁纸

Lumen 内置一张深色极光壁纸，默认即使用它：

<img src="assets/wallpaper.jpg" width="720" alt="Lumen 默认极光壁纸">

## 背景与透明度

设置面板「背景」一行现在有：

- **深色**
- **Lumen**：内置极光壁纸
- **桌面**：当前 Windows 壁纸
- **壁纸…**：自动扫描当前桌面壁纸并预选，也可以在同一对话框里选自己的 png/jpg/bmp/webp
- **Acrylic**：实时模糊

下面一行「壁纸暗度 / 不透明度」：

- 壁纸模式：调整黑色遮罩，0 最亮，230 最暗
- Acrylic 模式：调整模糊层的不透明度，0 最透明，230 最实

注意：真正的“窗口完全透明、清晰看见桌面”仍不支持；Acrylic 是模糊透明，壁纸模式是图片背景。

## 背景模式

配置文件里只有一行：

```toml
background = "desktop"   # dark | desktop | acrylic | C:/图片/xxx.jpg
```

| 值 | 效果 |
|---|---|
| `dark` | 纯深色（默认） |
| `lumen` | 内置极光壁纸（默认） |
| `desktop` | 当前 Windows 桌面壁纸 |
| `acrylic` | 实时模糊窗口后的桌面 |
| 图片路径 | 指定图片 |

设置面板里的切换也会写回这一行。

说明：当前渲染栈不支持「窗口完全透明、清晰看见桌面」这种模式（测试中透明窗口会整窗不可见），
想要类似 Windows Terminal 的透明观感，请用壁纸模式或 Acrylic。

## 受限环境与安全模式

如果 `%APPDATA%` 不可写（例如从沙箱、低完整性令牌或受限账号启动），Lumen 会自动进入
安全模式：不加载 PowerShell profile、关闭 PSReadLine 历史写盘，并在顶部提示一次。
这样不会出现 Terminal-Icons / ConsoleHost_history 的 Access denied 刷屏。

想要完整 profile（oh-my-posh、Terminal-Icons 等），请从资源管理器直接双击
`lumen.exe`，不要通过沙箱/代理进程启动。

## 崩溃日志

panic 会追加写入 `%APPDATA%\lumen\crash.log`（版本、时间、backtrace）。下次启动时
日志被转存为 `crash.previous.log`，窗口底部提示一次，不反复打扰。

调试用环境变量：

| 变量 | 作用 |
|---|---|
| `LUMEN_STATE_DIR` | 覆盖状态/崩溃日志目录（便携模式、测试） |
| `LUMEN_NO_HOOK` | 禁用 PowerShell 的 OSC 7 prompt 钩子（排查用） |
| `LUMEN_CRASH_TEST` | 仅 debug 构建：启动时故意 panic，验证崩溃日志 |

## 快捷键

| 快捷键 | 功能 |
|---|---|
| `Ctrl+Shift+T` | 新建标签页 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 下一个 / 上一个标签 |
| `Ctrl+Shift+D` | 左右分屏 |
| `Ctrl+Shift+E` | 上下分屏 |
| `Ctrl+Shift+W` | 关闭当前窗格（最后一个窗格则关窗口） |
| `Ctrl+F` | 搜索当前窗格 |
| `Ctrl+Shift+B` | 收起 / 显示标签栏 |
| 标签栏滚轮 | 标签过多时横向滚动 |
| 中键标签 | 关闭该标签 |
| 拖动标签 | 调整标签顺序 |
| 右键标签 | 关闭/关闭其他/关闭右侧/重命名 |
| `Alt+方向键` | 在窗格间移动焦点 |
| 拖动分隔条 | 调整分屏比例 |
| 双击分隔条 | 恢复 50/50 |
| `Ctrl+Shift+C` | 复制选中文本 |
| `Ctrl+V` | 粘贴 |
| `Ctrl+点击`链接 | 用默认浏览器打开 |
| 鼠标滚轮 | 翻历史 |
| 顶部悬停 | 显示最小化/最大化/关闭 |
| 顶部空白区拖动 | 移动窗口 |
| 窗口边缘拖动 | 缩放窗口 |
| `Alt+F4` | 退出 |

## 代码结构

```
src/
  main.rs    窗口、渲染、输入、标签栏、分隔条、Acrylic、IME
  term.rs    单元格网格、光标、滚动区、回滚、VT/ANSI 解析（vte）
  pane.rs    单个窗格：终端 + 解析器 + ConPTY 会话 + 选区
  layout.rs  标签页与二叉分屏树（含分隔条命中区）
  config.rs  TOML 配置与内置主题
  pty.rs     ConPTY 会话（portable-pty），读写线程
```

测试（8 个）：

```powershell
cargo test
```

## 已知限制

- 仅支持 Windows（ConPTY；Linux/macOS 需另写 PTY 后端）
- 标签标题取自 shell 标题，同名时自动编号（PowerShell / PowerShell 2）
- 没有搜索、字体连字；链接只识别 `http(s)://` 和 `www.`，不识别 `file:` 和裸域名
- 只恢复布局、cwd 和窗口几何，不恢复各窗格的滚动内容
- 如果同时开着其他 PowerShell，启动时可能看到 PSReadLine 历史文件写入失败的提示，
  这是 PSReadLine 自身的并发问题，不影响使用；`cls` 即可清掉

## 下一步

- [ ] 识别更多协议（file:、ssh:）与裸域名
- [ ] 标签页拖拽排序
- [ ] 恢复工作目录（OSC 7 / 进程 CWD）
- [ ] 字体连字
- [ ] Linux/macOS 后端

## License

MIT



































