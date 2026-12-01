import { defineConfig } from "vite";
import { alphaTab } from "@coderline/alphatab-vite";

export default defineConfig({
  // alphaTab's worker is emitted to dist/assets/, and at runtime it resolves
  // font/ and soundfont/ URLs relative to itself — so the assets must land
  // under dist/assets/ too, not at dist/ root.
  plugins: [alphaTab({ assetOutputDir: "dist/assets" })],
  // Dev server: alphaTab finds its font next to its own script. Pre-bundled
  // into node_modules/.vite/deps/, the script has no font/ beside it (the
  // server answers with index.html and nothing renders); served from its
  // package, it does.
  optimizeDeps: {
    exclude: ["@coderline/alphatab"],
  },
  build: {
    outDir: "dist",
    emptyOutDir: false,
  },
  server: {
    proxy: {
      "/api": "http://localhost:3000",
    },
  },
});
