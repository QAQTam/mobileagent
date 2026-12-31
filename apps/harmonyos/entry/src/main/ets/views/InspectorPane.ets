import { textChunks } from '../utils/TextChunks';
import { AgentViewModel } from '../viewmodel/AgentViewModel';

@Component
export struct InspectorPane {
  @ObjectLink vm: AgentViewModel;

  build() {
    Column() {
      Text('Inspector')
        .fontSize(20)
        .fontWeight(FontWeight.Medium)
        .fontColor($r('app.color.text_primary'))
        .width('100%')
        .maxLines(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
      Text(this.vm.usageText.length > 0 ? this.vm.usageText : 'No usage yet')
        .fontSize(12)
        .fontColor($r('app.color.text_secondary'))
        .width('100%')
        .maxLines(2)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
        .margin({ top: 4 })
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

      if (this.vm.showSettings) {
        this.settingsForm()
      } else {
        Scroll() {
          Column() {
            if (this.vm.liveThinking.length > 0) {
              this.thinkingBlock(this.vm.liveThinking)
            }
            if (this.vm.hitlVisible) {
              this.hitlCard()
            }
            if (this.vm.toolVisible) {
              this.toolCard()
            }
            if (this.vm.liveThinking.length === 0 && !this.vm.hitlVisible && !this.vm.toolVisible) {
              Text('Thinking, approvals, and device actions show up here.')
                .fontSize(13)
                .fontColor($r('app.color.text_secondary'))
                .width('100%')
                .margin({ top: 16 })
            }
          }
          .width('100%')
          .alignItems(HorizontalAlign.Start)
        }
        .layoutWeight(1)
        .width('100%')
        .scrollable(ScrollDirection.Vertical)
        .align(Alignment.TopStart)
      }
    }
    .width('100%')
    .height('100%')
    .padding(16)
    .alignItems(HorizontalAlign.Start)
    .backgroundColor($r('app.color.sidebar_background'))
  }

  @Builder
  thinkingBlock(text: string) {
    Column() {
      Text('Thinking')
        .fontSize(12)
        .fontColor($r('app.color.text_secondary'))
      ForEach(textChunks(text), (part: string, index: number) => {
        Text(part)
          .fontSize(13)
          .fontColor($r('app.color.text_primary'))
          .width('100%')
          .margin({ top: index === 0 ? 4 : 0 })
          .wordBreak(WordBreak.BREAK_ALL)
          .copyOption(CopyOptions.InApp)
      }, (part: string, index: number) => `${index}:${part.length}`)
    }
    .width('100%')
    .alignItems(HorizontalAlign.Start)
    .padding(12)
    .margin({ top: 12 })
    .borderRadius(12)
    .backgroundColor($r('app.color.chat_thinking'))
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
    .margin({ top: 12 })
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
    .margin({ top: 12 })
    .alignItems(HorizontalAlign.Start)
    .borderRadius(12)
    .backgroundColor($r('app.color.chat_tool'))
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
          .margin({ top: 12 })
      }
      .width('100%')
      .alignItems(HorizontalAlign.Start)
      .padding({ bottom: 16 })
    }
    .layoutWeight(1)
    .width('100%')
    .margin({ top: 12 })
    .scrollable(ScrollDirection.Vertical)
    .align(Alignment.TopStart)
  }
}
