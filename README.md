<img src="assets/litelauncher.png" width="80" height="80" alt="LiteLauncher 图标">

# LiteLauncher

Windows x64 轻量启动器。用拼音找应用，用鼠标中键打开常用软件，或选中一批文件后直接搜索要执行的动作。全盘文件搜索可在 **Arke 和 Everything** 之间切换。界面支持三套预设配色和自定义主题。

**[下载 Windows 便携版 v0.1.0](https://github.com/fengxi5678/LiteLauncher/releases/download/v0.1.0/LiteLauncher-v0.1.0-windows-x64.zip)** · [在线演示](https://fengxi5678.github.io/LiteLauncher/) · [使用指南](docs/guide.md) · [反馈问题](https://github.com/fengxi5678/LiteLauncher/issues)

## 三步快速上手

1. 下载便携版压缩包，解压到有写入权限的独立目录。试用版未签名，运行无需管理员权限。
2. 双击运行 `lite-launcher.exe`，程序会在系统托盘常驻。
3. 按 `Alt + 空格`，输入 `记事本`，选中结果后按 `Enter` 打开。按 `Esc` 可收起搜索栏。

> **中键默认打开快速启动网格。** 如果你常用中键关闭浏览器标签页，右键托盘图标，选择「Ctrl+中键呼出」或「关闭中键绑定」。

## 搜索应用、窗口和文件

按 `Alt + 空格` 呼出搜索栏。应用名支持中文、全拼和首字母。要缩小搜索范围，在字母和关键词之间加一个空格。

![按 Alt + 空格呼出的空搜索栏](docs/images/search.png)

| 输入示例 | 搜索范围 |
| --- | --- |
| `a bdwp` | 只找应用，例如已安装的百度网盘 |
| `w 会议` | 只找已打开的窗口，例如标题里有「会议」的窗口 |
| `f 报销` | 只找文件和文件夹，例如报销单所在的目录 |

## 在 Arke 和 Everything 之间切换

右键系统托盘里的 LiteLauncher 图标，点击 **「切换搜索后端（当前：arke）」** 即可切到 Everything。菜单括号里显示当前后端，再点一次就能切回 Arke。程序会记住这次选择。

| 文件搜索后端 | 使用前准备 |
| --- | --- |
| [Arke](https://github.com/Koimsurai/Arke)（默认） | [下载安装](https://github.com/Koimsurai/Arke/releases)，启动 Arke 后台，确认「搜索此电脑」能找到文件 |
| [Everything](https://www.voidtools.com/) | 启动 Everything 并保持运行，LiteLauncher 通过 IPC 查询它的索引 |

只需准备其中一个。按 `Alt + 空格`，输入 `f 关键词` 即可测试。LiteLauncher 复用所选后端的索引，不另建全盘索引。只搜应用、切换窗口时，两者都可以不装。

## 快速启动网格

按**鼠标中键**打开网格。点「添加」、按 `Insert` 或直接拖入程序，就能放入常用软件。

点击图标或按对应数字键 `1`–`9` 启动。拖动图标调整顺序，按 `F2` 改名，右键可移除。关闭中键绑定后，仍可用 `Ctrl + Shift + F12` 打开网格。

![带添加入口和编号的快速启动网格](docs/images/dial.png)

## 对选中的文件执行动作

在 Arke、资源管理器或桌面选中文件或文件夹，连续轻按两次同一侧的 `Ctrl`。顶部显示已选项目，按 `Tab` 可以核对完整列表。

例如，装好 7-Zip 后，在同一目录选中两个文件，双击 `Ctrl`，输入 `ys`，选中「压缩为 ZIP」并按 `Enter`。压缩包会保存在原目录。

![选中两个 txt 文件后输入 ys 筛选压缩动作](docs/images/actions.png)

动作列表随文件类型和本机软件变化。选中压缩包后输入 `jy` 查找解压动作，输入 `fs` 可将文件加入 LocalSend 待发送列表，再手动选择接收设备。7-Zip、Bandizip 和 LocalSend 需另行安装。

## 主题与配色

右键托盘图标，打开 **「外观 / 主题」** 即可切换。三张图使用同一个搜索词，方便比较文字和选中行的对比度。

**浅色（默认）** · 白底、深灰字、蓝色强调

![浅色主题下搜索记事本](docs/images/light.png)

**深色** · 石墨灰底、浅灰字、浅蓝色强调

![深色主题下搜索记事本](docs/images/dark.png)

**羊皮纸** · 暖米色底、深棕字、棕色强调

![羊皮纸主题下搜索记事本](docs/images/parchment.png)

想自己配色，打开「外观 / 主题」→「外观设置…」→「配色」。可以分别调整背景、正文、选中背景等 11 项颜色，编辑后会自动切到「自定义」。[查看预设色值](docs/guide.md#主题与配色)

---

项目图标下载 · [ICO](assets/litelauncher.ico) · [PNG](assets/litelauncher.png) · [SVG](assets/litelauncher.svg)

[使用指南](docs/guide.md) 收录快捷键、文件对话框跳转、便携软件目录、自定义动作、常见问题和构建步骤。LiteLauncher 使用 Rust 和原生 Win32 编写，依赖声明见 [THIRD-PARTY.txt](THIRD-PARTY.txt)。
