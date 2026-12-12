import { defineConfig } from "astro/config";

export default defineConfig({
  site: "https://teko-site-theta.vercel.app", // Vercel production alias; change when a custom domain is added
  output: "static",
  build: { inlineStylesheets: "always" }, // one page: inline CSS removes the render-blocking request
});
