import { defineConfig } from "vite";

const backend = new URL(process.env.AWORLD_WEB_BACKEND ?? "http://127.0.0.1:8080");
if (
  !["http:", "https:"].includes(backend.protocol) ||
  backend.username || backend.password ||
  backend.href !== backend.origin + "/"
) {
  throw new Error("AWORLD_WEB_BACKEND must be an HTTP(S) origin.");
}

const proxy = {
  "^/health$": { target: backend.origin, changeOrigin: true },
  "/api/": { target: "http://127.0.0.1:8081" },
};

export default defineConfig({
  server: { host: "127.0.0.1", strictPort: true, proxy },
  preview: { host: "127.0.0.1", strictPort: true, proxy },
});
