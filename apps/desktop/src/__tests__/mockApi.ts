import { vi } from "vitest";

/** Every generated command, as a mock. Tests set the results they need. */
export const api = {
  appInfo: vi.fn(),
  listAgents: vi.fn(),
  createAgent: vi.fn(),
  deleteAgent: vi.fn(),
  getAgent: vi.fn(),
  updateAgent: vi.fn(),
  listMemories: vi.fn(),
  searchMemories: vi.fn(),
  deleteMemory: vi.fn(),
  listTraces: vi.fn(),
  getTrace: vi.fn(),
  usageSummary: vi.fn(),
  exportSoul: vi.fn(),
  listProviders: vi.fn(),
  saveProvider: vi.fn(),
  deleteProvider: vi.fn(),
  testProvider: vi.fn(),
  providerPresets: vi.fn(),
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
};

export const ok = <T>(data: T) => ({ status: "ok" as const, data });
export const fail = (message: string, field: string | null = null) => ({
  status: "error" as const,
  error: { code: "invalid", message, field },
});

export const MINIMAX = {
  profile: {
    id: "minimax",
    label: "MiniMax",
    kind: "openai_compatible",
    base_url: "https://api.minimax.io/v1",
    embedding_provider: null,
  },
  has_key: true,
  local: false,
};

export const OLLAMA = {
  profile: {
    id: "ollama",
    label: "Ollama",
    kind: "openai_compatible",
    base_url: "http://localhost:11434/v1",
    embedding_provider: null,
  },
  has_key: false,
  local: true,
};

export function resetApi() {
  for (const fn of Object.values(api)) fn.mockReset();
  api.listAgents.mockResolvedValue(ok([]));
  api.listProviders.mockResolvedValue(ok([MINIMAX, OLLAMA]));
  api.providerPresets.mockResolvedValue([
    {
      label: "MiniMax",
      kind: "openai_compatible",
      base_url: "https://api.minimax.io/v1",
      needs_key: true,
      local: false,
      chat_model: "MiniMax-M3.1-Flash",
      embedding_model: null,
    },
  ]);
}
