// The UI talks to Rust only through the generated, typed commands (ROADMAP D16).
export { commands } from "./bindings";
export type {
  AgentSummary_Serialize as AgentSummary,
  AppInfo,
  CommandError_Serialize as CommandError,
} from "./bindings";
