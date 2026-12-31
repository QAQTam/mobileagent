import { AgentViewModel, SessionRow } from '../viewmodel/AgentViewModel';
import { APP_FONT } from '../common/Fonts';

@Component
export struct SessionPane {
  @ObjectLink vm: AgentViewModel;

  build() {
    Column() {
      Row() {
        Text('Sessions')
          .fontSize(20)
          .fontFamily(APP_FONT)
          .fontWeight(FontWeight.Medium)
          .fontColor($r('app.color.text_primary'))
          .layoutWeight(1)
        Button('New')
          .height(32)
          .fontSize(14)
          .fontFamily(APP_FONT)
          .backgroundColor($r('app.color.accent'))
          .onClick(() => {
            this.vm.createSession();
          })
      }
      .width('100%')
      .padding(16)

      List({ space: 8 }) {
        ForEach(this.vm.sessions, (item: SessionRow) => {
          ListItem() {
            Column() {
              Text(item.title)
                .fontSize(16)
                .fontFamily(APP_FONT)
                .fontColor($r('app.color.text_primary'))
                .maxLines(1)
                .textOverflow({ overflow: TextOverflow.Ellipsis })
              Text(item.state)
                .fontSize(12)
                .fontFamily(APP_FONT)
                .fontColor($r('app.color.text_secondary'))
                .margin({ top: 4 })
            }
            .alignItems(HorizontalAlign.Start)
            .width('100%')
            .padding(12)
            .borderRadius(12)
            .borderWidth(item.id === this.vm.selectedId ? 1 : 0)
            .borderColor($r('app.color.accent'))
            .backgroundColor(item.id === this.vm.selectedId ? $r('app.color.page_background') : $r('app.color.card_background'))
            .onClick(() => {
              this.vm.select(item.id);
            })
          }
        }, (item: SessionRow) => item.id)
      }
      .layoutWeight(1)
      .width('100%')
      .padding({ left: 12, right: 12, bottom: 12 })

      Column() {
        Text(this.vm.status)
          .fontSize(12)
          .fontFamily(APP_FONT)
          .fontColor($r('app.color.text_secondary'))
          .width('100%')
        Button('Settings')
          .width('100%')
          .height(36)
          .fontSize(14)
          .fontFamily(APP_FONT)
          .margin({ top: 8 })
          .backgroundColor($r('app.color.accent'))
          .onClick(() => {
            this.vm.toggleSettings();
          })
      }
      .width('100%')
      .flexShrink(0)
      .padding({ left: 16, right: 16, top: 8, bottom: 16 })
      .alignItems(HorizontalAlign.Start)
    }
    .width('100%')
    .height('100%')
    .backgroundColor($r('app.color.sidebar_background'))
    .alignItems(HorizontalAlign.Start)
  }
}
