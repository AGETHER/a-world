import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.AWORLD_WEB_URL ?? "http://127.0.0.1:4173";
const loginKey = process.env.AWORLD_TEST_ACCOUNT_KEY;
assert.ok(loginKey, "Set AWORLD_TEST_ACCOUNT_KEY to a provisioned test account key.");
const browser = await chromium.launch(
  process.env.AWORLD_BROWSER_CHANNEL ? { channel: process.env.AWORLD_BROWSER_CHANNEL } : {},
);
try {
  const page = await browser.newPage();
  await page.goto(base);
  await page.getByLabel("Account access key").fill(loginKey);
  await page.getByRole("button", { name: "Sign in" }).click();
  const name = `Garden ${Date.now()}`;
  await page.getByLabel("New workspace name").fill(name);
  await page.getByRole("button", { name: "Create workspace" }).click();
  const picker = page.getByLabel("Active workspace");
  await page.waitForFunction((name) => document.querySelector("#workspace-list")?.selectedOptions[0]?.text === name, name);
  const id = await picker.inputValue();
  assert.ok(id);

  await page.reload();
  await page.waitForFunction((name) => document.querySelector("#workspace-list")?.selectedOptions[0]?.text === name, name);
  assert.equal(await picker.inputValue(), id);
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.getByLabel("Account access key").waitFor();
  assert.equal((await page.request.get(new URL("/api/session", base).href)).status(), 401);
  console.log("Browser created and selected a workspace, reloaded it, and signed out.");
} finally {
  await browser.close();
}
