import config from "../vite.config.js";

if (!process.env.UC_PREVIEW_FIXTURE || !process.env.UC_PREVIEW_CHECKER) throw new Error("Run npm run test:preview:windows");
export default {
  ...config,
  define: {
    "import.meta.env.UC_PREVIEW_MODEL_PORT": JSON.stringify(process.env.UC_PREVIEW_MODEL_PORT || ""),
    "import.meta.env.UC_PREVIEW_FIXTURE": JSON.stringify(process.env.UC_PREVIEW_FIXTURE),
    "import.meta.env.UC_PREVIEW_CATALOG": JSON.stringify(process.env.UC_PREVIEW_CATALOG === "1"),
    "import.meta.env.UC_PREVIEW_PYTHON": JSON.stringify(process.env.UC_TEST_PYTHON || ""),
    "import.meta.env.UC_PREVIEW_CHECKER": JSON.stringify(process.env.UC_PREVIEW_CHECKER),
  },
  build: { ...config.build, outDir: "target/preview-dist" },
};
