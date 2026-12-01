import { FerroExports } from "./ferroui.js";
import { loadModule } from "./ferroui-loader.js";

if (typeof window === "undefined") {
  throw new Error("Expected to be running in a browser");
}

try {
  const loaded = await loadModule({
    script: "./netdxf-ferroui-studio-browser.js",
    element: document.getElementById("out"),
  });
  if (loaded) {
    const runtime = await loaded.createRuntime();
    FerroExports.attach(runtime);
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
