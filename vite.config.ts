import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // src-tauri/tauri.conf.json의 devUrl과 같아야 한다.
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**", "**/.toolchain/**"] } },
  test: { include: ["src/**/*.test.{ts,tsx}"] },
});
