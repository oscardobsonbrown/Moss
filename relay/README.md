# Moss Sync Relay (Cloudflare Workers)

Thin, zero-knowledge relay for Moss local-first sync.

- **Durable Objects (SQLite-backed)**: stores ordered, end-to-end encrypted op batches per vault and sends WebSocket wake pings via the Hibernation API.
- **R2 Bucket (`moss-sync-blobs`)**: stores encrypted SHA-256 image blobs (`cover-assets/`) and encrypted snapshots.
- **Zero-Knowledge**: the relay never receives your encryption key and cannot decrypt notes, databases, or images.

## Setup & Deploy

1. Install dependencies:
   ```bash
   cd relay
   npm install
   ```
2. Sign in to Cloudflare:
   ```bash
   npx wrangler login
   ```
3. Create the R2 bucket once:
   ```bash
   npx wrangler r2 bucket create moss-sync-blobs
   ```
4. Deploy the Worker:
   ```bash
   npx wrangler deploy
   ```
5. Copy the deployed `https://moss-sync-relay.<your-subdomain>.workers.dev` URL into Moss Settings when enabling Sync.

## Optional: Lock Down to Your Vault Only

After creating your vault on Mac, set `ALLOWED_VAULT_IDS` as a Worker secret so nobody else can register vaults on your deployment:

```bash
npx wrangler secret put ALLOWED_VAULT_IDS
# paste your vault_id
```

## Local Development

```bash
npm run dev
```
