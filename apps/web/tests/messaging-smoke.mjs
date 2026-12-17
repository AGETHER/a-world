import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright";

assert.ok(process.env.AWORLD_TEST_DATABASE_URL, "Set AWORLD_TEST_DATABASE_URL to a disposable realm database.");
const extension = process.platform === "win32" ? ".exe" : "";
const bin = (name) => resolve("../../target/debug", name + extension);
const base = process.env.AWORLD_WEB_URL ?? "http://127.0.0.1:4173";
const realm = "http://127.0.0.1:8080";
const directory = await mkdtemp(join(tmpdir(), "aworld-message-smoke-"));
const message = "Meet me at the plaza.";
let recipient;
let send = false;
let sent = false;

const model = createServer(async (request, response) => {
  try {
    let raw = "";
    for await (const chunk of request) raw += chunk;
    const input = JSON.parse(raw);
    response.setHeader("Content-Type", "application/json");
    if (request.url.endsWith("/embeddings")) {
      response.end(JSON.stringify({ data: input.input.map((_, index) => ({ index, embedding: [1, 0, 0] })) }));
    } else {
      const deliver = send && !sent;
      sent ||= deliver;
      const action = deliver ? { type: "message", to: recipient, text: message } : { type: "wait" };
      response.end(JSON.stringify({
        choices: [{ message: { content: JSON.stringify({ thought: "Follow the test goal.", action }) } }],
        usage: { prompt_tokens: 10, completion_tokens: 15 },
      }));
    }
  } catch {
    response.writeHead(400).end();
  }
});
await new Promise((done) => model.listen(0, "127.0.0.1", done));

const env = {
  ...process.env,
  AWORLD_WEB_DB: join(directory, "browser.sqlite"),
  AWORLD_WEB_ORIGIN: new URL(base).origin,
  AWORLD_WEB_MODEL_URL: `http://127.0.0.1:${model.address().port}/v1`,
  AWORLD_WEB_CHAT_MODEL: "message-smoke",
  AWORLD_WEB_EMBEDDING_MODEL: "message-embed",
  AWORLD_WEB_REALM_ORIGIN: realm,
  AWORLD_SERVER_BIND_ADDR: "127.0.0.1:8080",
  DATABASE_URL: process.env.AWORLD_TEST_DATABASE_URL,
};

let browser;
let server;
let host;

async function waitHttp(url, status) {
  for (let attempt = 0; attempt < 75; attempt++) {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(1000) });
      if (response.status === status) return;
    } catch {}
    await delay(200);
  }
  throw new Error(`Service not ready: ${url}`);
}

async function start() {
  server = spawn(bin("aworld-server"), { env, stdio: "inherit", windowsHide: true });
  server.on("error", (error) => console.error(error.message));
  await waitHttp(realm + "/health", 200);
  await waitHttp(base + "/health", 200);
  host = spawn(bin("aworld-web-host"), { env, stdio: "inherit", windowsHide: true });
  host.on("error", (error) => console.error(error.message));
  await waitHttp(base + "/api/session", 401);
}

async function stop(child) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  const closed = new Promise((done) => child.once("exit", done));
  child.kill();
  await closed;
}

try {
  const key = execFileSync(bin("aworld-web-host"), ["account", "Message smoke"], { env, encoding: "utf8" }).trim();
  execFileSync(bin("aworld-web-host"), ["config-check"], { env, stdio: "inherit" });
  await start();
  browser = await chromium.launch(process.env.AWORLD_BROWSER_CHANNEL ? { channel: process.env.AWORLD_BROWSER_CHANNEL } : {});
  const page = await browser.newPage();
  await page.goto(base);
  await page.getByLabel("Account access key").fill(key);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByLabel("New workspace name").fill("Messaging");
  await page.getByRole("button", { name: "Create workspace" }).click();

  async function birth(name) {
    await page.getByLabel("Agent profile").selectOption("");
    await page.getByLabel("Agent name").fill(name);
    await page.getByLabel("Initial goal").fill("Coordinate with the other agent.");
    await page.getByRole("button", { name: "Create agent" }).click();
    await page.getByText("Agent created.", { exact: true }).waitFor();
    const href = await page.getByRole("link", { name: "Export A-SOUL" }).getAttribute("href");
    const response = await page.request.get(new URL(href, base).href);
    assert.equal(response.status(), 200);
    return (await response.json()).identity.public_key;
  }

  async function command(name, state) {
    const runtime = page.getByRole("region", { name: "Local runtime" });
    await runtime.getByRole("button", { name }).click();
    await runtime.getByText(state, { exact: true }).waitFor();
  }

  recipient = await birth("Bob");
  await command("Start", "Awake");
  await command("Pause", "Paused");
  await birth("Alice");
  send = true;
  await command("Start", "Awake");
  await page.getByLabel("Agent profile").selectOption({ label: "Bob" });
  const messages = page.getByRole("region", { name: "Messages" });
  const stored = messages.getByRole("listitem").filter({ hasText: message });
  await stored.getByText("Received message · stored", { exact: true }).waitFor({ timeout: 70_000 });

  await stop(host);
  await stop(server);
  await start();
  await page.reload();
  await page.getByLabel("Agent profile").selectOption({ label: "Bob" });
  await stored.getByText("Received message · stored", { exact: true }).waitFor();
  assert.equal(await stored.count(), 1);
  await command("Start", "Awake");
  await stored.getByText("Received message · consumed", { exact: true }).waitFor({ timeout: 70_000 });
  assert.equal(await stored.count(), 1);
  console.log("Two browser agents used A-LINK. One stored message survived both restarts and was consumed exactly once.");
} finally {
  await browser?.close();
  await stop(host);
  await stop(server);
  model.close();
}
