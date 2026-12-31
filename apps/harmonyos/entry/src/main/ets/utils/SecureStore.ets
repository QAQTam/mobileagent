import { common } from '@kit.AbilityKit';
import { preferences } from '@kit.ArkData';
import { util } from '@kit.ArkTS';
import { fileIo } from '@kit.CoreFileKit';
import { cryptoFramework } from '@kit.CryptoArchitectureKit';
import { huks } from '@kit.UniversalKeystoreKit';

const PREF_NAME = 'mobileagent';
const FILE_NAME = 'provider.json';
const KEY_ALIAS = 'mobileagent_api_key_aes';
const AEAD_TAG_LEN = 16;

export class ProviderSettings {
  baseUrl: string = 'https://api.anthropic.com';
  model: string = 'claude-sonnet-4-5';
  authMode: string = 'x_api_key';
  enableThinking: boolean = true;
  apiKey: string = '';
  keyStored: boolean = false;
}

class SealedKey {
  iv: string = '';
  cipher: string = '';
}

export class SecureStore {
  private context: common.UIAbilityContext;

  constructor(context: common.UIAbilityContext) {
    this.context = context;
  }

  async load(): Promise<ProviderSettings> {
    const stored = readStored(this.filePath()) ?? await this.readPreferences();
    const settings = stored.toSettings();
    if (stored.api_key_iv.length > 0 && stored.api_key_cipher.length > 0) {
      settings.keyStored = true;
      try {
        settings.apiKey = await decryptKey(stored.api_key_iv, stored.api_key_cipher);
      } catch (_err) {
        settings.apiKey = '';
      }
    }
    if (!fileExists(this.filePath())) {
      this.writeStored(stored);
    }
    return settings;
  }

  async save(settings: ProviderSettings, keepStoredKey: boolean): Promise<void> {
    const stored = new StoredProvider();
    stored.base_url = settings.baseUrl;
    stored.model = settings.model;
    stored.auth_mode = settings.authMode;
    stored.enable_thinking = settings.enableThinking;
    if (settings.apiKey.length > 0) {
      const sealed = await encryptKey(settings.apiKey);
      stored.api_key_iv = sealed.iv;
      stored.api_key_cipher = sealed.cipher;
    } else if (keepStoredKey) {
      const previous = readStored(this.filePath());
      if (previous !== undefined) {
        stored.api_key_iv = previous.api_key_iv;
        stored.api_key_cipher = previous.api_key_cipher;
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

  private async readPreferences(): Promise<StoredProvider> {
    const stored = new StoredProvider();
    const pref = await preferences.getPreferences(this.context, PREF_NAME);
    stored.base_url = readString(await pref.get('base_url', stored.base_url), stored.base_url);
    stored.model = readString(await pref.get('model', stored.model), stored.model);
    stored.auth_mode = readString(await pref.get('auth_mode', stored.auth_mode), stored.auth_mode);
    stored.enable_thinking = readString(await pref.get('enable_thinking', 'true'), 'true') !== 'false';
    stored.api_key_iv = readString(await pref.get('api_key_iv', ''), '');
    stored.api_key_cipher = readString(await pref.get('api_key_cipher', ''), '');
    return stored;
  }

  private async writePreferences(stored: StoredProvider): Promise<void> {
    const pref = await preferences.getPreferences(this.context, PREF_NAME);
    await pref.put('base_url', stored.base_url);
    await pref.put('model', stored.model);
    await pref.put('auth_mode', stored.auth_mode);
    await pref.put('enable_thinking', stored.enable_thinking ? 'true' : 'false');
    if (stored.api_key_iv.length === 0 || stored.api_key_cipher.length === 0) {
      await pref.delete('api_key_iv');
      await pref.delete('api_key_cipher');
    } else {
      await pref.put('api_key_iv', stored.api_key_iv);
      await pref.put('api_key_cipher', stored.api_key_cipher);
    }
    await pref.flush();
  }
}

class StoredProvider {
  base_url: string = 'https://api.anthropic.com';
  model: string = 'claude-sonnet-4-5';
  auth_mode: string = 'x_api_key';
  enable_thinking: boolean = true;
  api_key_iv: string = '';
  api_key_cipher: string = '';

  toSettings(): ProviderSettings {
    const settings = new ProviderSettings();
    settings.baseUrl = this.base_url;
    settings.model = this.model;
    settings.authMode = this.auth_mode;
    settings.enableThinking = this.enable_thinking;
    return settings;
  }

  toJson(): ProviderFile {
    const json = new ProviderFile();
    json.base_url = this.base_url;
    json.model = this.model;
    json.auth_mode = this.auth_mode;
    json.enable_thinking = this.enable_thinking;
    json.api_key_iv = this.api_key_iv;
    json.api_key_cipher = this.api_key_cipher;
    return json;
  }
}

class ProviderFile {
  base_url: string = '';
  model: string = '';
  auth_mode: string = '';
  enable_thinking: boolean = true;
  api_key_iv: string = '';
  api_key_cipher: string = '';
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
  stored.api_key_iv = parsed.api_key_iv ?? '';
  stored.api_key_cipher = parsed.api_key_cipher ?? '';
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

async function encryptKey(plain: string): Promise<SealedKey> {
  await ensureKey();
  const nonce = cryptoFramework.createRandom().generateRandomSync(12).data;
  const input = new util.TextEncoder().encodeInto(plain);
  const packed = await crypt(huks.HuksKeyPurpose.HUKS_KEY_PURPOSE_ENCRYPT, nonce, input, undefined);
  const sealed = new SealedKey();
  const helper = new util.Base64Helper();
  sealed.iv = helper.encodeToStringSync(nonce);
  sealed.cipher = helper.encodeToStringSync(packed);
  return sealed;
}

async function decryptKey(ivB64: string, cipherB64: string): Promise<string> {
  await ensureKey();
  const helper = new util.Base64Helper();
  const nonce = helper.decodeSync(ivB64);
  const packed = helper.decodeSync(cipherB64);
  if (packed.byteLength <= AEAD_TAG_LEN) {
    throw new Error('ciphertext is shorter than the GCM tag');
  }
  const cipherLen = packed.byteLength - AEAD_TAG_LEN;
  const cipher = packed.subarray(0, cipherLen);
  const tag = packed.subarray(cipherLen);
  const plain = await crypt(huks.HuksKeyPurpose.HUKS_KEY_PURPOSE_DECRYPT, nonce, cipher, tag);
  return new util.TextDecoder().decodeToString(plain);
}

async function ensureKey(): Promise<void> {
  const empty: huks.HuksOptions = { properties: [] };
  let exists = false;
  try {
    exists = await huks.isKeyItemExist(KEY_ALIAS, empty);
  } catch (_err) {
    // API 26 throws 12000011 when the alias has never been created.
    exists = false;
  }
  if (exists) {
    return;
  }
  const purpose = huks.HuksKeyPurpose.HUKS_KEY_PURPOSE_ENCRYPT | huks.HuksKeyPurpose.HUKS_KEY_PURPOSE_DECRYPT;
  const options: huks.HuksOptions = { properties: aesProperties(purpose, undefined, undefined) };
  await huks.generateKeyItem(KEY_ALIAS, options);
}

async function crypt(purpose: number, nonce: Uint8Array, input: Uint8Array,
  aeadTag: Uint8Array | undefined): Promise<Uint8Array> {
  const options: huks.HuksOptions = {
    properties: aesProperties(purpose, nonce, undefined),
    inData: input
  };
  const session = await huks.initSession(KEY_ALIAS, options);
  const updated = await huks.updateSession(session.handle, options);
  const finished = await huks.finishSession(session.handle, {
    properties: aesProperties(purpose, nonce, aeadTag),
    inData: new Uint8Array()
  });
  return concatBytes(updated.outData, finished.outData);
}

function aesProperties(purpose: number, nonce: Uint8Array | undefined,
  aeadTag: Uint8Array | undefined): Array<huks.HuksParam> {
  const properties: Array<huks.HuksParam> = [
    { tag: huks.HuksTag.HUKS_TAG_ALGORITHM, value: huks.HuksKeyAlg.HUKS_ALG_AES },
    { tag: huks.HuksTag.HUKS_TAG_KEY_SIZE, value: huks.HuksKeySize.HUKS_AES_KEY_SIZE_256 },
    { tag: huks.HuksTag.HUKS_TAG_PURPOSE, value: purpose },
    { tag: huks.HuksTag.HUKS_TAG_PADDING, value: huks.HuksKeyPadding.HUKS_PADDING_NONE },
    { tag: huks.HuksTag.HUKS_TAG_BLOCK_MODE, value: huks.HuksCipherMode.HUKS_MODE_GCM }
  ];
  if (nonce !== undefined) {
    properties.push({ tag: huks.HuksTag.HUKS_TAG_NONCE, value: nonce });
  }
  if (aeadTag !== undefined) {
    properties.push({ tag: huks.HuksTag.HUKS_TAG_AE_TAG, value: aeadTag });
  }
  return properties;
}

function concatBytes(left: Uint8Array | undefined, right: Uint8Array | undefined): Uint8Array {
  const a = left === undefined ? new Uint8Array() : left;
  const b = right === undefined ? new Uint8Array() : right;
  const out = new Uint8Array(a.byteLength + b.byteLength);
  out.set(a, 0);
  out.set(b, a.byteLength);
  return out;
}
