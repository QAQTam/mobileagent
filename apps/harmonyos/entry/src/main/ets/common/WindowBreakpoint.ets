import { window } from '@kit.ArkUI';

export class WindowBreakpoint {
  private static windowClass: window.Window | null = null;

  static bind(uiContext: UIContext, mainWindow: window.Window): void {
    WindowBreakpoint.windowClass = mainWindow;
    WindowBreakpoint.publish(uiContext);
    mainWindow.on('windowSizeChange', () => {
      WindowBreakpoint.publish(uiContext);
    });
  }

  static unbind(): void {
    if (WindowBreakpoint.windowClass !== null) {
      WindowBreakpoint.windowClass.off('windowSizeChange');
      WindowBreakpoint.windowClass = null;
    }
  }

  private static publish(uiContext: UIContext): void {
    AppStorage.setOrCreate('currentWidthBreakpoint', uiContext.getWindowWidthBreakpoint());
    AppStorage.setOrCreate('currentHeightBreakpoint', uiContext.getWindowHeightBreakpoint());
  }
}
