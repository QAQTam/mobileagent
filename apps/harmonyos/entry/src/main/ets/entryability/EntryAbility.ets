/*
 * Copyright (c) 2026 Huawei Device Co., Ltd.
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

import { AbilityConstant, ConfigurationConstant, UIAbility, Want } from '@kit.AbilityKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { font, window } from '@kit.ArkUI';
import { WindowBreakpoint } from '../common/WindowBreakpoint';
import { FONT_FAMILY_CODE, FONT_FAMILY_TEXT } from '../common/Fonts';

const DOMAIN = 0x0000;

function registerEmbeddedFonts(): void {
  const families: font.FontOptions[] = [
    { familyName: FONT_FAMILY_TEXT, familySrc: $rawfile('fonts/GoogleSans.ttf') },
    { familyName: FONT_FAMILY_CODE, familySrc: $rawfile('fonts/GoogleSansCode.ttf') },
  ];
  for (const item of families) {
    try {
      font.registerFont(item);
      hilog.info(DOMAIN, 'testTag', 'registerFont ok: %{public}s', item.familyName as string);
    } catch (err) {
      hilog.error(DOMAIN, 'testTag', 'Failed to register font %{public}s: %{public}s',
        item.familyName as string, JSON.stringify(err));
    }
  }
  try {
    const list = font.getSystemFontList();
    hilog.info(DOMAIN, 'testTag', 'system font list has emoji: %{public}s',
      JSON.stringify(list.filter((n: string) => n.toLowerCase().includes('emoji'))));
  } catch (err) {
    hilog.error(DOMAIN, 'testTag', 'getSystemFontList failed: %{public}s', JSON.stringify(err));
  }
}

export default class EntryAbility extends UIAbility {
  onCreate(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    try {
      this.context.getApplicationContext().setColorMode(ConfigurationConstant.ColorMode.COLOR_MODE_NOT_SET);
    } catch (err) {
      hilog.error(DOMAIN, 'testTag', 'Failed to set colorMode. Cause: %{public}s', JSON.stringify(err));
    }
    registerEmbeddedFonts();
    hilog.info(DOMAIN, 'testTag', '%{public}s', 'Ability onCreate');
  }

  onDestroy(): void {
    hilog.info(DOMAIN, 'testTag', '%{public}s', 'Ability onDestroy');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    // Main window is created, set main page for this ability
    hilog.info(DOMAIN, 'testTag', '%{public}s', 'Ability onWindowStageCreate');

    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(DOMAIN, 'testTag', 'Failed to load the content. Cause: %{public}s', JSON.stringify(err));
        return;
      }
      hilog.info(DOMAIN, 'testTag', 'Succeeded in loading the content.');
      const mainWindow = windowStage.getMainWindowSync();
      WindowBreakpoint.bind(mainWindow.getUIContext(), mainWindow);
    });
  }

  onWindowStageDestroy(): void {
    WindowBreakpoint.unbind();
    hilog.info(DOMAIN, 'testTag', '%{public}s', 'Ability onWindowStageDestroy');
  }

  onForeground(): void {
    // Ability has brought to foreground
    hilog.info(DOMAIN, 'testTag', '%{public}s', 'Ability onForeground');
  }

  onBackground(): void {
    // Ability has back to background
    hilog.info(DOMAIN, 'testTag', '%{public}s', 'Ability onBackground');
  }
}