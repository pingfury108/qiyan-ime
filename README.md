# 栖言输入法（Qiyan）

macOS 上从零实现的独立输入法：InputMethodKit 宿主、MSIME 引擎与 NSH 候选界面全部由 Rust
编写，不包含 Objective-C / Swift 源码。

当前进度：**技术闭环（P1）主体已通**——真实引擎、真实上屏协议、NSH 非激活候选面板均已实现并
验证；系统输入源注册在用户目录安装下被 macOS 拒绝，需要管理员安装或用户在系统设置中添加
（见「安装与启用」）。

## 目录

```text
crates/qiyan-core/    输入动作、分页、快照与版本校验（无平台依赖）
crates/qiyan-msime/   MSIME 适配层
crates/qiyan-ui/      NSH 候选组件与事件桥
platforms/macos/      InputMethodKit 宿主、候选面板、文本客户端
xtask/                词库下载、打包、安装、注册检查
```

## 环境

- macOS 14 及以上（NSH macOS 后端的最低版本）
- Rust stable（`rust-toolchain.toml`）
- Xcode Command Line Tools

## 准备词库

引擎不自带词库：

```sh
cargo run -p xtask -- fetch-dict
```

词库落到 `data/msime-dictionary/`（约 96 MB，已被 `.gitignore` 忽略）。词库的许可证与引擎
代码不同：主体为 GPL-3.0，n-gram 表为 CC-BY-SA-4.0，逐项见上游 `msime-dictionary` 发布。

## 构建、安装与启用

```sh
cargo run -p xtask -- bundle     # dist/Qiyan.app
cargo run -p xtask -- install    # 复制到 ~/Library/Input Methods 并尝试注册
cargo run -p xtask -- sources    # 只读检查注册表，列出所有 qiyan 输入源
cargo run -p xtask -- uninstall
```

安装后到 **系统设置 › 键盘 › 文字输入 › 输入源** 添加「栖言输入法」，再用 Control+Space 切换。

### 注册的实际情况（本机实测）

1. **位置**：本机 macOS 15.8 的输入源缓存只包含 `/Library/Input Methods` 与系统目录，
   没有任何 `~/Library` 路径。装到用户目录不会被列出。
2. **登录会话**：本机的 TIS 注册表在登录时建立快照。新标识符调用
   `TISRegisterInputSource` 返回 0，但 `TISCreateInputSourceList` 依旧查不到，
   系统重建输入源缓存后也仍无这一项，直到下一次登录。
   （macOS 26/27 已取消该限制，见 msime #11992；本机 15.8 仍在执行旧行为。）
3. **已经排除的原因**：签名（ad-hoc 与自签名表现相同）、bundle 位置重复、
   `ComponentInputModeDict` 缺失、白名单未写入。

所以首次在本机使用时，除安装外需要**注销并重新登录一次**；之后同一标识符的更新
不再需要。这也是为什么搜狗/鼠须管「装完就能用」——它们的标识符在更早的登录会话里
就已经进表了。

```sh
# 1. 装到系统目录（需要管理员）
cargo run -p xtask -- install-system

# 2. 注销并重新登录

# 3. 登录后检查
cargo run -p xtask -- doctor
cargo run -p xtask -- sources
```

## 开发

```sh
# 不需要注册输入源，直接看候选面板的真实渲染
cargo build -p qiyan-macos
./target/debug/qiyan-inputmethod --preview

# 单元测试（核心规则、NSH 组件）
cargo test --workspace

# 真实引擎集成测试
QIYAN_MSIME_RESOURCES=data/msime-dictionary cargo test -p qiyan-msime
```

环境变量：

| 变量 | 作用 |
| --- | --- |
| `QIYAN_MSIME_RESOURCES` | 覆盖词库目录（默认用 bundle 内 `Resources/EngineResources`） |
| `QIYAN_USER_DATA` | 覆盖学习数据目录（默认 `~/Library/Application Support/app.qiyan.ime`） |
| `RUST_LOG` | 日志级别，例如 `RUST_LOG=debug` |

## 设计要点

- **单一状态机**：引擎拥有组字状态，`qiyan-core` 只决定动作含义、分页与当前高亮，界面只渲染
  快照。
- **有序效果**：一次按键产出 `SetMarked` / `ClearMarked` / `Insert` 的有序列表，宿主按序执行。
- **候选版本校验**：点击携带 `session + revision + page`，过期点击被拒绝，不会提交错行。
- **面板时序**：NSH 的嵌入视图必须在可见窗口中才会挂载，因此候选面板在第一条快照出现时按光标
  位置创建、先 `orderFront` 再 `load`。
- **线程边界**：IMK 回调与引擎在主线程串行；NSH 在自己的引擎线程渲染；点击经 `DispatchQueue.main`
  回到主线程执行。
- **非激活窗口**：`NSPanel` + `Borderless` + `NonactivatingPanel`，`canBecomeKey` 由窗口类型与
  `becomesKeyOnlyIfNeeded` 保证不会抢走目标应用的焦点。

更多背景见 `docs/architecture.md`。

## 状态

已完成：

- 真实 MSIME 引擎：全拼/双拼、候选、选择、退格、取消（4 项集成测试）
- 会话层：17 项单元测试（分页映射、过期点击、效果顺序、配置切换）
- NSH 候选组件：无界面测试（渲染 + 点击回报）
- InputMethodKit 宿主、文本上屏、候选面板（面板渲染经实机截图验证）
- 打包、安装、注册检查工具

未完成 / 未验证：

- 系统输入源在用户目录安装下的注册（受系统限制，见上）
- 真实应用中的端到端打字（需要启用输入源后验收）
- 中英切换快捷键、设置应用、主题编辑、词库导入回滚
- release 性能基线（冷启动、逐键 P95/P99、内存）
