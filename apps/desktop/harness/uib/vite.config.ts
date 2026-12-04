// UI wave B (items 1140, 1141, 1142): builds harness/uib.html into one script and one stylesheet, which
// nightshift-code's bin/inline-page.py folds into a single page for bin/snap.
//   nice -n 15 npx vite build -c harness/uib/vite.config.ts --outDir <dir>
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { resolve } from "node:path";
import { nightloomKit } from "../../kit-plugin.js";

const desktop = resolve(__dirname, "../..");
export default defineConfig({
  root: resolve(desktop, "harness"),
  base: "./",
  plugins: [svelte({ configFile: resolve(desktop, "svelte.config.js") }), nightloomKit()],
  build: {
    emptyOutDir: true,
    minify: "esbuild",
    assetsInlineLimit: 100_000_000,
    cssCodeSplit: false,
    modulePreload: false,
    rollupOptions: {
      input: resolve(desktop, "harness/uib.html"),
      output: { format: "iife", inlineDynamicImports: true },
    },
  },
});
