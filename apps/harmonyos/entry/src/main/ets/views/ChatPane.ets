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
            this.bubble(item.role, item.kind, item.text, item.error)
          }
        }, (item: ChatLine) => item.key)
      }
      .layoutWeight(1)
      .width('100%')
      .padding({ left: 16, right: 16 })

      if (this.vm.liveThinking.length > 0 || this.vm.liveText.length > 0) {
        Column() {
          if (this.vm.liveThinking.length > 0) {
            this.bubble('thinking', 'Thinking', this.vm.liveThinking, false)
          }
          if (this.vm.liveText.length > 0) {
            this.bubble('assistant', 'Assistant', this.vm.liveText, false)
          }
        }
        .width('100%')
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
  bubble(role: string, label: string, text: string, error: boolean) {
    Row() {
      Column() {
        Text(label)
          .fontSize(11)
          .fontColor(error ? $r('app.color.danger') : this.labelColor(role))
        Text(text)
          .fontSize(role === 'thinking' || role === 'system' ? 13 : 15)
          .fontColor(role === 'thinking' || role === 'system' ? $r('app.color.text_secondary') : $r('app.color.text_primary'))
          .margin({ top: 4 })
          .width('100%')
      }
      .alignItems(HorizontalAlign.Start)
      .width(role === 'user' ? '78%' : '100%')
      .padding(12)
      .borderRadius(12)
      .backgroundColor(this.fillColor(role, error))
    }
    .width('100%')
    .justifyContent(this.bubbleAlign(role))
  }

  private fillColor(role: string, error: boolean): ResourceColor {
    if (error) {
      return $r('app.color.chat_result_error');
    }
    if (role === 'user') {
      return $r('app.color.chat_user');
    }
    if (role === 'thinking') {
      return $r('app.color.chat_thinking');
    }
    if (role === 'system') {
      return $r('app.color.chat_system');
    }
    if (role === 'tool_call') {
      return $r('app.color.chat_tool');
    }
    if (role === 'tool_result') {
      return $r('app.color.chat_result');
    }
    return $r('app.color.chat_assistant');
  }

  private labelColor(role: string): ResourceColor {
    if (role === 'user' || role === 'tool_call' || role === 'assistant') {
      return $r('app.color.accent');
    }
    return $r('app.color.text_secondary');
  }

  private bubbleAlign(role: string): FlexAlign {
    if (role === 'user') {
      return FlexAlign.End;
    }
    if (role === 'system') {
      return FlexAlign.Center;
    }
    return FlexAlign.Start;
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
      TextInput({ text: this.vm.apiKey, placeholder: 'API key (stored in HUKS)' })
        .type(InputType.Password)
        .width('100%')
        .margin({ top: 8 })
        .onChange((value: string) => {
          this.vm.apiKey = value;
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
      Text('Saving recreates the engine. Sessions stay in the append-only store. The API key is encrypted with a HUKS AES-GCM key and is not written into session events.')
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
