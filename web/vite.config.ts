import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";

export default defineConfig({
  plugins: [react()],
  base: "./",
  build: {
    target: "es2022",
    // the Stellar SDK alone is most of the bundle
    chunkSizeWarningLimit: 2000,
    rolldownOptions: {
      input: {
        index: resolve(import.meta.dirname, "index.html"),
        pools: resolve(import.meta.dirname, "pools.html"),
        widget: resolve(import.meta.dirname, "widget.html"),
        embed: resolve(import.meta.dirname, "embed.html"),
        drill: resolve(import.meta.dirname, "drill.html"),
      },
    },
  },
  server: { port: 5173 },
  preview: { port: 4173 },
});
