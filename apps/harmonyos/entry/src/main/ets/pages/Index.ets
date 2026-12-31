import { common } from '@kit.AbilityKit';
import { ChatPane } from '../views/ChatPane';
import { SessionPane } from '../views/SessionPane';
import { AgentViewModel } from '../viewmodel/AgentViewModel';

@Entry
@Component
struct Index {
  @State vm: AgentViewModel = new AgentViewModel();

  aboutToAppear(): void {
    const host = this.getUIContext().getHostContext() as common.UIAbilityContext;
    this.vm.attach(host);
  }

  aboutToDisappear(): void {
    this.vm.detach();
  }

  build() {
    Row() {
      if (this.vm.wide) {
        Column() {
          SessionPane({ vm: this.vm })
        }
        .width(320)
        .height('100%')

        ChatPane({ vm: this.vm })
      } else {
        Column() {
          SessionPane({ vm: this.vm })
            .height('36%')
          ChatPane({ vm: this.vm })
            .layoutWeight(1)
        }
        .width('100%')
        .height('100%')
      }
    }
    .width('100%')
    .height('100%')
    .onAreaChange((_old, next) => {
      this.vm.wide = next.width >= 600;
    })
  }
}
