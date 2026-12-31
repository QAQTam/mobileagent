import { common } from '@kit.AbilityKit';
import { ChatPane } from '../views/ChatPane';
import { SessionPane } from '../views/SessionPane';
import { SettingsCard } from '../views/SettingsCard';
import { AgentViewModel } from '../viewmodel/AgentViewModel';

@Entry
@Component
struct Index {
  @State vm: AgentViewModel = new AgentViewModel();
  @StorageProp('currentWidthBreakpoint') @Watch('syncSidebar') widthBp: WidthBreakpoint = WidthBreakpoint.WIDTH_LG;
  @State showSidebar: boolean = true;
  private compactSidebar: boolean = false;

  aboutToAppear(): void {
    const host = this.getUIContext().getHostContext() as common.UIAbilityContext;
    this.vm.attach(host);
    const current = this.getUIContext().getWindowWidthBreakpoint();
    AppStorage.setOrCreate('currentWidthBreakpoint', current);
    this.applySidebar(current);
  }

  aboutToDisappear(): void {
    this.vm.detach();
  }

  syncSidebar(): void {
    this.applySidebar(this.widthBp);
  }

  private applySidebar(bp: WidthBreakpoint): void {
    const compact = bp === WidthBreakpoint.WIDTH_XS || bp === WidthBreakpoint.WIDTH_SM;
    if (compact === this.compactSidebar) {
      return;
    }
    this.compactSidebar = compact;
    this.showSidebar = !compact;
  }

  private sidebarType(): SideBarContainerType {
    if (this.widthBp === WidthBreakpoint.WIDTH_XS || this.widthBp === WidthBreakpoint.WIDTH_SM) {
      return SideBarContainerType.Overlay;
    }
    return SideBarContainerType.Embed;
  }

  private sidebarWidth(): number | string {
    if (this.widthBp === WidthBreakpoint.WIDTH_XS || this.widthBp === WidthBreakpoint.WIDTH_SM) {
      return '80%';
    }
    return 280;
  }

  private sidebarMaxWidth(): number {
    if (this.widthBp === WidthBreakpoint.WIDTH_XS || this.widthBp === WidthBreakpoint.WIDTH_SM) {
      return 480;
    }
    return 320;
  }

  build() {
    Stack() {
      SideBarContainer(this.sidebarType()) {
        Column() {
          SessionPane({ vm: this.vm })
        }
        .width('100%')
        .height('100%')

        ChatPane({ vm: this.vm })
          .width('100%')
          .height('100%')
      }
    .showSideBar(this.showSidebar)
    .sideBarWidth(this.sidebarWidth())
    .minSideBarWidth(240)
    .maxSideBarWidth(this.sidebarMaxWidth())
    .minContentWidth(360)
    .controlButton({ left: 12, top: 12 })
    .onChange((shown: boolean) => {
      this.showSidebar = shown;
    })
    .divider({ strokeWidth: 1, color: $r('app.color.chat_system') })
    .width('100%')
    .height('100%')

      if (this.vm.showSettings) {
        Stack() {
          Column()
            .width('100%')
            .height('100%')
            .backgroundColor('#66000000')
            .onClick(() => {
              this.vm.showSettings = false;
            })
          Column() {
            SettingsCard({ vm: this.vm })
          }
          .width('100%')
          .height('100%')
          .justifyContent(FlexAlign.Center)
          .hitTestBehavior(HitTestMode.Transparent)
        }
        .width('100%')
        .height('100%')
      }
    }
    .width('100%')
    .height('100%')
  }
}
