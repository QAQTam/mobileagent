import {
  Markdown,
  EMarkdownMode,
  MarkdownController,
  BaseEngine,
} from 'fluid-markdown';
import { APP_FONT, CODE_FONT } from '../common/Fonts';

/**
 * fluid-markdown 接入层：把 Agent 输出的 Markdown 统一交给该库渲染。
 * - 历史消息：Normal 模式，content 变化时整段重解析。
 * - 流式回合：Typing 模式，delta 累积后由宿主走 controller.typing.update 驱动。
 * - 主题：document.font 注入内嵌英文字体链（中文自动回退 HarmonyOS Sans），
 *   inlineCode.font 单独用等宽字体；block 代码块由库按系统默认渲染。
 */
@ComponentV2
export struct AgentMarkdown {
  @Param @Require content: string = '';
  @Param mode: EMarkdownMode = EMarkdownMode.Normal;
  @Param @Once controller: MarkdownController = new MarkdownController({ typingSpeed: 25 });
  @Param @Once engine: BaseEngine = new BaseEngine();
  @Event onReady: () => void = () => {};

  aboutToAppear(): void {
    const theme = this.engine.theme!.theme!;
    if (theme.document?.font) {
      theme.document.font.fontFamily = APP_FONT;
    }
    if (theme.inlineCode) {
      theme.inlineCode.font = { fontFamily: CODE_FONT };
    }
    // 打字动画的 "..." 尾巴同样用正文字体。
    if (theme.document?.more) {
      theme.document.more.fontFamily = APP_FONT;
    }
  }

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
