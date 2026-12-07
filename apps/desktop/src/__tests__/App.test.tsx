import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

describe("App", () => {
  afterEach(() => {
    cleanup();
    invoke.mockReset();
  });

  it("shows the value returned by the Rust command", async () => {
    invoke.mockResolvedValue({ name: "A-WORLD", version: "0.1.0" });
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("status").textContent).toBe("A-WORLD 0.1.0"));
    expect(invoke.mock.calls[0]?.[0]).toBe("app_info");
  });

  it("says so when the backend is missing", async () => {
    invoke.mockRejectedValue(new Error("no backend"));
    render(<App />);
    await waitFor(() =>
      expect(screen.getByTestId("status").textContent).toBe(
        "The desktop backend is not available.",
      ),
    );
  });
});
