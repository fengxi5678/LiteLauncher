# LiteLauncher

Windows x64 轻量启动器，使用 Rust 和原生 Win32 编写。用拼音找应用，在窗口之间切换，或直接对选中的一批文件执行动作。

[在线演示](https://fengxi5678.github.io/LiteLauncher/) · [下载便携版](https://github.com/fengxi5678/LiteLauncher/releases/download/v0.1.0/LiteLauncher-v0.1.0-windows-x64.zip) · [反馈问题](https://github.com/fengxi5678/LiteLauncher/issues)

## 第一次使用

解压到有写入权限的独立目录，运行 `lite-launcher.exe`。程序在系统托盘常驻，无需管理员权限。试用版未签名。升级前先从托盘退出，保留自己的 JSON 设置。

| 操作 | 用途 |
| --- | --- |
| Alt + 空格 | 搜索应用、窗口和文件。支持应用名拼音、首字母，在前面加 `a `、`w `、`f ` 可限定范围 |
| 鼠标中键 | 打开快速启动网格，添加或拖入程序，右键编辑，拖动排序。默认接管中键，可在托盘切换或关闭 |
| 连按两次 Ctrl | 在 Arke、资源管理器或桌面选中文件后搜索动作。Tab 核对列表，滚轮或方向键选择，Enter 执行，Esc 退出 |
| Ctrl + Shift + F10 | 查找当前窗口可访问的控件 |
| Ctrl + Shift + F11 / F12 | 备用搜索 / 快速启动 |

托盘中可以选择浅色、深色、羊皮纸等外观，也可以启用文件对话框跳转按钮。双击 Ctrl 要连续轻按同一侧，组合键和按住 Ctrl 点选文件不会计入。不同的文件管理器、虚拟目录和系统对话框支持程度有差异。

## 搜索来源

应用和窗口搜索独立可用。全盘文件搜索默认调用安装在当前用户目录的 Arke v1 API，也可在托盘切换至正在运行的 Everything IPC。一次仅查询一个后端，程序不建立第二份全盘索引。第三方软件须自行安装。便携软件可在托盘打开配置后把 `portable_roots` 设为目录列表，例如 `["D:\\Apps","D:\\scoop\\apps"]`，然后重载配置。

## 文件动作

- 图片、媒体、文本、文件夹和压缩包会显示不同动作。输入 `fs` 找 LocalSend，`ys` 找压缩，`jy` 找解压。LocalSend 加入待发送列表后仍需你选择设备。
- 7-Zip 快速压缩保存到原目录，采用首项名称加 .zip，重名自动编号。解压为每个包创建新目录。加密包可用 Bandizip 对话框处理。大批量选择受 Windows 命令行长度和目标程序多选能力限制。
- 可复制 `actions.example.json` 为同目录的 `actions.json`，改成自己的绝对路径。下次双击 Ctrl 生效。仅使用信任的程序。每个所选路径作为一个独立参数传入，不经命令解释器。
- `paths` 覆盖内置动作的程序路径。`hidden` 隐藏动作，`order` 按顺序置顶。其余同等匹配的结果按类别、使用次数和最近使用日期排序。常用 ID 包括 send、ps、irfan、xn、note、code、cursor、vlc、pot、mpv、open、pick、zip、extract、cd、bx、paths、names、reveal、props。
- `actions` 定义自选程序，id 使用英文数字、连字符和下划线，置顶时加 custom- 前缀。types 可以是扩展名或 photo、text、archive、media、folder、file，留空代表全部。多选时每项都须符合条件。

## 本地数据

程序使用 Windows 键鼠钩子识别快捷键，读取前台文件管理器选区。不会用模拟复制来捕获文件。程序目录下的 config.json 存放收藏和配置，appearance.json 存放外观，action-usage.json 记录动作类别、编号、次数和日期，startup-state.json 记录启动状态。退出后可删除 action-usage.json 重置排序。请勿随反馈公开个人配置或探测结果。

## 构建

Windows x64，Rust stable 和 Windows 资源编译器（MSVC 使用 rc.exe，GNU 使用 windres）。在项目根目录执行：

```powershell
cargo test --locked
cargo build --release --locked
```

产物位于 `target/release/lite-launcher.exe`。图标已内嵌。第三方依赖声明见 [THIRD-PARTY.txt](THIRD-PARTY.txt)。
