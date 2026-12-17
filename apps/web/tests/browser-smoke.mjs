import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.AWORLD_WEB_URL ?? "http://127.0.0.1:4173";
const browser = await chromium.launch(
  process.env.AWORLD_BROWSER_CHANNEL ? { channel: process.env.AWORLD_BROWSER_CHANNEL } : {},
);
try {
  const page = await browser.newPage();
  const loadHealth = page.waitForResponse(
    (response) => response.url() === new URL("/health", base).href,
  );
  await page.goto(base);
  const response = await loadHealth;
  assert.equal(response.ok(), true);
  const health = await response.json();
  assert.equal(health.status, "ok");

  const version = page.getByText(`A-WORLD server ${health.version}`, { exact: true });
  await version.waitFor({ state: "visible" });
  assert.equal(await page.getByRole("status").getAttribute("data-state"), "online");

  const refreshHealth = page.waitForResponse(
    (next) => next.url() === response.url() && next.ok(),
  );
  await page.getByRole("button", { name: "Check again" }).click();
  await refreshHealth;
  await version.waitFor({ state: "visible" });
  console.log("Browser loaded the realm server health and refreshed it successfully.");
} finally {
  await browser.close();
}
