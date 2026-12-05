import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Login {
  id: number;
  site: string;
  url: string;
  username: string;
}

interface Status {
  exists: boolean;
  unlocked: boolean;
}

/** Estado do cofre de senhas. As senhas só chegam aqui quando o usuário pede para ver uma. */
class Vault {
  exists = $state(false);
  unlocked = $state(false);
  logins = $state<Login[]>([]);

  watch(): () => void {
    let disposed = false;
    let stop: (() => void) | undefined;
    void listen("vault-locked", () => this.forget()).then((unlisten) =>
      disposed ? unlisten() : (stop = unlisten),
    );
    void this.refresh();
    return () => {
      disposed = true;
      stop?.();
    };
  }

  private forget() {
    this.unlocked = false;
    this.logins = [];
  }

  async refresh() {
    const status = await invoke<Status>("vault_status");
    this.exists = status.exists;
    this.unlocked = status.unlocked;
    this.logins = status.unlocked ? await invoke<Login[]>("vault_list") : [];
  }

  async open(password: string) {
    await invoke(this.exists ? "vault_unlock" : "vault_create", { password });
    await this.refresh();
  }

  async lock() {
    await invoke("vault_lock");
    this.forget();
  }
}

export const vault = new Vault();
