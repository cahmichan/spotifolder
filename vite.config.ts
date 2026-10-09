import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
export default defineConfig({
  plugins: [solid()],
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1421,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/spikes/**"] },
  },
  build: { target: "es2022" },
});
