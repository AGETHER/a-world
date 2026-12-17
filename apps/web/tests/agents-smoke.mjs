import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.AWORLD_WEB_URL ?? "http://127.0.0.1:4173";
const key = process.env.AWORLD_TEST_ACCOUNT_KEY;
assert.ok(key, "Set AWORLD_TEST_ACCOUNT_KEY to a disposable test account key.");
const browser = await chromium.launch(
  process.env.AWORLD_BROWSER_CHANNEL ? { channel: process.env.AWORLD_BROWSER_CHANNEL } : {},
);
try {
  const page = await browser.newPage();
  await page.goto(base);
  await page.getByLabel("Account access key").fill(key);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByLabel("New workspace name").fill("Identity smoke");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await page.getByLabel("Agent name").fill("Mira");
  await page.getByLabel("Bio", { exact: true }).fill("Gardener");
  await page.getByLabel("Initial goal").fill("Tend the garden");
  const birth = page.waitForResponse((response) =>
    response.request().method() === "POST" && new URL(response.url()).pathname.endsWith("/agents"));
  await page.getByRole("button", { name: "Create agent" }).click();
  const born = await birth;
  assert.equal(born.status(), 201, await born.text());
  await page.getByText("Agent created.", { exact: true }).waitFor();
  await page.getByLabel("Bio", { exact: true }).fill("Botanist");
  await page.getByRole("button", { name: "Save profile" }).click();
  await page.getByText("Profile saved.", { exact: true }).waitFor();
  const exportLink = page.getByRole("link", { name: "Export A-SOUL" });
  const href = await exportLink.getAttribute("href");
  assert.ok(href);
  const exported = await page.request.get(new URL(href, base).href);
  assert.equal(exported.status(), 200);
  const data = await exported.json();
  assert.equal(data.schema, "soul.v1");
  assert.equal(data.identity.bio, "Botanist");

  await page.reload();
  await page.getByLabel("Agent profile").selectOption({ label: "Mira" });
  assert.equal(await page.getByLabel("Bio", { exact: true }).inputValue(), "Botanist");
  console.log("Browser created, edited, exported, and reloaded an actual A-SOUL profile.");

  if (process.env.AWORLD_TEST_RECORDS === "1") {
    const records = page.getByRole("region", { name: "Goals and memories" });
    await records.getByLabel("Goal text").fill("Catalog spring flowers");
    await records.getByLabel("Priority").selectOption("high");
    await records.getByRole("button", { name: "Save goal" }).click();
    await records.getByText("Goal saved.", { exact: true }).waitFor();
    await records.getByLabel("Fact to remember").fill("Daffodils grow by the gate.");
    await records.getByRole("button", { name: "Save fact" }).click();
    await records.getByText("Fact saved.", { exact: true }).waitFor();

    await page.reload();
    await page.getByLabel("Agent profile").selectOption({ label: "Mira" });
    await records.getByText("Daffodils grow by the gate.", { exact: true }).waitFor();
    assert.equal(await records.getByLabel("Goal text").inputValue(), "Catalog spring flowers");
    assert.equal(await records.getByLabel("Priority").inputValue(), "high");
    await records.getByLabel("Stored memory search").fill("daffodils");
    await records.getByRole("button", { name: "Search", exact: true }).click();
    await records.getByText("Daffodils grow by the gate.", { exact: true }).waitFor();
    console.log("Browser saved and reloaded a goal and a stored fact.");
  }

  if (process.env.AWORLD_TEST_RUNTIME === "1") {
    const runtime = page.getByRole("region", { name: "Local runtime" });
    await runtime.getByText("Born", { exact: true }).waitFor();
    for (const [button, state] of [
      ["Start", "Awake"], ["Pause", "Paused"], ["Resume", "Awake"], ["Stop", "Asleep"],
    ]) {
      const update = page.waitForResponse((response) =>
        response.request().method() === "POST" && new URL(response.url()).pathname.endsWith("/runtime"));
      await runtime.getByRole("button", { name: button }).click();
      assert.equal((await update).status(), 200);
      await runtime.getByText(state, { exact: true }).waitFor();
    }
    console.log("Browser started, paused, resumed, and stopped the real local runtime.");

    if (process.env.AWORLD_TEST_WORLD === "1") {
      await runtime.getByRole("button", { name: "Start" }).click();
      await runtime.getByText("Awake", { exact: true }).waitFor();
      await page.getByLabel("Agent profile").selectOption("");
      await page.getByLabel("Agent name").fill("Fern");
      await page.getByLabel("Initial goal").fill("Explore the plaza");
      await page.getByRole("button", { name: "Create agent" }).click();
      await page.getByText("Agent created.", { exact: true }).waitFor();
      await runtime.getByRole("button", { name: "Start" }).click();
      await runtime.getByText("Awake", { exact: true }).waitFor();

      const world = page.getByRole("region", { name: "World" });
      await world.getByText("Mira · awake", { exact: true }).waitFor();
      await world.getByText("Fern · awake", { exact: true }).waitFor();
      const worldEndpoint = /\/world\?after=/;
      await page.route(worldEndpoint, (route) => route.abort());
      await world.getByText("Reconnecting. The last realm view may be stale.", { exact: true }).waitFor();
      await world.getByText("Fern · awake", { exact: true }).waitFor();
      await page.unroute(worldEndpoint);
      await world.getByText("Device-local sandbox · live", { exact: true }).waitFor();
      console.log("Browser showed two real agents and recovered the live world view after a failed refresh.");
    }
  }
} finally {
  await browser.close();
}
