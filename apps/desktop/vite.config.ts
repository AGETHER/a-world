/// <reference types="vitest/config" />
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Tauri expects a fixed dev port and no remote resources.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "es2022", sourcemap: false },
  // Part models (CHW-5) are imported with `?inline` and parsed in memory, never fetched.
  assetsInclude: ["**/*.glb"],
  test: {
    environment: "jsdom",
    globals: false,
  },
});
