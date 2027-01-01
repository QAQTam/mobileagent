import { AgentViewModel } from '../viewmodel/AgentViewModel';
import { APP_FONT } from '../common/Fonts';

@Component
export struct SettingsCard {
  @ObjectLink vm: AgentViewModel;

  build() {
    Column() {
      Row() {
        Text('Provider')
          .fontSize(20)
          .fontFamily(APP_FONT)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.text_primary'))
          .layoutWeight(1)
        Button('Close')
          .height(32)
          .fontSize(14)
          .fontFamily(APP_FONT)
          .flexShrink(0)
          .backgroundColor($r('app.color.text_secondary'))
          .onClick(() => {
            this.vm.showSettings = false;
          })
      }
      .width('100%')

      Scroll() {
        Column() {
          TextInput({ text: this.vm.baseUrl, placeholder: 'base_url' })
            .width('100%')
            .margin({ top: 16 })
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
            .fontFamily(APP_FONT)
            .fontColor($r('app.color.text_secondary'))
            .width('100%')
            .margin({ top: 8 })
          TextInput({ text: this.vm.apiKeyDraft, placeholder: this.vm.keyStored ? 'Leave blank to keep the saved key' : 'API key (stored in app files)' })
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
          Text('Device bridge (PC hdc)')
            .fontSize(13)
            .fontFamily(APP_FONT)
            .fontColor($r('app.color.text_secondary'))
            .width('100%')
            .margin({ top: 16 })
          TextInput({ text: this.vm.bridgeUrl, placeholder: 'http://192.168.31.102:37842' })
            .width('100%')
            .margin({ top: 8 })
            .onChange((value: string) => {
              this.vm.bridgeUrl = value;
            })
          TextInput({ text: this.vm.bridgeToken, placeholder: 'bridge token from agent-cli' })
            .type(InputType.Password)
            .width('100%')
            .margin({ top: 8 })
            .onChange((value: string) => {
              this.vm.bridgeToken = value;
            })
          Text('Saving recreates the engine. Address, model, API key, and bridge settings stay in app files across restarts. Sessions stay in the append-only store.')
            .fontSize(12)
            .fontFamily(APP_FONT)
            .fontColor($r('app.color.text_secondary'))
            .width('100%')
            .margin({ top: 12, bottom: 8 })
        }
        .width('100%')
        .alignItems(HorizontalAlign.Start)
      }
      .layoutWeight(1)
      .width('100%')
      .scrollable(ScrollDirection.Vertical)
      .align(Alignment.TopStart)
    }
    .width('86%')
    .constraintSize({ maxWidth: 560, maxHeight: '76%' })
    .height('76%')
    .padding(20)
    .borderRadius(16)
    .backgroundColor($r('app.color.card_background'))
  }
}
