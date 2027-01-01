import { common } from '@kit.AbilityKit';
import { preferences } from '@kit.ArkData';
import { util } from '@kit.ArkTS';
import { fileIo } from '@kit.CoreFileKit';

const PREF_NAME = 'mobileagent';
const FILE_NAME = 'provider.json';

export class ProviderSettings {
  baseUrl: string = 'https://api.anthropic.com';
  model: string = 'claude-sonnet-4-5';
  authMode: string = 'x_api_key';
  enableThinking: boolean = true;
  apiKey: string = '';
  keyStored: boolean = false;
  bridgeUrl: string = '';
  bridgeToken: string = '';
}

/**
 * Provider 设置存储：单文件明文 JSON（filesDir/provider.json）。
 *
 * 设计取舍（ADR-0007）：应用沙箱下 filesDir 本就无法被其它应用读取，
 * 明文存储的威胁模型只剩 root 提权与调试通道——对自用/开发调试设备
 * 均可接受。弃用 HUKS 加密：其密钥生命周期与安装身份耦合，实测
 * 覆装更新后密文与密钥状态不同步，导致 API key 意外失效需重输。
 */
export class SecureStore {
  private context: common.UIAbilityContext;

  constructor(context: common.UIAbilityContext) {
    this.context = context;
  }

  async load(): Promise<ProviderSettings> {
    const stored = readStored(this.filePath()) ?? await this.readPreferences();
    const settings = stored.toSettings();
    settings.apiKey = stored.api_key;
    settings.keyStored = stored.api_key.length > 0;
    if (!fileExists(this.filePath()) || stored.legacySealed) {
      // 首次迁移或清理旧版 HUKS 密文残留，统一落到明文单文件。
      this.writeStored(stored);
      await this.writePreferences(stored);
    }
    return settings;
  }

  async save(settings: ProviderSettings, keepStoredKey: boolean): Promise<void> {
    const stored = new StoredProvider();
    stored.base_url = settings.baseUrl;
    stored.model = settings.model;
    stored.auth_mode = settings.authMode;
    stored.enable_thinking = settings.enableThinking;
    stored.bridge_url = settings.bridgeUrl;
    stored.bridge_token = settings.bridgeToken;
    if (settings.apiKey.length > 0) {
      stored.api_key = settings.apiKey;
    } else if (keepStoredKey) {
      const previous = readStored(this.filePath());
      if (previous !== undefined) {
        stored.api_key = previous.api_key;
      }
    }
    this.writeStored(stored);
    await this.writePreferences(stored);
  }

  private filePath(): string {
    return `${this.context.filesDir}/${FILE_NAME}`;
  }

  private writeStored(stored: StoredProvider): void {
    const path = this.filePath();
    const tmp = `${path}.tmp`;
    const text = JSON.stringify(stored.toJson());
    const file = fileIo.openSync(tmp, fileIo.OpenMode.CREATE | fileIo.OpenMode.TRUNC | fileIo.OpenMode.WRITE_ONLY);
    fileIo.writeSync(file.fd, text);
    fileIo.closeSync(file);
    if (fileExists(path)) {
      fileIo.unlinkSync(path);
    }
    fileIo.renameSync(tmp, path);
  }

  /** 旧版本经 preferences 存过设置；保留只读迁移，避免升级丢配置。 */
  private async readPreferences(): Promise<StoredProvider> {
    const stored = new StoredProvider();
    const pref = await preferences.getPreferences(this.context, PREF_NAME);
    stored.base_url = readString(await pref.get('base_url', stored.base_url), stored.base_url);
    stored.model = readString(await pref.get('model', stored.model), stored.model);
    stored.auth_mode = readString(await pref.get('auth_mode', stored.auth_mode), stored.auth_mode);
    stored.enable_thinking = readString(await pref.get('enable_thinking', 'true'), 'true') !== 'false';
    return stored;
  }

  private async writePreferences(stored: StoredProvider): Promise<void> {
    const pref = await preferences.getPreferences(this.context, PREF_NAME);
    await pref.put('base_url', stored.base_url);
    await pref.put('model', stored.model);
    await pref.put('auth_mode', stored.auth_mode);
    await pref.put('enable_thinking', stored.enable_thinking ? 'true' : 'false');
    await pref.delete('api_key_iv');
    await pref.delete('api_key_cipher');
    await pref.flush();
  }
}

class StoredProvider {
  base_url: string = 'https://api.anthropic.com';
  model: string = 'claude-sonnet-4-5';
  auth_mode: string = 'x_api_key';
  enable_thinking: boolean = true;
  api_key: string = '';
  bridge_url: string = '';
  bridge_token: string = '';
  /** 旧版 HUKS 密文残留（api_key_iv/cipher），load 时改写清理。 */
  legacySealed: boolean = false;

  toSettings(): ProviderSettings {
    const settings = new ProviderSettings();
    settings.baseUrl = this.base_url;
    settings.model = this.model;
    settings.authMode = this.auth_mode;
    settings.enableThinking = this.enable_thinking;
    settings.bridgeUrl = this.bridge_url;
    settings.bridgeToken = this.bridge_token;
    return settings;
  }

  toJson(): ProviderFile {
    const json = new ProviderFile();
    json.base_url = this.base_url;
    json.model = this.model;
    json.auth_mode = this.auth_mode;
    json.enable_thinking = this.enable_thinking;
    json.api_key = this.api_key;
    json.bridge_url = this.bridge_url;
    json.bridge_token = this.bridge_token;
    return json;
  }
}

class ProviderFile {
  base_url: string = '';
  model: string = '';
  auth_mode: string = '';
  enable_thinking: boolean = true;
  api_key: string = '';
  bridge_url?: string;
  bridge_token?: string;
  api_key_iv?: string;
  api_key_cipher?: string;
}

function readStored(path: string): StoredProvider | undefined {
  const text = readTextFile(path);
  if (text === undefined || text.length === 0) {
    return undefined;
  }
  const parsed = JSON.parse(text) as ProviderFile;
  const stored = new StoredProvider();
  if (parsed.base_url !== undefined && parsed.base_url.length > 0) {
    stored.base_url = parsed.base_url;
  }
  if (parsed.model !== undefined && parsed.model.length > 0) {
    stored.model = parsed.model;
  }
  if (parsed.auth_mode !== undefined && parsed.auth_mode.length > 0) {
    stored.auth_mode = parsed.auth_mode;
  }
  if (parsed.enable_thinking !== undefined) {
    stored.enable_thinking = parsed.enable_thinking;
  }
  stored.api_key = parsed.api_key ?? '';
  stored.bridge_url = parsed.bridge_url ?? '';
  stored.bridge_token = parsed.bridge_token ?? '';
  stored.legacySealed = (parsed.api_key_iv ?? '').length > 0 && stored.api_key.length === 0;
  return stored;
}

function readTextFile(path: string): string | undefined {
  try {
    const file = fileIo.openSync(path, fileIo.OpenMode.READ_ONLY);
    const stat = fileIo.statSync(path);
    const buf = new ArrayBuffer(stat.size);
    fileIo.readSync(file.fd, buf);
    fileIo.closeSync(file);
    return new util.TextDecoder().decodeToString(new Uint8Array(buf));
  } catch (_err) {
    return undefined;
  }
}

function fileExists(path: string): boolean {
  try {
    fileIo.statSync(path);
    return true;
  } catch (_err) {
    return false;
  }
}

function readString(value: preferences.ValueType, fallback: string): string {
  if (typeof value === 'string') {
    return value;
  }
  return fallback;
}
