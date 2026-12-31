import { common } from '@kit.AbilityKit';
import { preferences } from '@kit.ArkData';
import { util } from '@kit.ArkTS';
import { cryptoFramework } from '@kit.CryptoArchitectureKit';
import { huks } from '@kit.UniversalKeystoreKit';

const PREF_NAME = 'mobileagent';
const KEY_ALIAS = 'mobileagent_api_key_aes';
const AEAD_TAG_LEN = 16;

export class ProviderSettings {
  baseUrl: string = 'https://api.anthropic.com';
  model: string = 'claude-sonnet-4-5';
  authMode: string = 'x_api_key';
  enableThinking: boolean = true;
  apiKey: string = '';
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
    const settings = new ProviderSettings();
    const pref = await preferences.getPreferences(this.context, PREF_NAME);
    settings.baseUrl = readString(await pref.get('base_url', settings.baseUrl), settings.baseUrl);
    settings.model = readString(await pref.get('model', settings.model), settings.model);
    settings.authMode = readString(await pref.get('auth_mode', settings.authMode), settings.authMode);
    settings.enableThinking = readString(await pref.get('enable_thinking', 'true'), 'true') !== 'false';
    const iv = readString(await pref.get('api_key_iv', ''), '');
    const cipher = readString(await pref.get('api_key_cipher', ''), '');
    if (iv.length > 0 && cipher.length > 0) {
      settings.apiKey = await decryptKey(iv, cipher);
    }
    return settings;
  }

  async save(settings: ProviderSettings): Promise<void> {
    const pref = await preferences.getPreferences(this.context, PREF_NAME);
    await pref.put('base_url', settings.baseUrl);
    await pref.put('model', settings.model);
    await pref.put('auth_mode', settings.authMode);
    await pref.put('enable_thinking', settings.enableThinking ? 'true' : 'false');
    if (settings.apiKey.length === 0) {
      await pref.delete('api_key_iv');
      await pref.delete('api_key_cipher');
    } else {
      const sealed = await encryptKey(settings.apiKey);
      await pref.put('api_key_iv', sealed.iv);
      await pref.put('api_key_cipher', sealed.cipher);
    }
    await pref.flush();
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
