import { fileIo } from '@kit.CoreFileKit';
import { http } from '@kit.NetworkKit';
import { util } from '@kit.ArkTS';
import { ToolResultPayload } from '../model/Wire';

interface BridgeResponseJson {
  ok?: boolean;
  payload?: BridgePayloadJson;
  error?: string;
}

interface BridgePayloadJson {
  path?: string;
  mime?: string;
  screenshot_base64?: string;
}

/** Forwards `host_tool_requested` actions to the PC-side `--hdc-bridge`. */
export class DeviceBridge {
  async execute(
    baseUrl: string,
    token: string,
    callId: string,
    action: object,
    filesDir: string,
  ): Promise<ToolResultPayload> {
    const url = baseUrl.trim().replace(/\/+$/, '');
    const secret = token.trim();
    if (url.length === 0 || secret.length === 0) {
      return errorPayload('device bridge is not configured; set bridge URL and token in Settings');
    }

    const client = http.createHttp();
    try {
      const response = await client.request(`${url}/tool`, {
        method: http.RequestMethod.POST,
        header: {
          'Content-Type': 'application/json',
          'X-MobileAgent-Token': secret,
        },
        extraData: JSON.stringify({ call_id: callId, action: action }),
        connectTimeout: 5000,
        readTimeout: 30000,
      });
      const text = typeof response.result === 'string' ? response.result : '';
      const parsed = JSON.parse(text) as BridgeResponseJson;
      if (response.responseCode !== 200 || parsed.ok !== true) {
        return errorPayload(parsed.error ?? `bridge HTTP ${response.responseCode}`);
      }
      const payload = parsed.payload;
      if (payload !== undefined && payload.screenshot_base64 !== undefined) {
        const result = new ToolResultPayload();
        result.path = saveScreenshot(filesDir, callId, payload.screenshot_base64);
        result.mime = payload.mime ?? 'image/jpeg';
        return result;
      }
      const result = new ToolResultPayload();
      result.path = payload?.path;
      result.mime = payload?.mime;
      return result;
    } catch (err) {
      return errorPayload(explain(err));
    } finally {
      client.destroy();
    }
  }
}

function errorPayload(message: string): ToolResultPayload {
  const payload = new ToolResultPayload();
  payload.error = message;
  return payload;
}

function saveScreenshot(filesDir: string, callId: string, encoded: string): string {
  const dir = `${filesDir}/bridge-shots`;
  if (!dirExists(dir)) {
    fileIo.mkdirSync(dir, true);
  }
  const safe = callId.replace(/[^a-zA-Z0-9_-]/g, '_');
  const path = `${dir}/${safe}.jpg`;
  const bytes = new util.Base64Helper().decodeSync(encoded);
  const file = fileIo.openSync(path, fileIo.OpenMode.CREATE | fileIo.OpenMode.TRUNC | fileIo.OpenMode.WRITE_ONLY);
  try {
    fileIo.writeSync(file.fd, bytes.buffer as ArrayBuffer);
  } finally {
    fileIo.closeSync(file);
  }
  return path;
}

function dirExists(path: string): boolean {
  try {
    fileIo.statSync(path);
    return true;
  } catch (_err) {
    return false;
  }
}

function explain(err: Object): string {
  return JSON.stringify(err);
}
