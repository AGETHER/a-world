import "./style.css";
import "./workspaces";

const status = document.querySelector<HTMLElement>(".status");
const label = document.querySelector<HTMLElement>("#status-label");
const detail = document.querySelector<HTMLElement>("#status-detail");
const refresh = document.querySelector<HTMLButtonElement>("#refresh");

if (!status || !label || !detail || !refresh) {
  throw new Error("Missing realm connection controls.");
}

async function checkHealth(): Promise<string> {
  const response = await fetch("/health", {
    cache: "no-store",
    signal: AbortSignal.timeout(5000),
  });
  if (!response.ok) {
    throw new Error("Health request failed.");
  }
  const data: unknown = await response.json();
  if (
    typeof data !== "object" || data === null ||
    !("status" in data) || data.status !== "ok" ||
    !("version" in data) || typeof data.version !== "string" || !data.version
  ) {
    throw new Error("Invalid server health response.");
  }
  return data.version;
}

const update = async () => {
  status.dataset.state = "pending";
  label.textContent = "Checking server";
  detail.textContent = "Contacting the A-WORLD realm server.";
  // Keep the button focused for keyboard users while preventing overlapping checks.
  refresh.setAttribute("aria-disabled", "true");
  try {
    const version = await checkHealth();
    status.dataset.state = "online";
    label.textContent = "Server connected";
    detail.textContent = `A-WORLD server ${version}`;
  } catch {
    status.dataset.state = "offline";
    label.textContent = "Server unavailable";
    detail.textContent = "Check that the realm server is running and try again.";
  } finally {
    refresh.removeAttribute("aria-disabled");
  }
};

refresh.addEventListener("click", () => {
  if (!refresh.hasAttribute("aria-disabled")) {
    void update();
  }
});
void update();
