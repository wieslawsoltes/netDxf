import { FerroExports } from "./ferroui.js";
import { loadModule } from "./ferroui-loader.js";

if (typeof window === "undefined") {
  throw new Error("Expected to be running in a browser");
}

const FONT_ASSETS = [
  ["/Assets/Inter-Regular.ttf", "./assets/fonts/Inter-Regular.ttf"],
  ["/Assets/Inter-Medium.ttf", "./assets/fonts/Inter-Medium.ttf"],
  ["/Assets/Inter-SemiBold.ttf", "./assets/fonts/Inter-SemiBold.ttf"],
  ["/Assets/Inter-Bold.ttf", "./assets/fonts/Inter-Bold.ttf"],
];

async function fetchFontAssets() {
  return Promise.all(
    FONT_ASSETS.map(async ([assetPath, url]) => {
      const response = await fetch(url);
      if (!response.ok) {
        throw new Error(`Failed to fetch font asset ${url}: HTTP ${response.status}`);
      }
      return [assetPath, new Uint8Array(await response.arrayBuffer())];
    }),
  );
}

try {
  // Fetch UI font assets in parallel with WASM download and streaming compilation.
  const fontsPromise = fetchFontAssets();
  const loaded = await loadModule({
    script: "./netdxf-ferroui-studio-browser.js",
    element: document.getElementById("out"),
  });
  if (loaded) {
    const [runtime, fonts] = await Promise.all([loaded.createRuntime(), fontsPromise]);
    FerroExports.attach(runtime);
    for (const [assetPath, bytes] of fonts) {
      runtime.registerFontAsset(assetPath, bytes);
    }
    globalThis.shadowStudio = runtime;
    runtime.runMain(globalThis.location.href);
    document.documentElement.dataset.shadowReady = "true";
  }
} catch (error) {
  document.documentElement.dataset.shadowError = String(error);
  const splash = document.querySelector(".ferroui-splash");
  if (splash) {
    splash.dataset.failed = "true";
    splash.setAttribute("role", "alert");
    splash.textContent = `netDxf Shadow Studio could not start.\n${error}`;
  }
  console.error(error);
}
