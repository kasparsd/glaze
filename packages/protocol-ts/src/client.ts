// client.ts — DatacenterClient: one method per reconstructed /api/* endpoint,
// across the CA control tier and the B2 storage tier.

export interface Endpoints { caBaseURL: string; b2BaseURL: string; }
export interface Identity { hexAccountId: string; authToken: string; hostGuid: string; region: string; }

export const EMULATOR: Endpoints = { caBaseURL: 'http://localhost:8081', b2BaseURL: 'http://localhost:8082' };
export const PRODUCTION: Endpoints = { caBaseURL: 'https://ca000.backblaze.com', b2BaseURL: 'https://api000.backblazeb2.com' };

export class DatacenterClient {
  endpoints: Endpoints;
  identity: Identity | null;

  constructor(endpoints: Endpoints, identity: Identity | null = null) {
    this.endpoints = endpoints;
    this.identity = identity;
  }

  private headers(raw: boolean): Record<string, string> {
    const h: Record<string, string> = { 'content-type': raw ? 'application/octet-stream' : 'application/json' };
    if (this.identity) { h['x-bz-auth'] = this.identity.authToken; h['x-bz-host'] = this.identity.hostGuid; }
    return h;
  }

  private async postJSON(base: string, path: string, body: unknown): Promise<{ status: number; text: string }> {
    const res = await fetch(`${base}/${path}`, { method: 'POST', headers: this.headers(false), body: JSON.stringify(body) });
    return { status: res.status, text: await res.text() };
  }
  private async postRaw(base: string, path: string, body: Buffer): Promise<{ status: number; text: string }> {
    const res = await fetch(`${base}/${path}`, { method: 'POST', headers: this.headers(true), body });
    return { status: res.status, text: await res.text() };
  }

  // ---- CA control tier ----

  async clientVersionXML(): Promise<string> {
    const res = await fetch(`${this.endpoints.caBaseURL}/api/clientversion.xml`);
    return res.text();
  }

  async createAccount(email: string, region: string, hostname: string): Promise<Identity> {
    const { status, text } = await this.postJSON(this.endpoints.caBaseURL,
      'api/create_account_in_group_and_add_backup_client', { emailAddress: email, region, hostname });
    const j = JSON.parse(text) as Record<string, string>;
    if (status !== 200 || !j.bz_v5_auth_token) throw new Error(`createAccount failed: ${text}`);
    this.identity = { hexAccountId: j.hex_account_id ?? '', authToken: j.bz_v5_auth_token,
                      hostGuid: j.hostGuid ?? '', region: j.region ?? region };
    return this.identity;
  }

  async setPEK(publicKeyPEM: string): Promise<void> {
    const { status, text } = await this.postJSON(this.endpoints.caBaseURL, 'api/set_pek', { pek: publicKeyPEM });
    if (status !== 200 || !text.includes('success')) throw new Error(`set_pek failed (${status}): ${text}`);
  }

  async getFguids(count: number): Promise<string[]> {
    const { text } = await this.postJSON(this.endpoints.caBaseURL, 'api/get_fguids', { count });
    return (JSON.parse(text) as { fguids: string[] }).fguids;
  }

  async syncHostInfo(name: string, os = 'mac'): Promise<string> {
    const { text } = await this.postJSON(this.endpoints.caBaseURL, 'api/sync_host_info',
      { hostGuid: this.identity?.hostGuid ?? '', name, os });
    return text;
  }

  // ---- B2 storage tier ----

  /**
   * POST /api/filecheck — backup-state health check, not upload dedup (docs/protocol/spec.md §5).
   * Reports the client's catalog size; the reply says whether the state is clean and may carry
   * self-heal lines. Never use a "clean" answer to skip uploading a file.
   */
  async fileCheck(state: { numBytesBzcf?: number } = {}): Promise<FileCheckResult> {
    const body: Record<string, string> = { hguid: this.identity?.hostGuid ?? '' };
    if (state.numBytesBzcf !== undefined) body.numbytesbzcf = String(state.numBytesBzcf);
    const { text } = await this.postJSON(this.endpoints.b2BaseURL, 'api/filecheck', body);
    return parseFileCheck(text);
  }

  async uploadToVault(bzcomb: Buffer): Promise<{ result: string; numStored: number }> {
    const { status, text } = await this.postRaw(this.endpoints.b2BaseURL, 'api/upload_to_vault', bzcomb);
    if (status !== 200) throw new Error(`upload_to_vault HTTP ${status}: ${text}`);
    return JSON.parse(text) as { result: string; numStored: number };
  }

  async combInventory(): Promise<Array<{ fguid: string; sha1: string; size: number; name: string }>> {
    const { text } = await this.postJSON(this.endpoints.b2BaseURL, 'api/bz_comb_inventory',
      { hostGuid: this.identity?.hostGuid ?? '' });
    return (JSON.parse(text) as { inventory: Array<{ fguid: string; sha1: string; size: number; name: string }> }).inventory;
  }

  async restoreInfo(): Promise<Array<{ fguid: string; name: string; size: number; sha1: string }>> {
    const { text } = await this.postJSON(this.endpoints.b2BaseURL, 'api/restoreinfo',
      { hostGuid: this.identity?.hostGuid ?? '' });
    return (JSON.parse(text) as { files: Array<{ fguid: string; name: string; size: number; sha1: string }> }).files;
  }

  async downloadBzff(fguid: string): Promise<Buffer> {
    const res = await fetch(`${this.endpoints.b2BaseURL}/api/myrestore_download`,
      { method: 'POST', headers: this.headers(false), body: JSON.stringify({ fguid }) });
    if (res.status !== 200) throw new Error(`myrestore_download HTTP ${res.status}`);
    return Buffer.from(await res.arrayBuffer());
  }
}

/** Parsed `filecheck` reply. The client binary matches these names by substring. */
export interface FileCheckResult {
  clean: boolean;
  failureReason: string;
  bzcombShrunk: boolean;
  /** Raw `remove_from_all_bzdone` lines: self-heal instructions naming short fileIds. */
  removeFromAllBzdone: string[];
}

export function parseFileCheck(text: string): FileCheckResult {
  const reason = /failure_reason="([^"]*)"/.exec(text)?.[1] ?? '';
  return {
    clean: text.includes('file_check_is_clean="TRUE"'),
    failureReason: reason,
    bzcombShrunk: text.includes('bzcomb_shrunk'),
    removeFromAllBzdone: text.split('\n').filter(l => l.includes('remove_from_all_bzdone')).map(l => l.trim())
  };
}
