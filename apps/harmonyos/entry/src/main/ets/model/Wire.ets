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
  input?: object;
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

interface ToolContentJson {
  text?: string;
}

interface ToolPayload {
  tool_name?: string;
  is_error?: boolean;
  content?: ToolContentJson[];
}

interface CompactionPayload {
  summary?: string;
}

export class ChatPiece {
  role: string = '';
  label: string = '';
  text: string = '';
  error: boolean = false;
}

function makePiece(role: string, label: string, text: string, error: boolean): ChatPiece {
  const piece = new ChatPiece();
  piece.role = role;
  piece.label = label;
  piece.text = text;
  piece.error = error;
  return piece;
}

function toolResultText(tool: ToolPayload): string {
  const content = tool.content;
  if (content === undefined) {
    return '';
  }
  let text = '';
  for (let i = 0; i < content.length; i++) {
    const item = content[i].text;
    if (item === undefined || item.length === 0) {
      continue;
    }
    if (text.length > 0) {
      text += '\n';
    }
    text += item;
  }
  return text;
}

export function expandEvent(kind: string, payload: object): ChatPiece[] {
  const pieces: ChatPiece[] = [];
  if (kind === 'user_message') {
    const text = (payload as UserPayload).text ?? '';
    if (text.length > 0) {
      pieces.push(makePiece('user', 'You', text, false));
    }
    return pieces;
  }
  if (kind === 'assistant_message') {
    const blocks = (payload as AssistantPayload).content;
    if (blocks === undefined) {
      return pieces;
    }
    for (let i = 0; i < blocks.length; i++) {
      const block = blocks[i];
      if (block.type === 'thinking' && block.thinking !== undefined && block.thinking.length > 0) {
        pieces.push(makePiece('thinking', 'Thinking', block.thinking, false));
      } else if (block.type === 'redacted_thinking') {
        pieces.push(makePiece('thinking', 'Thinking', 'Redacted thinking is kept for the model and hidden here.', false));
      } else if (block.type === 'text' && block.text !== undefined && block.text.trim().length > 0) {
        pieces.push(makePiece('assistant', 'Assistant', block.text, false));
      } else if (block.type === 'tool_use' && block.name !== undefined) {
        let body = block.name;
        if (block.input !== undefined) {
          body = `${block.name}\n${JSON.stringify(block.input)}`;
        }
        pieces.push(makePiece('tool_call', 'Tool call', body, false));
      }
    }
    return pieces;
  }
  if (kind === 'tool_result') {
    const tool = payload as ToolPayload;
    const name = tool.tool_name ?? 'tool';
    const failed = tool.is_error === true;
    const detail = toolResultText(tool);
    const text = detail.length > 0 ? detail : (failed ? 'failed' : 'ok');
    pieces.push(makePiece('tool_result', failed ? `Tool result · ${name} failed` : `Tool result · ${name}`, text, failed));
    return pieces;
  }
  if (kind === 'compaction_epoch') {
    const summary = (payload as CompactionPayload).summary ?? '';
    pieces.push(makePiece('system', 'System', summary.length > 0 ? summary : 'Context compacted', false));
    return pieces;
  }
  if (kind === 'tool_use') {
    pieces.push(makePiece('tool_call', 'Tool call', kind, false));
  }
  return pieces;
}
