import {
  Markdown,
  EMarkdownMode,
  MarkdownController,
  BaseEngine,
} from 'fluid-markdown';

/**
 * fluid-markdown 接入层：把 Agent 输出的 Markdown 统一交给该库渲染。
 * - 历史消息：Normal 模式，content 变化时整段重解析。
 * - 流式回合：Typing 模式，delta 累积后由宿主走 controller.typing.update 驱动。
 */
@ComponentV2
export struct AgentMarkdown {
  @Param @Require content: string = '';
  @Param mode: EMarkdownMode = EMarkdownMode.Normal;
  @Param @Once controller: MarkdownController = new MarkdownController({ typingSpeed: 25 });
  @Param @Once engine: BaseEngine = new BaseEngine();
  @Event onReady: () => void = () => {};

  build() {
    Markdown({
      content: this.content,
      mode: this.mode,
      controller: this.controller,
      engine: this.engine,
      onMarkdownTypingReady: () => {
        this.onReady();
      },
    })
      .width('100%')
  }
}
