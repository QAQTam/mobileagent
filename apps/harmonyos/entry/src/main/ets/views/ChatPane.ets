import { textChunks } from '../utils/TextChunks';
import { AgentViewModel, ChatLine } from '../viewmodel/AgentViewModel';
import { AgentMarkdown } from './AgentMarkdown';
import { EMarkdownMode, ETypingMode, MarkdownController, BaseEngine } from 'fluid-markdown';
import { APP_FONT, CODE_FONT } from '../common/Fonts';

@Component
export struct ChatPane {
  @ObjectLink @Watch('onTranscriptChanged') vm: AgentViewModel;
  private scroller: Scroller = new Scroller();
  /** 自动追底开关：用户上滑离开底部即暂停，回到底部恢复。 */
  private followBottom: boolean = true;
  /** 追底节流：列表内容频繁增高时合并滚动请求。 */
  private stickPending: boolean = false;
  /** 上一次 onScrollIndex 的 end，用于判断滚动方向。 */
  private lastEndIndex: number = 0;

  /**
   * 内容增长（新消息/流式 delta/列表高度变化）且处于跟随态时贴底。
   * 同帧多次触发合并为一次 scrollEdge，避免与列表布局竞争。
   */
  private onTranscriptChanged(): void {
    if (!this.followBottom) {
      return;
    }
    if (this.stickPending) {
      return;
    }
    this.stickPending = true;
    setTimeout(() => {
      this.stickPending = false;
      if (this.followBottom) {
        this.scroller.scrollEdge(Edge.Bottom);
      }
    }, 32);
  }

  build() {
    Column() {
      Column() {
        this.header()
        this.transcript()
        if (this.vm.hitlVisible || this.vm.toolVisible) {
          this.inlineCards()
        }
        this.composer()
      }
      .width('100%')
      .height('100%')
      .constraintSize({ maxWidth: 840 })
      .alignItems(HorizontalAlign.Start)
    }
    .width('100%')
    .height('100%')
    .alignItems(HorizontalAlign.Center)
    .backgroundColor($r('app.color.page_background'))
  }

  @Builder
  header() {
    Column() {
      Text(this.sessionTitle())
        .fontSize(20)
        .fontFamily(APP_FONT)
        .fontWeight(FontWeight.Medium)
        .fontColor($r('app.color.text_primary'))
        .width('100%')
        .maxLines(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
      Text(this.vm.usageText.length > 0 ? this.vm.usageText : 'MobileAgent')
        .fontSize(12)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.text_secondary'))
        .width('100%')
        .maxLines(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .margin({ top: 4 })
      Button('Cancel')
        .height(32)
        .fontSize(14)
        .fontFamily(APP_FONT)
        .margin({ top: 12 })
        .backgroundColor($r('app.color.text_secondary'))
        .onClick(() => {
          this.vm.cancel();
        })
    }
    .width('100%')
    .flexShrink(0)
    .padding({ left: 16, right: 16, top: 16, bottom: 8 })
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  transcript() {
    List({ scroller: this.scroller, space: 12 }) {
      ForEach(this.vm.lines, (item: ChatLine) => {
        ListItem() {
          this.transcriptLine(item)
        }
      }, (item: ChatLine) => item.key)
      ListItem() {
        StreamingTurn({ vm: this.vm })
      }
    }
    .layoutWeight(1)
    .width('100%')
    .padding({ left: 16, right: 16, bottom: 8 })
    .alignListItem(ListItemAlign.Start)
    .onScrollIndex((start: number, end: number) => {
      const total = this.vm.lines.length + 1;
      const atBottom = end >= total - 1;
      const scrollingUp = end < this.lastEndIndex;
      this.lastEndIndex = end;
      if (atBottom) {
        this.followBottom = true;
      } else if (scrollingUp) {
        this.followBottom = false;
      }
    })
  }

  @Builder
  transcriptLine(item: ChatLine) {
    if (item.role === 'user') {
      this.userCard(item.text)
    } else if (item.role === 'thinking') {
      this.thinkingBlock(item.text)
    } else if (item.role === 'tool_call') {
      this.toolSummaryLine(item.text, item.error)
    } else if (item.role === 'system') {
      this.systemLine(item.text)
    } else {
      this.assistantText(item.text)
    }
  }

  @Builder
  userCard(text: string) {
    Column() {
      Text('You')
        .fontSize(12)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.accent'))
      this.wrappedText(text, 15, $r('app.color.text_primary'))
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .margin({ top: 12 })
  }

  @Builder
  assistantText(text: string) {
    Column() {
      AgentMarkdown({ content: text })
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .margin({ top: 12 })
  }

  @Builder
  thinkingBlock(text: string) {
    Column() {
      Text('Thinking')
        .fontSize(12)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.text_secondary'))
      this.wrappedText(text, 13, $r('app.color.text_secondary'))
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .margin({ top: 12 })
  }

  @Builder
  wrappedText(text: string, size: number, color: ResourceColor) {
    Column() {
      ForEach(textChunks(text), (part: string, index: number) => {
        Text(part)
          .fontSize(size)
          .fontFamily(APP_FONT)
          .fontColor(color)
          .width('100%')
          .wordBreak(WordBreak.BREAK_ALL)
          .copyOption(CopyOptions.InApp)
          .margin({ top: index === 0 ? 4 : 0 })
      }, (part: string, index: number) => `${index}:${part.length}`)
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  toolSummaryLine(text: string, error: boolean) {
    Text(error ? `${text}  failed` : text)
      .fontSize(13)
      .fontFamily(APP_FONT)
      .fontColor(error ? $r('app.color.danger') : $r('app.color.text_secondary'))
      .width('100%')
      .wordBreak(WordBreak.BREAK_ALL)
      .copyOption(CopyOptions.InApp)
      .margin({ top: 8 })
  }

  @Builder
  systemLine(text: string) {
    Text(text)
      .fontSize(12)
      .fontFamily(APP_FONT)
      .fontColor($r('app.color.text_secondary'))
      .width('100%')
      .textAlign(TextAlign.Center)
      .wordBreak(WordBreak.BREAK_ALL)
  }

  @Builder
  inlineCards() {
    Column() {
      if (this.vm.hitlVisible) {
        this.hitlCard()
      }
      if (this.vm.toolVisible) {
        this.toolCard()
      }
    }
    .width('100%')
    .flexShrink(0)
    .padding({ left: 16, right: 16 })
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  hitlCard() {
    Column() {
      Text(`Approval · ${this.vm.hitlRisk}`)
        .fontSize(13)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.danger'))
      Text(this.vm.hitlSummary)
        .fontSize(14)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.text_primary'))
        .width('100%')
        .margin({ top: 6 })
        .wordBreak(WordBreak.BREAK_ALL)
      Row() {
        Button('Reject')
          .height(32)
          .flexShrink(0)
          .backgroundColor($r('app.color.danger'))
          .onClick(() => {
            this.vm.decide(false);
          })
        Button('Approve')
          .height(32)
          .flexShrink(0)
          .margin({ left: 8 })
          .backgroundColor($r('app.color.accent'))
          .onClick(() => {
            this.vm.decide(true);
          })
      }
      .margin({ top: 8 })
    }
    .width('100%')
    .padding(12)
    .alignItems(HorizontalAlign.Start)
    .borderRadius(12)
    .backgroundColor($r('app.color.chat_result_error'))
  }

  @Builder
  toolCard() {
    Column() {
      Text('Device action')
        .fontSize(13)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.text_secondary'))
      Text(this.vm.toolSummary)
        .fontSize(13)
        .fontFamily(APP_FONT)
        .fontColor($r('app.color.text_primary'))
        .width('100%')
        .margin({ top: 6 })
        .wordBreak(WordBreak.BREAK_ALL)
      Button('Mark unsupported')
        .height(32)
        .margin({ top: 8 })
        .backgroundColor($r('app.color.text_secondary'))
        .onClick(() => {
          this.vm.rejectTool();
        })
    }
    .width('100%')
    .padding(12)
    .margin({ top: this.vm.hitlVisible ? 8 : 0 })
    .alignItems(HorizontalAlign.Start)
    .borderRadius(12)
    .backgroundColor($r('app.color.chat_tool'))
  }

  @Builder
  composer() {
    Row() {
      TextArea({ text: this.vm.draft, placeholder: 'Message' })
        .layoutWeight(1)
        .height('auto')
        .minLines(1)
        .maxLines(4, { overflowMode: MaxLinesMode.SCROLL })
        .textOverflow(TextOverflow.Clip)
        .constraintSize({ maxHeight: 112 })
        .wordBreak(WordBreak.BREAK_ALL)
        .fontSize(15)
        .fontFamily(APP_FONT)
        .backgroundColor($r('app.color.card_background'))
        .onChange((value: string) => {
          this.vm.draft = value;
        })
      Button('Send')
        .height(40)
        .width(88)
        .flexShrink(0)
        .margin({ left: 8 })
        .backgroundColor($r('app.color.accent'))
        .onClick(() => {
          this.vm.send();
        })
    }
    .width('100%')
    .flexShrink(0)
    .padding(16)
    .alignItems(VerticalAlign.Bottom)
  }

  private sessionTitle(): string {
    for (let i = 0; i < this.vm.sessions.length; i++) {
      if (this.vm.sessions[i].id === this.vm.selectedId) {
        return this.vm.sessions[i].title;
      }
    }
    return 'MobileAgent';
  }
}

@Component
struct StreamingTurn {
  @ObjectLink @Watch('onLiveTextChanged') vm: AgentViewModel;
  private controller: MarkdownController = new MarkdownController({ typingSpeed: 25 });
  private engine: BaseEngine = new BaseEngine();
  private ready: boolean = false;
  private started: boolean = false;

  build() {
    Column() {
      if (this.vm.liveThinking.length > 0) {
        Column() {
          Text('Thinking')
            .fontSize(12)
            .fontFamily(APP_FONT)
            .fontColor($r('app.color.text_secondary'))
          Text(this.vm.liveThinking)
            .fontSize(13)
            .fontFamily(APP_FONT)
            .fontColor($r('app.color.text_secondary'))
            .width('100%')
            .margin({ top: 4 })
            .wordBreak(WordBreak.BREAK_ALL)
            .copyOption(CopyOptions.InApp)
        }
        .width('100%')
        .alignItems(HorizontalAlign.Start)
        .margin({ top: 12 })
      }
      if (this.vm.liveText.length > 0) {
        Column() {
          AgentMarkdown({
            controller: this.controller,
            engine: this.engine,
            mode: EMarkdownMode.Typing,
            content: '',
            onReady: () => {
              this.ready = true;
              this.pushLiveText();
            },
          })
        }
        .width('100%')
        .alignItems(HorizontalAlign.Start)
        .margin({ top: 12 })
      }
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
  }

  private onLiveTextChanged(): void {
    if (this.ready) {
      this.pushLiveText();
    }
  }

  /**
   * 流式驱动：typing.update 的 Begin/Append 语义是"传入完整累积文本"，
   * 引擎按已显示 offset 续打（embed.ets: offset = min(content.length, target.length)）。
   * 因此这里每次都推全量 liveText，首轮 Begin 重置，后续 Append 续打。
   */
  private pushLiveText(): void {
    const full = this.vm.liveText;
    if (full.length === 0) {
      return;
    }
    this.controller.typing.update(full, this.started ? ETypingMode.Append : ETypingMode.Begin);
    this.started = true;
  }
}

