export interface AgentEngineHandle {}

export type AgentEventCallback = (eventJson: string) => void;

export const createEngine: (configJson: string, onEvent: AgentEventCallback) => AgentEngineHandle;
export const destroyEngine: (handle: AgentEngineHandle) => void;
export const dispatch: (handle: AgentEngineHandle, cmdJson: string) => number;
export const query: (handle: AgentEngineHandle, reqJson: string) => string;
