import { createEngine, destroyEngine, dispatch, query, AgentEngineHandle } from 'libmobileagent_napi.so';
import { ProviderJson } from '../model/Wire';

class InitConfigJson {
  app_data_dir: string = '';
  enable_wireless_debug: boolean = false;
  default_provider?: ProviderJson;
}

export class AgentClient {
  private handle: AgentEngineHandle | null = null;

  start(filesDir: string, provider: ProviderJson | null, onEvent: (eventJson: string) => void): void {
    this.stop();
    const config = new InitConfigJson();
    config.app_data_dir = filesDir;
    config.enable_wireless_debug = false;
    if (provider !== null) {
      config.default_provider = provider;
    }
    this.handle = createEngine(JSON.stringify(config), onEvent);
  }

  stop(): void {
    if (this.handle !== null) {
      destroyEngine(this.handle);
      this.handle = null;
    }
  }

  dispatch(command: object): number {
    if (this.handle === null) {
      return 1;
    }
    return dispatch(this.handle, JSON.stringify(command));
  }

  query(request: object): string {
    if (this.handle === null) {
      return '{"type":"error","code":"engine_closed","message":"engine is not running"}';
    }
    return query(this.handle, JSON.stringify(request));
  }
}
