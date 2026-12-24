import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { resolve } from "node:path";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  resolve: {
    alias: {
      "@": resolve(__dirname, "src"),
    },
  },
  build: {
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        annotate: resolve(__dirname, "annotate.html"),
        capsule: resolve(__dirname, "capsule.html"),
        selection: resolve(__dirname, "selection.html"),
        skydive: resolve(__dirname, "skydive.html"),
        workspace: resolve(__dirname, "workspace.html"),
      },
    },
  },
});
