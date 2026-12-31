export interface UsageJson {
  input_tokens?: number;
  output_tokens?: number;
  cache_creation_input_tokens?: number;
  cache_read_input_tokens?: number;
}

export interface SessionJson {
  session_id: string;
  title: string;
  state: string;
  next_seq: number;
}

export interface ContentBlockJson {
  type?: string;
  text?: string;
  thinking?: string;
  name?: string;
  id?: string;
}

export interface EventJson {
  session_id: string;
  seq: number;
  kind: string;
  payload: object;
  created_at_ms: number;
}

export interface AgentEventJson {
  type: string;
  request_id?: string;
  session?: SessionJson;
  session_id?: string;
  seq?: number;
  state?: string;
  delta?: string;
  call_id?: string;
  action?: object;
  approval_id?: string;
  summary?: string;
  risk_level?: string;
  usage?: UsageJson;
  code?: string;
  message?: string;
}

export interface QueryJson {
  type: string;
  protocol_version?: number;
  engine_version?: string;
  sessions?: SessionJson[];
  session_id?: string;
  events?: EventJson[];
  code?: string;
  message?: string;
}

export class ProviderJson {
  base_url: string = '';
  api_key: string = '';
  auth_mode: string = 'x_api_key';
  model: string = '';
  anthropic_version: string = '2023-06-01';
  anthropic_beta: string[] = [];
  enable_prompt_caching: boolean = true;
  enable_thinking: boolean = true;
}

export class PingQuery {
  type: string = 'ping';
}

export class ListSessionsQuery {
  type: string = 'list_sessions';
}

export class ListEventsQuery {
  type: string = 'list_events';
  session_id: string = '';
  after_seq: number = 0;
  limit: number = 200;
}

export class CreateSessionCommand {
  type: string = 'create_session';
  request_id: string = '';
  title: string = '';
}

export class SendMessageCommand {
  type: string = 'send_message';
  session_id: string = '';
  text: string = '';
  attachments: string[] = [];
}

export class CancelTurnCommand {
  type: string = 'cancel_turn';
  session_id: string = '';
}

export class HitlDecisionCommand {
  type: string = 'hitl_decision';
  session_id: string = '';
  approval_id: string = '';
  approved: boolean = false;
}

export class ToolErrorPayload {
  error: string = '';
}

export class HostToolResultCommand {
  type: string = 'host_tool_result';
  session_id: string = '';
  call_id: string = '';
  ok: boolean = false;
  payload: ToolErrorPayload = new ToolErrorPayload();
}

interface UserPayload {
  text?: string;
}

interface AssistantPayload {
  content?: ContentBlockJson[];
}

interface ToolPayload {
  tool_name?: string;
  is_error?: boolean;
}

export function describeEvent(kind: string, payload: object): string {
  if (kind === 'user_message') {
    const user = payload as UserPayload;
    return user.text ?? '';
  }
  if (kind === 'assistant_message') {
    const assistant = payload as AssistantPayload;
    const blocks = assistant.content;
    if (blocks === undefined) {
      return '';
    }
    let text = '';
    for (let i = 0; i < blocks.length; i++) {
      const block = blocks[i];
      if (block.type === 'text' && block.text !== undefined) {
        text += block.text;
      } else if (block.type === 'thinking' && block.thinking !== undefined) {
        text += `[thinking] ${block.thinking}\n`;
      } else if (block.type === 'tool_use' && block.name !== undefined) {
        text += `[tool] ${block.name}\n`;
      }
    }
    return text;
  }
  if (kind === 'tool_result') {
    const tool = payload as ToolPayload;
    const name = tool.tool_name ?? 'tool';
    return tool.is_error === true ? `${name} failed` : `${name} ok`;
  }
  if (kind === 'usage') {
    return 'usage';
  }
  return kind;
}
