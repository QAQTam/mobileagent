import { common } from '@kit.AbilityKit';
import {
  AgentEventJson,
  CancelTurnCommand,
  CreateSessionCommand,
  expandEvent,
  EventJson,
  HitlDecisionCommand,
  HostToolResultCommand,
  ListEventsQuery,
  ListSessionsQuery,
  PingQuery,
  ProviderJson,
  QueryJson,
  SendMessageCommand,
  SessionJson,
  ToolResultPayload,
  UsageJson
} from '../model/Wire';
import { AgentClient } from '../utils/AgentClient';
import { DeviceBridge } from '../utils/DeviceBridge';
import { ProviderSettings, SecureStore } from '../utils/SecureStore';

@Observed
export class SessionRow {
  id: string = '';
  title: string = '';
  state: string = '';
}

@Observed
export class ChatLine {
  key: string = '';
  role: string = '';
  kind: string = '';
  text: string = '';
  error: boolean = false;
}

@Observed
export class AgentViewModel {
  @Track sessions: SessionRow[] = [];
  @Track lines: ChatLine[] = [];
  @Track selectedId: string = '';
  @Track draft: string = '';
  @Track status: string = 'starting';
  @Track usageText: string = '';
  @Track liveText: string = '';
  @Track liveThinking: string = '';
  @Track showSettings: boolean = false;
  @Track baseUrl: string = 'https://api.anthropic.com';
  @Track model: string = 'claude-sonnet-4-5';
  @Track authMode: string = 'x_api_key';
  @Track apiKey: string = '';
  @Track apiKeyDraft: string = '';
  @Track keyStored: boolean = false;
  @Track bridgeUrl: string = '';
  @Track bridgeToken: string = '';
  @Track thinking: boolean = true;
  @Track hitlVisible: boolean = false;
  @Track hitlSummary: string = '';
  @Track hitlRisk: string = '';
  @Track toolVisible: boolean = false;
  @Track toolSummary: string = '';

  private client: AgentClient = new AgentClient();
  private bridge: DeviceBridge = new DeviceBridge();
  private store: SecureStore | null = null;
  private filesDir: string = '';
  private hitlApprovalId: string = '';
  private hitlSession: string = '';
  private toolCallId: string = '';
  private toolSession: string = '';

  async attach(context: common.UIAbilityContext): Promise<void> {
    this.filesDir = context.filesDir;
    this.store = new SecureStore(context);
    try {
      const settings = await this.store.load();
      this.applySettings(settings);
    } catch (err) {
      this.status = `settings: ${explain(err)}`;
    }
    this.openEngine();
  }

  detach(): void {
    this.client.stop();
  }

  toggleSettings(): void {
    this.showSettings = !this.showSettings;
  }

  async saveSettings(): Promise<void> {
    if (this.store === null) {
      return;
    }
    const settings = this.currentSettings();
    try {
      const typed = this.apiKeyDraft.trim();
      const keepStoredKey = typed.length === 0 && this.keyStored;
      if (typed.length > 0) {
        settings.apiKey = typed;
      }
      await this.store.save(settings, keepStoredKey);
      if (typed.length > 0) {
        this.apiKey = typed;
        this.keyStored = true;
      } else if (!keepStoredKey) {
        this.apiKey = '';
        this.keyStored = false;
      }
      this.apiKeyDraft = '';
      this.openEngine();
      this.showSettings = false;
      this.status = 'settings saved, engine restarted';
    } catch (err) {
      this.status = `save failed: ${explain(err)}`;
    }
  }

  createSession(): void {
    const command = new CreateSessionCommand();
    command.request_id = `${Date.now()}`;
    command.title = `Session ${this.sessions.length + 1}`;
    const code = this.client.dispatch(command);
    if (code !== 0) {
      this.status = `create_session failed: ${code}`;
    }
  }

  select(id: string): void {
    this.selectedId = id;
    this.liveText = '';
    this.liveThinking = '';
    this.reloadEvents();
  }

  send(): void {
    const text = this.draft.trim();
    if (text.length === 0 || this.selectedId.length === 0) {
      this.status = 'select a session and enter text';
      return;
    }
    const command = new SendMessageCommand();
    command.session_id = this.selectedId;
    command.text = text;
    const code = this.client.dispatch(command);
    if (code !== 0) {
      this.status = `send_message failed: ${code}`;
      return;
    }
    this.draft = '';
    this.liveText = '';
    this.liveThinking = '';
  }

  cancel(): void {
    if (this.selectedId.length === 0) {
      return;
    }
    const command = new CancelTurnCommand();
    command.session_id = this.selectedId;
    this.client.dispatch(command);
  }

  decide(approved: boolean): void {
    if (!this.hitlVisible) {
      return;
    }
    const command = new HitlDecisionCommand();
    command.session_id = this.hitlSession;
    command.approval_id = this.hitlApprovalId;
    command.approved = approved;
    this.client.dispatch(command);
    this.hitlVisible = false;
  }

  rejectTool(): void {
    if (!this.toolVisible) {
      return;
    }
    const command = new HostToolResultCommand();
    command.session_id = this.toolSession;
    command.call_id = this.toolCallId;
    command.ok = false;
    const payload = new ToolResultPayload();
    payload.error = 'device bridge is not configured; use Settings to set the PC bridge URL and token';
    command.payload = payload;
    this.client.dispatch(command);
    this.toolVisible = false;
  }

  private openEngine(): void {
    try {
      this.client.start(this.filesDir, this.providerOrNull(), (raw: string) => {
        this.handleEvent(raw);
      });
      this.refreshSessions();
      const pong = JSON.parse(this.client.query(new PingQuery())) as QueryJson;
      if (pong.type === 'pong') {
        this.status = `pong v${pong.protocol_version ?? 0} ${pong.engine_version ?? ''}`;
      } else {
        this.status = `${pong.code ?? 'query_failed'}: ${pong.message ?? ''}`;
      }
      if (this.selectedId.length > 0) {
        this.reloadEvents();
      }
    } catch (err) {
      this.status = `engine: ${explain(err)}`;
    }
  }

  private handleEvent(raw: string): void {
    const event = JSON.parse(raw) as AgentEventJson;
    if (event.type === 'session_created' && event.session !== undefined) {
      this.selectedId = event.session.session_id;
      this.refreshSessions();
      this.reloadEvents();
      return;
    }
    if (event.type === 'session_state_changed') {
      this.refreshSessions();
      if (event.state === 'idle' || event.state === 'error' || event.state === 'cancelled') {
        this.liveText = '';
        this.liveThinking = '';
        this.reloadEvents();
      }
      return;
    }
    if (event.type === 'assistant_text_delta') {
      this.liveText = this.liveText + (event.delta ?? '');
      return;
    }
    if (event.type === 'assistant_thinking_delta') {
      this.liveThinking = this.liveThinking + (event.delta ?? '');
      return;
    }
    if (event.type === 'usage_updated') {
      this.usageText = formatUsage(event.usage);
      return;
    }
    if (event.type === 'hitl_requested') {
      this.hitlVisible = true;
      this.hitlApprovalId = event.approval_id ?? '';
      this.hitlSession = event.session_id ?? '';
      this.hitlSummary = event.summary ?? '';
      this.hitlRisk = event.risk_level ?? '';
      return;
    }
    if (event.type === 'host_tool_requested') {
      this.forwardTool(event);
      return;
    }
    if (event.type === 'error') {
      this.status = `${event.code ?? 'error'}: ${event.message ?? ''}`;
    }
  }

  private forwardTool(event: AgentEventJson): void {
    const callId = event.call_id ?? '';
    const sessionId = event.session_id ?? '';
    if (callId.length === 0 || sessionId.length === 0) {
      return;
    }
    this.toolVisible = true;
    this.toolCallId = callId;
    this.toolSession = sessionId;
    this.toolSummary = event.action === undefined ? '' : JSON.stringify(event.action);
    this.bridge
      .execute(this.bridgeUrl, this.bridgeToken, callId, event.action ?? {}, this.filesDir)
      .then((payload: ToolResultPayload) => {
        if (!this.toolVisible || this.toolCallId !== callId) {
          return;
        }
        const command = new HostToolResultCommand();
        command.session_id = sessionId;
        command.call_id = callId;
        command.ok = payload.error === undefined || payload.error.length === 0;
        command.payload = payload;
        this.client.dispatch(command);
        this.toolVisible = false;
        if (!command.ok) {
          this.status = `device bridge: ${payload.error}`;
        }
      })
      .catch((err: Object) => {
        if (!this.toolVisible || this.toolCallId !== callId) {
          return;
        }
        this.status = `device bridge: ${explain(err)}`;
        this.toolVisible = false;
      });
  }

  private refreshSessions(): void {
    const response = JSON.parse(this.client.query(new ListSessionsQuery())) as QueryJson;
    if (response.type !== 'sessions' || response.sessions === undefined) {
      this.status = `${response.code ?? 'list_sessions'}: ${response.message ?? ''}`;
      return;
    }
    const rows: SessionRow[] = [];
    for (let i = 0; i < response.sessions.length; i++) {
      rows.push(toRow(response.sessions[i]));
    }
    this.sessions = rows;
    if (this.selectedId.length === 0 && rows.length > 0) {
      this.selectedId = rows[0].id;
      this.reloadEvents();
    }
  }

  private reloadEvents(): void {
    if (this.selectedId.length === 0) {
      this.lines = [];
      return;
    }
    const request = new ListEventsQuery();
    request.session_id = this.selectedId;
    const response = JSON.parse(this.client.query(request)) as QueryJson;
    if (response.type !== 'events' || response.events === undefined) {
      this.status = `${response.code ?? 'list_events'}: ${response.message ?? ''}`;
      return;
    }
    const lines: ChatLine[] = [];
    for (let i = 0; i < response.events.length; i++) {
      appendLines(lines, response.events[i]);
    }
    this.lines = lines;
  }

  private currentSettings(): ProviderSettings {
    const settings = new ProviderSettings();
    settings.baseUrl = this.baseUrl.trim();
    settings.model = this.model.trim();
    settings.authMode = this.authMode;
    settings.enableThinking = this.thinking;
    settings.apiKey = this.apiKey;
    settings.bridgeUrl = this.bridgeUrl;
    settings.bridgeToken = this.bridgeToken;
    return settings;
  }

  clearStoredKey(): void {
    this.apiKey = '';
    this.apiKeyDraft = '';
    this.keyStored = false;
  }

  private applySettings(settings: ProviderSettings): void {
    this.baseUrl = settings.baseUrl;
    this.model = settings.model;
    this.authMode = settings.authMode;
    this.thinking = settings.enableThinking;
    this.apiKey = settings.apiKey;
    this.keyStored = settings.keyStored || settings.apiKey.length > 0;
    this.bridgeUrl = settings.bridgeUrl;
    this.bridgeToken = settings.bridgeToken;
    this.apiKeyDraft = '';
  }

  private providerOrNull(): ProviderJson | null {
    if (!providerIsUsable(this.baseUrl, this.apiKey)) {
      return null;
    }
    const provider = new ProviderJson();
    provider.base_url = this.baseUrl;
    provider.api_key = this.apiKey;
    provider.auth_mode = this.authMode;
    provider.model = this.model;
    provider.enable_thinking = this.thinking;
    return provider;
  }
}

function providerIsUsable(baseUrl: string, apiKey: string): boolean {
  if (apiKey.trim().length > 0) {
    return true;
  }
  let base = baseUrl.trim().toLowerCase();
  while (base.endsWith('/')) {
    base = base.substring(0, base.length - 1);
  }
  return base.length > 0 && base !== 'https://api.anthropic.com' && base !== 'http://api.anthropic.com';
}

function toRow(session: SessionJson): SessionRow {
  const row = new SessionRow();
  row.id = session.session_id;
  row.title = session.title;
  row.state = session.state;
  return row;
}

function appendLines(lines: ChatLine[], event: EventJson): void {
  const pieces = expandEvent(event.kind, event.payload);
  for (let i = 0; i < pieces.length; i++) {
    const piece = pieces[i];
    if (piece.role === 'tool_result') {
      if (piece.error) {
        const last = lines.length > 0 ? lines[lines.length - 1] : undefined;
        if (last !== undefined && last.role === 'tool_call') {
          last.error = true;
        } else {
          const failed = new ChatLine();
          failed.key = `${event.seq}:${i}`;
          failed.role = 'tool_call';
          failed.kind = 'Tool call';
          failed.text = `${piece.label} failed`;
          failed.error = true;
          lines.push(failed);
        }
      }
      continue;
    }
    const line = new ChatLine();
    line.key = `${event.seq}:${i}`;
    line.role = piece.role;
    line.kind = piece.label;
    line.text = piece.text;
    line.error = piece.error;
    lines.push(line);
  }
}

function formatUsage(usage: UsageJson | undefined): string {
  if (usage === undefined) {
    return '';
  }
  const input = usage.input_tokens ?? 0;
  const output = usage.output_tokens ?? 0;
  const created = usage.cache_creation_input_tokens ?? 0;
  const read = usage.cache_read_input_tokens ?? 0;
  return `in ${input} out ${output} cache_create ${created} cache_read ${read}`;
}

function explain(err: Object): string {
  return JSON.stringify(err);
}
