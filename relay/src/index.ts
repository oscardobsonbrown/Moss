/**
 * Moss Zero-Knowledge Sync Relay (Cloudflare Workers + SQLite Durable Objects + R2).
 *
 * The relay never sees plaintext notes, databases, or images:
 * - Op batches are compressed + XChaCha20-Poly1305 encrypted on device.
 * - Blobs and snapshots are encrypted on device and stored in R2.
 * - Each vault's bearer token is hashed with SHA-256 and bound on first use.
 */

export interface Env {
  VAULTS: DurableObjectNamespace;
  BLOBS: R2Bucket;
  /** Optional comma-separated list of allowed vault IDs to restrict personal deployments. */
  ALLOWED_VAULT_IDS?: string;
}

const VALID_VAULT_ID = /^[A-Za-z0-9_-]{8,128}$/;
const VALID_SHA256 = /^[0-9a-f]{64}$/;
const MAX_PULL_LIMIT = 100;
const MAX_BATCH_BYTES = 8 * 1024 * 1024;
const MAX_BLOB_BYTES = 64 * 1024 * 1024;

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/health" && request.method === "GET") {
      return jsonResponse({ ok: true });
    }

    const match = url.pathname.match(/^\/v1\/vaults\/([^/]+)(\/.*)$/);
    if (!match) {
      return jsonResponse({ error: "not found" }, 404);
    }
    const [, vaultId, subpath] = match;
    if (!VALID_VAULT_ID.test(vaultId)) {
      return jsonResponse({ error: "invalid vault_id" }, 400);
    }
    if (env.ALLOWED_VAULT_IDS) {
      const allowed = env.ALLOWED_VAULT_IDS.split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      if (allowed.length > 0 && !allowed.includes(vaultId)) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
    }

    const id = env.VAULTS.idFromName(vaultId);
    const stub = env.VAULTS.get(id);
    const forwardedUrl = new URL(request.url);
    forwardedUrl.pathname = subpath;
    const headers = new Headers(request.headers);
    headers.set("x-moss-vault-id", vaultId);

    return stub.fetch(new Request(forwardedUrl.toString(), {
      method: request.method,
      headers,
      body: request.method === "GET" || request.method === "HEAD" ? undefined : request.body,
    }));
  },
};

export class VaultDurableObject implements DurableObject {
  private readonly ctx: DurableObjectState;
  private readonly env: Env;
  private initialized = false;

  constructor(ctx: DurableObjectState, env: Env) {
    this.ctx = ctx;
    this.env = env;
  }

  private ensureSchema(): void {
    if (this.initialized) return;
    this.ctx.storage.sql.exec(`
      CREATE TABLE IF NOT EXISTS vault_meta (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        token_hash TEXT NOT NULL,
        snapshot_seq INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL
      );
      CREATE TABLE IF NOT EXISTS op_batches (
        server_seq INTEGER PRIMARY KEY AUTOINCREMENT,
        batch_id TEXT NOT NULL UNIQUE,
        device_id TEXT NOT NULL,
        ciphertext_b64 TEXT NOT NULL,
        created_at INTEGER NOT NULL
      );
    `);
    this.initialized = true;
  }

  async fetch(request: Request): Promise<Response> {
    this.ensureSchema();
    const url = new URL(request.url);
    const vaultId = request.headers.get("x-moss-vault-id") ?? "";

    const authOk = await this.authenticate(request);
    if (!authOk) {
      return jsonResponse({ error: "unauthorized" }, 401);
    }

    // WebSocket wake subscription (Hibernation API)
    if (url.pathname === "/ws" && request.method === "GET") {
      if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
        return jsonResponse({ error: "expected websocket upgrade" }, 426);
      }
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      const deviceId = url.searchParams.get("device_id") ?? "";
      this.ctx.acceptWebSocket(server, deviceId ? [deviceId] : []);
      return new Response(null, { status: 101, webSocket: client });
    }

    // Push encrypted op batch
    if (url.pathname === "/ops" && request.method === "POST") {
      return this.handlePushOps(request);
    }

    // Pull encrypted op batches
    if (url.pathname === "/ops" && request.method === "GET") {
      return this.handlePullOps(url);
    }

    // Check which SHA-256 blobs are missing in R2
    if (url.pathname === "/blobs/check" && request.method === "POST") {
      return this.handleCheckBlobs(request, vaultId);
    }

    // Upload or download an encrypted blob
    const blobMatch = url.pathname.match(/^\/blobs\/([0-9a-f]{64})$/);
    if (blobMatch) {
      const digest = blobMatch[1];
      if (!VALID_SHA256.test(digest)) {
        return jsonResponse({ error: "invalid digest" }, 400);
      }
      const key = `blobs/${vaultId}/${digest}`;
      if (request.method === "PUT") {
        const buf = await request.arrayBuffer();
        if (buf.byteLength === 0 || buf.byteLength > MAX_BLOB_BYTES) {
          return jsonResponse({ error: "invalid blob size" }, 413);
        }
        await this.env.BLOBS.put(key, buf, {
          httpMetadata: { contentType: "application/octet-stream" },
        });
        return jsonResponse({ ok: true, digest });
      }
      if (request.method === "GET") {
        const obj = await this.env.BLOBS.get(key);
        if (!obj) {
          return jsonResponse({ error: "not found" }, 404);
        }
        return new Response(obj.body, {
          status: 200,
          headers: { "Content-Type": "application/octet-stream" },
        });
      }
    }

    // Upload or fetch latest encrypted snapshot
    if (url.pathname === "/snapshots/latest") {
      const key = `snapshots/${vaultId}/latest.bin`;
      if (request.method === "PUT") {
        const seq = Number(url.searchParams.get("seq") ?? "0");
        if (!Number.isInteger(seq) || seq < 0) {
          return jsonResponse({ error: "invalid seq" }, 400);
        }
        const buf = await request.arrayBuffer();
        if (buf.byteLength === 0) {
          return jsonResponse({ error: "empty snapshot" }, 400);
        }
        await this.env.BLOBS.put(key, buf, {
          httpMetadata: { contentType: "application/octet-stream" },
          customMetadata: { snapshot_seq: String(seq) },
        });
        this.ctx.storage.sql.exec("UPDATE vault_meta SET snapshot_seq = ? WHERE id = 1", seq);
        return jsonResponse({ ok: true, snapshot_seq: seq });
      }
      if (request.method === "GET") {
        const obj = await this.env.BLOBS.get(key);
        if (!obj) {
          return jsonResponse({ error: "not found" }, 404);
        }
        const metaRow = this.ctx.storage.sql
          .exec<{ snapshot_seq: number }>("SELECT snapshot_seq FROM vault_meta WHERE id = 1")
          .toArray()[0];
        const seq = metaRow?.snapshot_seq ?? Number(obj.customMetadata?.snapshot_seq ?? "0");
        return new Response(obj.body, {
          status: 200,
          headers: {
            "Content-Type": "application/octet-stream",
            "x-moss-snapshot-seq": String(seq),
          },
        });
      }
    }

    return jsonResponse({ error: "not found" }, 404);
  }

  webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): void {
    if (message === "ping") {
      ws.send("pong");
    }
  }

  webSocketClose(ws: WebSocket): void {
    ws.close();
  }

  private async authenticate(request: Request): Promise<boolean> {
    const authHeader = request.headers.get("Authorization") ?? "";
    const url = new URL(request.url);
    let token = authHeader.startsWith("Bearer ") ? authHeader.slice(7).trim() : "";
    if (!token && url.pathname === "/ws") {
      token = url.searchParams.get("token")?.trim() ?? "";
    }
    if (token.length < 16) {
      return false;
    }
    const tokenHash = await sha256Hex(token);
    const rows = this.ctx.storage.sql
      .exec<{ token_hash: string }>("SELECT token_hash FROM vault_meta WHERE id = 1")
      .toArray();
    if (rows.length === 0) {
      // Trust-on-first-use registration for this personal vault ID.
      this.ctx.storage.sql.exec(
        "INSERT INTO vault_meta(id, token_hash, snapshot_seq, created_at) VALUES (1, ?, 0, ?)",
        tokenHash,
        Date.now(),
      );
      return true;
    }
    return timingSafeEqualHex(rows[0].token_hash, tokenHash);
  }

  private async handlePushOps(request: Request): Promise<Response> {
    const raw = await request.text();
    if (raw.length > MAX_BATCH_BYTES) {
      return jsonResponse({ error: "batch too large" }, 413);
    }
    let body: { batch_id?: string; device_id?: string; ciphertext_b64?: string };
    try {
      body = JSON.parse(raw);
    } catch {
      return jsonResponse({ error: "invalid json" }, 400);
    }
    if (!body.batch_id || !body.device_id || !body.ciphertext_b64) {
      return jsonResponse({ error: "missing batch_id, device_id, or ciphertext_b64" }, 400);
    }

    const existing = this.ctx.storage.sql
      .exec<{ server_seq: number }>(
        "SELECT server_seq FROM op_batches WHERE batch_id = ?",
        body.batch_id,
      )
      .toArray();
    if (existing.length > 0) {
      return jsonResponse({ server_seq: existing[0].server_seq, duplicate: true });
    }

    this.ctx.storage.sql.exec(
      "INSERT INTO op_batches(batch_id, device_id, ciphertext_b64, created_at) VALUES (?, ?, ?, ?)",
      body.batch_id,
      body.device_id,
      body.ciphertext_b64,
      Date.now(),
    );
    const inserted = this.ctx.storage.sql
      .exec<{ server_seq: number }>(
        "SELECT server_seq FROM op_batches WHERE batch_id = ?",
        body.batch_id,
      )
      .toArray()[0];
    const seq = inserted.server_seq;

    // Wake all other connected devices on this vault.
    const ping = JSON.stringify({ type: "sync", latest_seq: seq, from_device: body.device_id });
    for (const ws of this.ctx.getWebSockets()) {
      const tags = this.ctx.getTags(ws);
      if (tags.includes(body.device_id)) continue;
      try {
        ws.send(ping);
      } catch {
        // Ignore dead sockets; runtime cleans them up.
      }
    }

    return jsonResponse({ server_seq: seq, duplicate: false });
  }

  private handlePullOps(url: URL): Response {
    const after = Math.max(0, Number(url.searchParams.get("after") ?? "0") || 0);
    const limit = Math.min(
      MAX_PULL_LIMIT,
      Math.max(1, Number(url.searchParams.get("limit") ?? "50") || 50),
    );
    const rows = this.ctx.storage.sql
      .exec<{
        server_seq: number;
        batch_id: string;
        device_id: string;
        ciphertext_b64: string;
      }>(
        "SELECT server_seq, batch_id, device_id, ciphertext_b64 FROM op_batches WHERE server_seq > ? ORDER BY server_seq ASC LIMIT ?",
        after,
        limit + 1,
      )
      .toArray();
    const hasMore = rows.length > limit;
    const batches = hasMore ? rows.slice(0, limit) : rows;
    const latestRow = this.ctx.storage.sql
      .exec<{ latest: number | null }>("SELECT MAX(server_seq) AS latest FROM op_batches")
      .toArray()[0];
    const latestSeq = latestRow?.latest ?? 0;

    return jsonResponse({
      batches,
      latest_seq: latestSeq,
      has_more: hasMore,
    });
  }

  private async handleCheckBlobs(request: Request, vaultId: string): Promise<Response> {
    let body: { digests?: string[] };
    try {
      body = (await request.json()) as { digests?: string[] };
    } catch {
      return jsonResponse({ error: "invalid json" }, 400);
    }
    const digests = (body.digests ?? []).filter((d) => VALID_SHA256.test(d)).slice(0, 128);
    const missing: string[] = [];
    await Promise.all(
      digests.map(async (digest) => {
        const head = await this.env.BLOBS.head(`blobs/${vaultId}/${digest}`);
        if (!head) {
          missing.push(digest);
        }
      }),
    );
    return jsonResponse({ missing });
  }
}

function jsonResponse(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

async function sha256Hex(input: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function timingSafeEqualHex(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}
