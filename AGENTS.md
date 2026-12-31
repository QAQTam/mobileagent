### 我想设计一套以rust为agent，上层由arkts/kotlin设计的arkui/jetpack-compose原生鸿蒙/Android的AI agent，要求

**1** 鸿蒙端研究是用c/cpp绑定还是用ohos-rs，因为ohos-rs可能有点老了，不确定是否符合，需要研究rust怎么原生运行在鸿蒙

**2** 首个版本直接设计支持原生多会话，工具调用符合移动端的fs/沙箱

**3** rust应该做更多通用agent部分

**4** 需要符合mobile-use-agent，尽量多用无障碍/录屏截屏等方式让模型实现点击，后续应该逐步变成无障碍标签为主。Android和鸿蒙可以保留无线调试作为高阶能力

**5** 上下文只允许append追加，不允许中途变更，除非后续引入上下文压缩

**6** 以anthropic ，messages兼容端点格式为基准适配，不考虑chat/responses

**7** 其它设计请Gemini自行规划或与用户讨论，完成规划后把这份AGENTS.MD改写成项目宪法，讨论内容落实到docs/adr下。

**8** 本仓库为AI LLM友好型，每个模型完成改动后自行提交，提交信息注明你是哪个模型。部分agent不告知模型信息，可以询问用户自身的模型元信息。

**9** 本仓库的库尽可能用最新版的，仓库规矩是rc==stable