import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

const fromRoot = (relativePath: string) =>
  fileURLToPath(new URL(relativePath, import.meta.url));

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      input: {
        main: fromRoot("./index.html"),
        viewer: fromRoot("./viewer.html"),
        hud: fromRoot("./hud.html"),
      },
    },
  },
});
