# Changelog

## 1.0.23 — 壁纸选择整合

- 背景行合并为：深色 / Lumen / 壁纸… / Acrylic。
- 「壁纸…」打开文件选择器时自动扫描并预选当前 Windows 桌面壁纸，也可以直接选自己的图片。
- 去掉独立的「图片…」按钮。
- 移除临时透明 accent 实验代码。

## 1.0.22 — 自定义壁纸与透明度

- 设置面板新增「图片…」按钮，调用 Windows 文件选择器更换壁纸，选择后立即加载并写入 `background`。
- 新增「壁纸暗度 / Acrylic 不透明度」调节（0–230），实时生效并写入配置。
- `bg_dim` 控制壁纸黑色遮罩；`acrylic_fill` 控制 Acrylic 模糊层不透明度。
- 修正 `background` 自定义路径保存。

## 1.0.21 — 去掉标签重名后缀

- 移除自动追加的 ` 2` 去重后缀，标签标题直接使用 shell 标题或手动重命名。
- 新建标签仍在启动时显示配置名，shell 发 OSC 标题后切换为 shell 标题。

## 1.0.20 — 加号与配置菜单拆分

- `+` 直接新建默认配置标签。
- `+` 右侧小箭头独立打开配置菜单（PowerShell / cmd / WSL）。
- 箭头改为矢量绘制，不再依赖字体，并带 hover 背景。

## 1.0.19 — 恢复标签串行启动

- 恢复多标签时只同步启动第一个，其余标签每 1.2 秒补一个，避免多个 PowerShell 同时 import Terminal-Icons 写坏缓存。
- 窗口首屏不再等待全部标签。
- 配合清理已损坏的 Terminal-Icons 缓存，解决 `Import-Clixml` / `Hashtable` 报错。

## 1.0.18 — 关闭标签崩溃

- 修复关闭任意标签后应用直接退出的严重 bug：`tab_hits` 还保留旧索引，绘制时访问已缩短的标题数组导致 panic（`index out of bounds: len is 1 but index is 1`）。
- 关闭标签后清空 `tab_hits`/`tab_close_hits`，并正确调整 `active_tab`（关闭左侧标签时减一）。
- 标签标题绘制增加索引保护。

## 1.0.17 — Powerline 箭头

- Powerline 分隔符（U+E0B0/E0B1/E0B2/E0B3）改为按单元格坐标绘制矢量三角，不再受 Nerd Font 字形上下边界影响。
- 三角大小与单元格一致，prompt 分段不再偏大或错位。

## 1.0.16 — 启动速度与背景整行合并

- 所有辅助进程（where.exe、wsl.exe）都带 CREATE_NO_WINDOW，首次启动不再弹出命令行窗口。
- WSL 配置检测移到后台线程，主窗口立即显示，不再阻塞启动。
- 单元格背景改成按整行合并相同颜色的连续区间绘制，彻底消除光标行/状态栏/选中行的逐格竖线接缝。
- 搜索高亮改到背景之后绘制，不再被单元格背景盖住。

## 1.0.15 — 背景接缝与杂点

- 单元格背景向外扩 0.5px，消除光标行、状态栏、选中行里每格之间的竖线接缝。
- 去掉 Box Drawing 每个单元格中心的接缝圆点，避免横线/竖线上出现一串点。
- 边框仍靠端点延伸连接。

## 1.0.14 — 方向键修复

- 修复上下左右键发送 `ESC[65` 这类错误序列的问题；现在正确发送 `ESC[A/B/C/D`（应用光标模式为 `ESC O A/B/C/D`）。
- 新增方向键编码单测。

## 1.0.13 — 滚轮历史

- 修复滚轮无法翻历史：egui 在 Windows 上给的是 Line 单位（±1/格），旧代码除以 40 后四舍五入成 0。
- 现在按 `MouseWheelUnit::{Line, Page, Point}` 分别换算，滚轮一格翻 3 行。
- 滚轮在鼠标上报模式下仍然发给程序（vim/htop），Shift+滚轮走 Lumen 历史。

## 1.0.12 — WSL 家目录与边框接缝

- WSL 配置启动时查询 `$HOME`，通过 `--cd /home/<user>` 进入 Linux 家目录，不再从 `/mnt/c/Users/...` 开始。
- 新建 WSL/配置标签时把标签标题设为配置名（如 `WSL · Ubuntu`），不再沿用 PowerShell 标题。
- Box Drawing 矢量线端点增加半像素延伸和接缝圆点，修复边框转角/分隔线的小缺口。
- 标签栏 `+` 增加下拉提示符。

## 1.0.11 — 矢量边框

- Box Drawing 字符改为按单元格坐标绘制 1px 矢量线，不再依赖字体字形。
- 表格边框粗细、对齐不受字体、DPI、粗体影响，始终是细线。
- 常见单线/重线/圆角/十字/丁字连接符都覆盖。

## 1.0.10 — 边框细线

- Box Drawing / Block / Braille 字符不再做 faux bold 二次描边，fastfetch 表格边框保持 1px 细线。
- 普通文字和标题仍然保留粗体。

## 1.0.9 — 细线符号与对齐

- Braille、Box Drawing、Block 字符优先使用 Cascadia Mono 作为回退，避免被 Nerd Font 的方块字形或 CJK 字体的全宽字形接管。
- 修复 fastfetch Ubuntu logo 变粗、表格边框缺线、列错位的问题。

## 1.0.8 — Nerd Font 图标回退

- 等宽字体回退链自动追加已安装的 Nerd Font（Caskaydia Cove / JetBrains Mono NF / Symbols NF）。
- 再回退到 Segoe UI Symbol 与 Segoe UI Emoji。
- 修复 fastfetch、oh-my-posh 等输出的 Nerd Font 图标显示成方块的问题。

## 1.0.7 — 终端配置与 WSL

- 新增配置（Profile）系统：PowerShell 7 / Windows PowerShell / cmd / 自动检测的 WSL 发行版。
- 点击标签栏 `+` 弹出配置菜单，按配置新建标签；`Ctrl+Shift+T` 仍用默认配置。
- 每个标签记住自己的配置，写入 state，重启后恢复。
- `default_profile = "wsl:Ubuntu"` 可指定默认配置；设置面板「默认配置」可循环切换。
- WSL 标签启动 `wsl.exe -d <发行版>`，不传 Windows cwd。

## 1.0.6 — 内置极光壁纸

- 新增默认壁纸 `assets/wallpaper.jpg`（深色极光 + 山湖反射，程序内置，不依赖系统壁纸）。
- 背景模式新增 `background = "lumen"`，设置面板背景行增加「Lumen 壁纸」。
- 默认 `lumen.toml` 改为内置壁纸，开箱即用。

## 1.0.5 — 终端兼容性与设置补全

- 鼠标上报：DEC 1000/1002/1003 + SGR 1006，支持点击、拖拽、滚轮；Shift 可绕过。
- OSC 8 超链接：终端输出的链接直接可点、可悬停。
- 恢复窗口时检测显示器工作区，窗口落在屏幕外会移回。
- 字体名精确匹配优先，避免 `Arial` 命中 `Arial Black`。
- 设置面板新增内边距、PowerShell 配置开关、Shell 轮换。
- 内边距最小值 0、最大 40；窗口最小高度调整为 420。

## 1.0.4 — 自定义主题、字体枚举、内边距

- `theme = "C:/themes/my.toml"` 加载 16 色自定义主题，示例在 `themes/example.toml`。
- 字体名现在会查询 Windows 字体注册表，支持任意已安装字体，不再局限内置列表。
- 新增 `padding = 7`，控制终端内容内边距（0–40）。
- 设置面板新增「标签栏」「回滚」两行。
- 新 logo（`assets/logo.png` / `logo.ico`），设置为窗口、任务栏和 exe 文件图标。

## 1.0.3 — 字体回退与裸域名链接

- `font_families = [...]`：按顺序加载多个字体，第一个可用字体作为主字体，其余作为回退。
- 链接识别支持裸域名（`example.com/path`），使用 TLD 白名单避免误判 `file.txt` 和邮箱。

## 1.0.2 — 稳定性与交互审计

- 多标签溢出：标签栏支持滚轮横向滚动，`+` 固定在最右侧，不再丢失标签。
- 所有标签悬停显示关闭按钮；中键点击标签可直接关闭。
- Acrylic 应用失败时自动回退到不透明背景，避免整窗不可见。
- 桌面壁纸变化后 3 秒内自动刷新纹理。
- 设置面板按窗口高度缩放，小窗口不再溢出。
- 单实例：重复启动会聚焦已有窗口，避免并行写配置。
- 保存设置改为按键更新 TOML，保留注释和其他字段。
- 标签栏空白处右键可新建标签 / 隐藏标签栏。
- 标签栏收起后的窗口拖动区从 6px 增加到 12px。

## 1.0.1 — 受限权限自动安全模式

- 启动时检测 `%APPDATA%` 是否可写；不可写（低完整性令牌/沙箱）时自动：
  - 不加载 PowerShell profile（避免 Terminal-Icons 等写缓存报错）
  - 关闭 PSReadLine 历史写盘（避免 ConsoleHost_history 报错）
  - 顶部显示一次「安全模式」提示
- 正常从资源管理器启动不受影响，profile 照常加载。
- 修复 bell 计时器与安全模式提示计时器未生效的问题。
- 新增 `background = "desktop"`：直接用当前 Windows 桌面壁纸作为背景。
- 发布包内附默认 `lumen.toml`（desktop 背景），解压即带壁纸。
- 新增设置面板：右上角菜单按钮或 `Ctrl+,` 打开，可切换主题、背景、字号、光标，自动写入 `lumen.toml`。
- 背景配置统一为一行 `background = "dark" | "desktop" | "acrylic" | 图片路径`。
- 标签栏改为默认始终显示；`Ctrl+Shift+B` 或右键菜单可收起，`tab_bar = false` 持久化。
- 新增 `F1` 打开设置（`Ctrl+,` 保留）。
- 修复 Acrylic 模式下切到深色/壁纸不生效：现在会立即切为不透明背景，Acrylic 残留下次启动清除。

## 1.0.0 — Windows v1.0

### M4 交互

- 双击选词、三击选行。
- 终端右键菜单：复制 / 粘贴（Win32 剪贴板）/ 全选 / 清屏 / 新建标签 / 左右分屏 / 上下分屏。
- 链接支持 `file://` 与 `ssh://`；悬停显示完整 URL tooltip。
- BEL 响铃触发窗口边框闪烁。

### M5 工程化

- 新增 `LUMEN_FRAME_LOG`：1200 行输出压力下实测绘制循环平均 **0.28 ms/帧**。
- `package.ps1`：生成 `lumen-1.0.0-windows-x64.zip` 与 SHA256。
- GitHub Actions CI：fmt / clippy -D warnings / test / build / 产物上传。
- `cargo clippy --all-targets -- -D warnings` 通过。

### 发布

- 版本 1.0.0，release 约 5.6 MB。
- 17 个单元测试通过。

## 0.9.0 — M2 + M3（搜索、标签管理、配置体系）

### 新增

- **搜索**：`Ctrl+F` 搜索当前窗格历史；实时高亮、命中计数、`Enter`/`Shift+Enter`
  跳转、`Esc` 关闭；搜索时按键不会漏进 shell。
- **标签拖拽排序**：拖动标签互换位置，顺序写入状态；松开未移动则切换标签。
- **标签右键菜单**：关闭标签 / 关闭其他 / 关闭右侧 / 重命名；重命名结果持久化并
  优先于 shell 标题。
- **配置热加载**：运行中修改 TOML 的字号、字体、主题、壁纸、光标形状、回滚行数，
  1 秒内生效；Acrylic/shell 仍需重启。
- **光标配置**：`cursor_shape = "block" | "bar" | "underline"`、`cursor_blink`。
- **回滚配置**：`scrollback_lines`，按窗格生效。
- 搜索栏、标签菜单全部自绘，不依赖字体图标。

### 测试

- 17 个单元测试保持通过。

## 0.7.0 — M1 可靠性

### 新增

- **工作目录捕获**：PowerShell 注入 prompt 钩子，通过 OSC 7 上报 cwd；同时兼容
  Windows Terminal 的 OSC 9;9。新建标签/分屏自动继承当前窗格目录。
- **工作目录恢复**：状态文件升级到 v2，每个窗格记录 cwd，重启后从原目录拉起 shell。
- **Shell 退出处理**：子进程结束时窗格显示「进程已退出」和「重启」按钮，点击用原
  cwd 重新拉起；不再依赖 PTY EOF（ConPTY 下不可靠），改为轮询子进程状态。
- **崩溃日志**：panic 写入 `%APPDATA%\lumen\crash.log`（版本、时间、backtrace）；
  下次启动把日志转存为 `crash.previous.log`，并在窗口底部提示一次。
- **`--version`**：输出版本号。
- **后台轮询**：每 500ms 唤醒一次事件循环，保证 shell 退出、cwd 变化能被及时处理。

### 修复

- 窗口尺寸/位置改为从 Win32 `GetWindowRect` 读取并按 DPI 换算，修复了
  `outer_rect` 为空导致状态文件写入 520×340 的问题。
- 状态文件向后兼容：v1 状态没有 `version`/`panes` 字段时按默认值加载。

### 测试

- 17 个单元测试（新增 OSC 7、OSC 9;9、Unix 路径、状态 v1 兼容、v2 往返）。

## 0.1.0 — 初始版本

- ConPTY、ANSI/真彩色、滚动历史、多标签、分屏、壁纸、Acrylic、主题、TOML 配置、
  中文渲染、IME、链接识别、布局记忆。
































