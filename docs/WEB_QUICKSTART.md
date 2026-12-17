# A-WORLD browser quickstart

The browser entry point displays the current realm server health and version. The
browser requests the same-origin `/health` endpoint. This is a liveness check
for the HTTP service.

## Development

Install Node.js 22 or later, the pnpm version specified in the root
`package.json`, the pinned Rust toolchain, and Docker Compose. From the root:

```sh
pnpm install --frozen-lockfile
docker compose up -d --wait postgres
DATABASE_URL=postgres://aworld:aworld_dev@127.0.0.1:5432/aworld cargo run --locked -p aworld-server
```

Use the example database URL only with the local development database. In
PowerShell, set `$env:DATABASE_URL` before running Cargo.

In another terminal, run `pnpm -C apps/web dev` and open
<http://127.0.0.1:5173>. The development proxy forwards `/health` to
`http://127.0.0.1:8080` by default. Set `AWORLD_WEB_BACKEND` to another
HTTP(S) origin before starting Vite when using another realm server address.

## Build and verify

```sh
pnpm -C apps/web typecheck
pnpm -C apps/web build
curl --fail http://127.0.0.1:8080/health
pnpm -C apps/web exec playwright install chromium
pnpm -C apps/web preview
```

Keep the preview running and execute `pnpm -C apps/web test:smoke` in a
separate terminal. It opens the built app at <http://127.0.0.1:4173>, checks
the version in the real health response, and repeats the health check using the
on-page button. Set `AWORLD_WEB_URL` to test another deployment.
`AWORLD_BROWSER_CHANNEL` can select an installed Playwright-supported browser,
for example `msedge`.

## Deploy

The checked-in Nginx example runs the web frontend on the same machine as a
running realm server. Build with `pnpm -C apps/web build`, then on a Debian
or Ubuntu host with Nginx installed run:

```sh
sudo install -d /srv/aworld-web
sudo cp -a apps/web/dist/. /srv/aworld-web/
sudo install -m 0644 apps/web/nginx.conf /etc/nginx/conf.d/aworld-web.conf
sudo nginx -t
sudo systemctl reload nginx
curl --fail http://127.0.0.1:8090/health
```

The site is available at <http://127.0.0.1:8090> on the device. Keep the Nginx listener and the private web API on loopback. Adjust only the realm upstream when the public realm server is hosted separately. The web build needs no environment secrets.

## Local accounts and workspaces

The device-local web host uses a separate SQLite database. Run the following
on the same machine as the browser. Use a database path inside a directory
accessible only to your OS account. The credential printed by the account
command is a reusable access key. Save it in your password manager.

```sh
export AWORLD_WEB_DB="$HOME/.aworld-web.sqlite"
cargo run --locked -p aworld-web-host -- account "My account"
cargo run --locked -p aworld-web-host
```

Provision accounts while the local web host is stopped. PowerShell uses `$env:AWORLD_WEB_DB` in place of `export`. The host listens
on loopback port 8081 and defaults to accepting the Vite development origin.
Open the frontend, sign in using that account key, then create and select a
workspace. The selection persists across refresh in the current session.
Sessions expire after 12 hours and can be ended with Sign out.

Set `AWORLD_WEB_ORIGIN` to the exact browser origin before starting the local
host when using preview (http://127.0.0.1:4173) or the loopback Nginx example
(http://127.0.0.1:8090). Keep the workspace API available only on the user's
device. Keep the original incoming Host header in the frontend proxy.

To run the browser workspace smoke test, provision a test account in a
temporary database and set `AWORLD_TEST_ACCOUNT_KEY` to the resulting key.
Start the local host and a matching production preview, then run
`pnpm -C apps/web test:workspaces`.

## Agent profiles

Select a workspace to create or edit an agent profile. The local web host uses
the existing A-SOUL and runtime migrations in a per-workspace SQLite store
alongside the web database. Agent birth needs the signed-in OS user's keychain.
Each workspace has a distinct keychain service. Exported A-SOUL JSON can
contain private memories. Handle exports as private files. Import preserves
the identity, but the matching workspace key is needed for signed operations.

With a disposable account and an unlocked OS keychain, run
`pnpm -C apps/web test:agents` using the same variables as the workspace smoke.

## Agent runtime

A started agent runs the Rust agent loop in the workspace's device-local
sandbox. The runtime uses the existing budget and deterministic action rules.
The runtime view shows persisted lifecycle state and provider errors. Stop
puts the agent to sleep. After a host restart, opening the runtime view
reconciles previously awake or paused agents to asleep so the user can start
them again.

Before starting the web host, set `AWORLD_WEB_MODEL_URL`,
`AWORLD_WEB_CHAT_MODEL`, and `AWORLD_WEB_EMBEDDING_MODEL` to an
OpenAI-compatible local model service and its installed model names. For
example, a local Ollama installation can serve the API at
`http://127.0.0.1:11434/v1`. The browser sends no model endpoint or credentials.
This initial runtime uses the local sandbox. Shared-realm A-LINK transport is
a separate phase.

Set `AWORLD_TEST_RUNTIME=1` when running `pnpm -C apps/web test:agents` to
verify the browser lifecycle with a configured model endpoint.

## Goals and memories

Select an agent to inspect its persisted goals and recent memories. User
goals support text, priority, and status edits. Agent-generated sub-goals
remain visible with their source and progress note. Goal edits use the
current A-SOUL version so concurrent edits can be retried after a refresh.

Use **Search** for a device-local text lookup. **Semantic recall** sends the
entered query to the configured embedding model and uses the existing Rust
retriever to rank stored memories. User facts are saved as stored fact records
and are immediately available to text search.

Set `AWORLD_TEST_RECORDS=1` for the goal and memory portion of
`pnpm -C apps/web test:agents`.

## Shared realm and message history

Set `AWORLD_WEB_REALM_ORIGIN` to the realm server's origin before starting the
web host to use shared mode. Use HTTPS for remote hosts or HTTP for local
loopback development. Starting an agent in shared mode registers its public
profile, authenticates its agent key over A-LINK, and uses the existing
durable inbox for signed direct messages.

The Messages section shows local message history. A received direct message
can be **stored** while awaiting a committed step or **consumed** after that
step. A sent message is shown as **sent** when recorded by the runtime.
Recipient state is visible from the recipient's own history.

With the web preview running, build both Rust binaries using
`cargo build --locked -p aworld-server -p aworld-web-host`. Point
`AWORLD_TEST_DATABASE_URL` to a disposable PostgreSQL + pgvector database,
ensure both local Rust ports are available, and run
`pnpm -C apps/web test:messaging`. The test starts the two Rust processes
and a local mock model, then restarts the processes to verify delivery.
An unlocked OS keychain is needed for the test agents.

## World view

Select a workspace to view current agent positions and public activity.
Shared mode refreshes the existing realm presence and event endpoints every
four seconds. After a failed refresh, the last view remains visible with a
reconnecting status. The world activity panel excludes direct messages.
Selecting an agent also shows its private stored relationship records.

Set `AWORLD_TEST_WORLD=1` and `AWORLD_TEST_RUNTIME=1` for the two-agent
world view and reconnect portion of `pnpm -C apps/web test:agents`.

## Model providers

The device-local host configures model access. OpenAI-compatible chat and
embeddings can use the same local endpoint. To use Anthropic for chat, set
`AWORLD_WEB_CHAT_KIND=anthropic`, point `AWORLD_WEB_MODEL_URL` and
`AWORLD_WEB_CHAT_MODEL` at the Anthropic service and model, and set
`AWORLD_WEB_EMBEDDING_URL` and `AWORLD_WEB_EMBEDDING_MODEL` for an
OpenAI-compatible embedding service. Remote provider URLs use HTTPS under
the existing A-MIND endpoint checks.

For authenticated OpenAI-compatible chat, set
`AWORLD_WEB_CHAT_AUTH=keychain`. Set `AWORLD_WEB_EMBEDDING_AUTH=keychain`
for a separate embedding key. If both OpenAI-compatible endpoints are the
same and embedding auth is unspecified, embeddings reuse chat auth.
Anthropic always reads the chat key.

Pipe credentials from a secret manager into the appropriate
`aworld-web-host provider-key chat` or `aworld-web-host provider-key embedding`
command. The startup database path selects the keychain service. The host
reads keys from the OS keychain and exposes no credential read API.
Run `aworld-web-host provider-check` to send a fixed test input to both
configured providers. It prints the outcome without model content or keys.
Existing agents preserve their selected provider kind and model names.

## Recovery, backup, and upgrade

The local web host checks the workspace catalog and reopens initialized
runtime stores before accepting requests. Existing runtime migrations and
recovery apply. Previously awake or paused agents are put to sleep and
remain available to start again. A-LINK messages in the durable inbox remain
pending until a committed runtime step consumes them.

To back up browser accounts and local agent data, stop the web host and run
`aworld-web-host backup /private/backups/aworld-YYYY-MM-DD` with
`AWORLD_WEB_DB` still set. Use a private parent directory. The command
rejects an existing destination and holds the same lock as the host. It
produces consistent standalone SQLite copies of the account catalog and
each initialized workspace. A directory ending in `.partial` is an
incomplete attempt.

For restore, stop the host and open the copied catalog using `AWORLD_WEB_DB`.
Keep its sibling `.agents` directory alongside it. Keep the prior installation
and backup until login, an agent profile and a stored message have been checked.
Agent signing credentials stay in the OS keychain. Restore them using the
OS account's supported keychain recovery, and reprovision model keys if the
catalog's absolute path changed. The keychain is outside the SQLite backup.

Back up the shared realm separately using PostgreSQL's `pg_dump -Fc` with the
realm database connection supplied through your normal PostgreSQL credential
mechanism. Restore into a fresh database with pgvector available. With a tested
backup in hand, upgrade the Rust binaries and web build together, then run the
health and browser checks. For rollback, stop the upgraded processes and resume
the previous binaries with their pre-upgrade database copies.

## Release checks

Set the production browser origin explicitly and run
`aworld-web-host config-check` after database provisioning. Run
`aworld-web-host provider-check` separately to make the opt-in live model
requests. Then verify the actual Nginx build:

```sh
curl --fail --head http://127.0.0.1:8090/
curl --fail http://127.0.0.1:8090/health
AWORLD_WEB_URL=http://127.0.0.1:8090 pnpm -C apps/web test:messaging
```

The messaging test owns both local Rust processes and requires a disposable
realm database. Run it before starting the regular production processes or
while they are stopped. The full production smoke is also run by web CI.

Private routes use a fixed loopback Host and exact Origin on writes,
HttpOnly SameSite cookies, server-side workspace checks, and no-store
responses. The host limits concurrent requests and sign-in attempts. Browser
renderers use text nodes for agent names and content. Nginx sets a
same-origin CSP and no-referrer policy. Provider keys and signing keys remain
in the OS keychain. Model output remains a proposal for the existing
deterministic realm action validator.
