# ADR-0008: 放弃 HUKS 加密，API Key 明文存于应用沙箱

日期：2026-12-31　状态：已采纳

## 背景

M2 阶段（见 ADR-0002）HarmonyOS 壳使用 HUKS 生成 AES-256-GCM 密钥
（别名 `mobileagent_api_key_aes`）加密 API Key，密文双写
`filesDir/provider.json` 与 Preferences。

真机实测暴露两类问题：

1. **覆盖安装（`hdc install -r`）后 API key 意外失效**，需重新输入。
   症状符合"密文仍在、HUKS 密钥不可用"：解密失败被静默吞掉后
   `apiKey` 置空。HUKS 密钥生命周期与安装身份的耦合行为不透明，
   排查成本高（无稳定错误信息）。
2. **双写存储（文件 + Preferences）引入同步复杂度**，两处内容可能
   分叉，读路径需要回退逻辑。

## 决策

- API Key 及 Provider 设置**明文**存单一文件 `filesDir/provider.json`
  （原子写：tmp + rename）。
- 移除 HUKS 加密、移除 Preferences 中的密文双写。Preferences 仅保留
  一次**只读迁移**（老版本升级后首个 `load()` 时若文件不存在）。
- ArkTS 侧不再引用 `@kit.UniversalKeystoreKit` / `cryptoFramework`。

## 理由

- 鸿蒙应用沙箱下 `filesDir` 本就无法被其它应用读取，加密在该威胁
  模型下无增益；剩余风险（root 提权、调试通道提取）对**自用/开发
  调试设备**（ADR-0004 既定前提）均可接受，且 API key 可随时在
  供应商侧吊销。
- 明文单文件消除了"密钥与密文生命周期不同步"这一整类故障，
  覆盖安装后设置天然存活。
- Android 侧（M3）若威胁模型变化（分发到非自用设备），可按同一
  接口换 Keystore 实现，`SecureStore` 是薄壳不影响架构。

## 后果

- 正面：安装更新不再丢 key；存储代码从 ~290 行降至 ~170 行；
  可直接 `cat` 该文件排查问题。
- 负面：root/调试通道可读明文 key——已在威胁模型内接受。
- 若未来面向普通用户分发，需重启本决策（重新引入加密或改用
  服务端会话 token）。
