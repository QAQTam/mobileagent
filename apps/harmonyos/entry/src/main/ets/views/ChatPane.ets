import { textChunks } from '../utils/TextChunks';
import { AgentViewModel, ChatLine } from '../viewmodel/AgentViewModel';

@Component
export struct ChatPane {
  @ObjectLink vm: AgentViewModel;
  @Prop inspectorDocked: boolean = false;

  build() {
    Column() {
      Column() {
        this.header()
        if (!this.inspectorDocked && this.vm.showSettings) {
          this.settingsForm()
        } else {
          this.transcript()
          if (!this.inspectorDocked && (this.vm.hitlVisible || this.vm.toolVisible)) {
            this.inlineCards()
          }
          this.composer()
        }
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
        .fontWeight(FontWeight.Medium)
        .fontColor($r('app.color.text_primary'))
        .width('100%')
        .maxLines(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
      Text(this.vm.usageText.length > 0 ? this.vm.usageText : 'MobileAgent')
        .fontSize(12)
        .fontColor($r('app.color.text_secondary'))
        .width('100%')
        .maxLines(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .margin({ top: 4 })
      if (!this.inspectorDocked) {
        Row() {
          Button('Cancel')
            .height(32)
            .fontSize(14)
            .flexShrink(0)
            .backgroundColor($r('app.color.text_secondary'))
            .onClick(() => {
              this.vm.cancel();
            })
          Button(this.vm.showSettings ? 'Close' : 'Settings')
            .height(32)
            .fontSize(14)
            .flexShrink(0)
            .margin({ left: 8 })
            .backgroundColor($r('app.color.accent'))
            .onClick(() => {
              this.vm.toggleSettings();
            })
        }
        .width('100%')
        .margin({ top: 12 })
      }
    }
    .width('100%')
    .flexShrink(0)
    .padding({ left: 16, right: 16, top: 16, bottom: 8 })
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  transcript() {
    List({ space: 12 }) {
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
    Row() {
      Column() {
        Text('You')
          .fontSize(11)
          .fontColor($r('app.color.accent'))
        this.wrappedText(text, 15, $r('app.color.text_primary'))
      }
      .alignItems(HorizontalAlign.Start)
      .width('72%')
      .padding(12)
      .borderRadius(12)
      .backgroundColor($r('app.color.chat_user'))
    }
    .width('100%')
    .justifyContent(FlexAlign.End)
  }

  @Builder
  assistantText(text: string) {
    Column() {
      this.wrappedText(text, 15, $r('app.color.text_primary'))
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .padding(12)
    .borderRadius(12)
    .backgroundColor($r('app.color.chat_assistant'))
  }

  @Builder
  thinkingBlock(text: string) {
    Column() {
      Text('Thinking')
        .fontSize(11)
        .fontColor($r('app.color.text_secondary'))
      this.wrappedText(text, 13, $r('app.color.text_secondary'))
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .padding(12)
    .borderRadius(12)
    .backgroundColor($r('app.color.chat_thinking'))
  }

  @Builder
  wrappedText(text: string, size: number, color: ResourceColor) {
    Column() {
      ForEach(textChunks(text), (part: string, index: number) => {
        Text(part)
          .fontSize(size)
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
      .fontColor(error ? $r('app.color.danger') : $r('app.color.text_secondary'))
      .width('100%')
      .wordBreak(WordBreak.BREAK_ALL)
      .copyOption(CopyOptions.InApp)
      .padding(12)
      .borderRadius(12)
      .backgroundColor(error ? $r('app.color.chat_result_error') : $r('app.color.chat_tool'))
  }

  @Builder
  systemLine(text: string) {
    Text(text)
      .fontSize(12)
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
        .fontColor($r('app.color.danger'))
      Text(this.vm.hitlSummary)
        .fontSize(14)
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
        .fontColor($r('app.color.text_secondary'))
      Text(this.vm.toolSummary)
        .fontSize(13)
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

  @Builder
  settingsForm() {
    Scroll() {
      Column() {
        Text('Provider')
          .fontSize(18)
          .fontColor($r('app.color.text_primary'))
        TextInput({ text: this.vm.baseUrl, placeholder: 'base_url' })
          .width('100%')
          .margin({ top: 12 })
          .onChange((value: string) => {
            this.vm.baseUrl = value;
          })
        TextInput({ text: this.vm.model, placeholder: 'model' })
          .width('100%')
          .margin({ top: 8 })
          .onChange((value: string) => {
            this.vm.model = value;
          })
        Text(this.vm.keyStored ? 'A key is saved on this device. Leave the field blank to keep it.' : 'No key saved yet.')
          .fontSize(12)
          .fontColor($r('app.color.text_secondary'))
          .width('100%')
          .margin({ top: 8 })
        TextInput({ text: this.vm.apiKeyDraft, placeholder: this.vm.keyStored ? 'Leave blank to keep the saved key' : 'API key (stored in HUKS)' })
          .type(InputType.Password)
          .width('100%')
          .margin({ top: 8 })
          .onChange((value: string) => {
            this.vm.apiKeyDraft = value;
          })
        Flex({ wrap: FlexWrap.Wrap }) {
          Button('x-api-key')
            .height(32)
            .margin({ top: 8, right: 8 })
            .backgroundColor(this.vm.authMode === 'x_api_key' ? $r('app.color.accent') : $r('app.color.text_secondary'))
            .onClick(() => {
              this.vm.authMode = 'x_api_key';
            })
          Button('Bearer')
            .height(32)
            .margin({ top: 8, right: 8 })
            .backgroundColor(this.vm.authMode === 'bearer' ? $r('app.color.accent') : $r('app.color.text_secondary'))
            .onClick(() => {
              this.vm.authMode = 'bearer';
            })
          Button(this.vm.thinking ? 'Thinking on' : 'Thinking off')
            .height(32)
            .margin({ top: 8 })
            .backgroundColor($r('app.color.text_secondary'))
            .onClick(() => {
              this.vm.thinking = !this.vm.thinking;
            })
        }
        .width('100%')
        Button('Save and restart engine')
          .height(36)
          .margin({ top: 16 })
          .backgroundColor($r('app.color.accent'))
          .onClick(() => {
            this.vm.saveSettings();
          })
        if (this.vm.keyStored) {
          Button('Clear saved key')
            .height(32)
            .margin({ top: 8 })
            .backgroundColor($r('app.color.text_secondary'))
            .onClick(() => {
              this.vm.clearStoredKey();
            })
        }
        Text('Saving recreates the engine. Address, model, and the encrypted key stay in app files across restarts. Sessions stay in the append-only store.')
          .fontSize(12)
          .fontColor($r('app.color.text_secondary'))
          .width('100%')
          .margin({ top: 12, bottom: 16 })
      }
      .width('100%')
      .alignItems(HorizontalAlign.Start)
    }
    .layoutWeight(1)
    .width('100%')
    .padding({ left: 16, right: 16 })
    .scrollable(ScrollDirection.Vertical)
    .align(Alignment.TopStart)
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
  @ObjectLink vm: AgentViewModel;

  build() {
    Column() {
      if (this.vm.liveThinking.length > 0) {
        Column() {
          Text('Thinking')
            .fontSize(11)
            .fontColor($r('app.color.text_secondary'))
          Text(this.vm.liveThinking)
            .fontSize(13)
            .fontColor($r('app.color.text_secondary'))
            .width('100%')
            .margin({ top: 4 })
            .wordBreak(WordBreak.BREAK_ALL)
            .copyOption(CopyOptions.InApp)
        }
        .width('100%')
        .alignItems(HorizontalAlign.Start)
        .padding(12)
        .borderRadius(12)
        .backgroundColor($r('app.color.chat_thinking'))
      }
      if (this.vm.liveText.length > 0) {
        Column() {
          Text(this.vm.liveText)
            .fontSize(15)
            .fontColor($r('app.color.text_primary'))
            .width('100%')
            .wordBreak(WordBreak.BREAK_ALL)
            .copyOption(CopyOptions.InApp)
        }
        .width('100%')
        .alignItems(HorizontalAlign.Start)
        .padding(12)
        .margin({ top: this.vm.liveThinking.length > 0 ? 12 : 0 })
        .borderRadius(12)
        .backgroundColor($r('app.color.chat_assistant'))
      }
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
  }
}

