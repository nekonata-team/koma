import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const rootDir = dirname(fileURLToPath(import.meta.url));
const rendererRoot = resolve(rootDir, "src", "renderer");

const stripCrossOrigin = {
  name: "strip-crossorigin-for-file-url",
  /** @param {string} html */
  transformIndexHtml(html) {
    return html.replaceAll(" crossorigin", "");
  },
};

export default {
  root: rendererRoot,
  base: "./",
  fmt: {},
  oxc: {
    jsx: {
      runtime: "automatic",
      importSource: "preact",
    },
  },
  plugins: [stripCrossOrigin],
  build: {
    outDir: resolve(rootDir, "dist", "renderer"),
    emptyOutDir: true,
    target: "es2023",
    rollupOptions: {
      input: {
        strip: resolve(rendererRoot, "strip.html"),
        overlay: resolve(rendererRoot, "overlay.html"),
        "pie-menu": resolve(rendererRoot, "pie-menu.html"),
      },
    },
  },
};
