import { AgentViewModel, ChatLine } from '../viewmodel/AgentViewModel';

@Component
export struct ChatPane {
  @ObjectLink vm: AgentViewModel;

  build() {
    Column() {
      Column() {
        Text(this.vm.usageText.length > 0 ? this.vm.usageText : 'MobileAgent')
          .fontSize(14)
          .fontColor($r('app.color.text_secondary'))
          .width('100%')
          .maxLines(1)
          .textOverflow({ overflow: TextOverflow.Ellipsis })
        Row() {
          Button('Cancel')
            .width(120)
            .height(36)
            .fontSize(14)
            .backgroundColor($r('app.color.text_secondary'))
            .onClick(() => {
              this.vm.cancel();
            })
          Button(this.vm.showSettings ? 'Close' : 'Settings')
            .width(140)
            .height(36)
            .fontSize(14)
            .margin({ left: 8 })
            .backgroundColor($r('app.color.accent'))
            .onClick(() => {
              this.vm.toggleSettings();
            })
        }
        .margin({ top: 8 })
      }
      .width('100%')
      .padding(16)
      .alignItems(HorizontalAlign.Start)

      if (this.vm.showSettings) {
        this.settingsForm()
      } else {
        this.transcript()
      }
    }
    .width('100%')
    .height('100%')
    .backgroundColor($r('app.color.page_background'))
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  transcript() {
    Column() {
      List({ space: 8 }) {
        ForEach(this.vm.lines, (item: ChatLine) => {
          ListItem() {
            this.transcriptLine(item)
          }
        }, (item: ChatLine) => item.key)
      }
      .layoutWeight(1)
      .width('100%')
      .padding({ left: 16, right: 16 })

      if (this.vm.liveThinking.length > 0 || this.vm.liveText.length > 0) {
        Scroll() {
          Column() {
            if (this.vm.liveThinking.length > 0) {
              this.thinkingBlock(this.vm.liveThinking)
            }
            if (this.vm.liveText.length > 0) {
              this.assistantText(this.vm.liveText)
            }
          }
          .width('100%')
          .alignItems(HorizontalAlign.Start)
        }
        .width('100%')
        .constraintSize({ maxHeight: 200 })
        .scrollable(ScrollDirection.Vertical)
        .scrollBar(BarState.Off)
        .padding({ left: 16, right: 16, top: 8 })
      }
      if (this.vm.hitlVisible) {
        this.hitlCard()
      }
      if (this.vm.toolVisible) {
        this.toolCard()
      }

      Column() {
        TextInput({ text: this.vm.draft, placeholder: 'Message' })
          .width('100%')
          .height(40)
          .onChange((value: string) => {
            this.vm.draft = value;
          })
        Button('Send')
          .width(120)
          .height(40)
          .margin({ top: 8 })
          .backgroundColor($r('app.color.accent'))
          .onClick(() => {
            this.vm.send();
          })
      }
      .width('100%')
      .alignItems(HorizontalAlign.Start)
      .width('100%')
      .padding(16)
    }
    .width('100%')
    .layoutWeight(1)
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
        Text(text)
          .fontSize(15)
          .fontColor($r('app.color.text_primary'))
          .margin({ top: 4 })
          .width('100%')
      }
      .alignItems(HorizontalAlign.Start)
      .width('78%')
      .padding(12)
      .borderRadius(12)
      .backgroundColor($r('app.color.chat_user'))
    }
    .width('100%')
    .justifyContent(FlexAlign.End)
  }

  @Builder
  assistantText(text: string) {
    Text(text)
      .fontSize(15)
      .fontColor($r('app.color.text_primary'))
      .width('100%')
      .margin({ top: 8 })
  }

  @Builder
  thinkingBlock(text: string) {
    Column() {
      Text('Thinking')
        .fontSize(11)
        .fontColor($r('app.color.text_secondary'))
      Text(text)
        .fontSize(13)
        .fontColor($r('app.color.text_secondary'))
        .width('100%')
        .margin({ top: 2 })
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .margin({ top: 8 })
  }

  @Builder
  toolSummaryLine(text: string, error: boolean) {
    Text(error ? `${text}  failed` : text)
      .fontSize(13)
      .fontColor(error ? $r('app.color.danger') : $r('app.color.text_secondary'))
      .maxLines(2)
      .textOverflow({ overflow: TextOverflow.Ellipsis })
      .width('100%')
      .margin({ top: 6 })
  }

  @Builder
  systemLine(text: string) {
    Text(text)
      .fontSize(12)
      .fontColor($r('app.color.text_secondary'))
      .width('100%')
      .textAlign(TextAlign.Center)
      .margin({ top: 8 })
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
        .margin({ top: 6 })
      Row() {
        Button('Reject')
          .height(32)
          .backgroundColor($r('app.color.danger'))
          .onClick(() => {
            this.vm.decide(false);
          })
        Button('Approve')
          .height(32)
          .margin({ left: 8 })
          .backgroundColor($r('app.color.accent'))
          .onClick(() => {
            this.vm.decide(true);
          })
      }
      .margin({ top: 8 })
    }
    .width('100%')
    .padding(16)
    .alignItems(HorizontalAlign.Start)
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
        .margin({ top: 6 })
      Button('Mark unsupported')
        .height(32)
        .margin({ top: 8 })
        .backgroundColor($r('app.color.text_secondary'))
        .onClick(() => {
          this.vm.rejectTool();
        })
    }
    .width('100%')
    .padding(16)
    .alignItems(HorizontalAlign.Start)
  }

  @Builder
  settingsForm() {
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
        .margin({ top: 8 })
      TextInput({ text: this.vm.apiKeyDraft, placeholder: this.vm.keyStored ? 'Leave blank to keep the saved key' : 'API key (stored in HUKS)' })
        .type(InputType.Password)
        .width('100%')
        .margin({ top: 8 })
        .onChange((value: string) => {
          this.vm.apiKeyDraft = value;
        })
      Row() {
        Button('x-api-key')
          .height(32)
          .backgroundColor(this.vm.authMode === 'x_api_key' ? $r('app.color.accent') : $r('app.color.text_secondary'))
          .onClick(() => {
            this.vm.authMode = 'x_api_key';
          })
        Button('Bearer')
          .height(32)
          .margin({ left: 8 })
          .backgroundColor(this.vm.authMode === 'bearer' ? $r('app.color.accent') : $r('app.color.text_secondary'))
          .onClick(() => {
            this.vm.authMode = 'bearer';
          })
        Button(this.vm.thinking ? 'Thinking on' : 'Thinking off')
          .height(32)
          .margin({ left: 8 })
          .backgroundColor($r('app.color.text_secondary'))
          .onClick(() => {
            this.vm.thinking = !this.vm.thinking;
          })
      }
      .margin({ top: 12 })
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
        .margin({ top: 12 })
    }
    .width('100%')
    .layoutWeight(1)
    .padding(16)
    .alignItems(HorizontalAlign.Start)
  }
}
