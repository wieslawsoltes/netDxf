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

const WASM_BR_URL = "./netdxf_ferroui_studio_browser.wasm.br";
const BROTLI_OUT_CHUNK = 256 * 1024;

function useBrotliWasm() {
  const meta = document.querySelector('meta[name="shadow-wasm-encoding"]');
  return meta?.getAttribute("content") === "br";
}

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

/**
 * Streams a Brotli-compressed `.wasm.br` payload through `brotli-dec-wasm` into a synthetic
 * `application/wasm` Response so V8/SpiderMonkey/JSC can stream-compile WASM concurrently
 * while bytes arrive and decompress (~33% smaller transfer on GitHub Pages vs gzip).
 */
async function createBrotliWasmResponse(brResponsePromise, brotliModulePromise) {
  const [brResponse, brotli] = await Promise.all([brResponsePromise, brotliModulePromise]);
  if (!brResponse.ok) {
    throw new Error(`Failed to fetch ${WASM_BR_URL}: HTTP ${brResponse.status}`);
  }
  if (!brResponse.body || typeof TransformStream === "undefined") {
    const compressed = new Uint8Array(await brResponse.arrayBuffer());
    const decompressed = brotli.brotli_dec(compressed);
    return new Response(decompressed, {
      headers: { "Content-Type": "application/wasm" },
    });
  }

  let decoder = new brotli.BrotliDecStream();
  let finished = false;
  const freeDecoder = () => {
    if (decoder) {
      decoder.free();
      decoder = null;
    }
  };

  const transform = new TransformStream({
    transform(chunk, controller) {
      if (!decoder) {
        controller.error(new Error("Brotli decoder already closed"));
        return;
      }
      const input = chunk instanceof Uint8Array ? chunk : new Uint8Array(chunk);
      let offset = 0;
      let code;
      try {
        do {
          const result = decoder.dec(input.subarray(offset), BROTLI_OUT_CHUNK);
          const out = result.buf;
          code = result.code;
          offset += result.input_offset;
          result.free();
          if (out.byteLength > 0) {
            controller.enqueue(out);
          }
        } while (code === brotli.BrotliStreamResultCode.NeedsMoreOutput);
      } catch (err) {
        freeDecoder();
        controller.error(err);
        return;
      }
      if (code === brotli.BrotliStreamResultCode.ResultSuccess) {
        finished = true;
      } else if (code !== brotli.BrotliStreamResultCode.NeedsMoreInput) {
        freeDecoder();
        controller.error(new Error(`Brotli stream decode failed (code ${code})`));
      }
    },
    flush(controller) {
      freeDecoder();
      if (!finished) {
        controller.error(new Error("Truncated Brotli stream for WebAssembly module"));
      }
    },
    cancel() {
      freeDecoder();
    },
  });

  const decompressedStream = brResponse.body.pipeThrough(transform);
  return new Response(decompressedStream, {
    headers: { "Content-Type": "application/wasm" },
  });
}

async function initBrotliDecoder() {
  const brotli = await import("./vendor/brotli/brotli_dec_wasm.js");
  await brotli.default();
  return brotli;
}

function showStartupError(error) {
  document.documentElement.dataset.shadowError = String(error);
  const splash = document.querySelector(".ferroui-splash");
  if (splash) {
    splash.dataset.failed = "true";
    splash.setAttribute("role", "alert");
    splash.textContent = `netDxf Shadow Studio could not start.\n${error}`;
  }
  console.error(error);
}

async function probeWebGpuAvailable() {
  let timerId;
  try {
    const gpu = globalThis.navigator?.gpu;
    if (typeof gpu?.requestAdapter !== "function") {
      return false;
    }
    const adapterPromise = Promise.resolve()
      .then(() => gpu.requestAdapter())
      .catch(() => null);
    const timeout = new Promise((resolve) => {
      timerId = setTimeout(() => resolve(null), 2000);
    });
    return Boolean(await Promise.race([adapterPromise, timeout]));
  } catch {
    return false;
  } finally {
    if (timerId !== undefined) {
      clearTimeout(timerId);
    }
  }
}

try {
  const isBrotli = useBrotliWasm();
  // Fetch fonts, probe WebGPU adapter availability, and start Brotli decoder + `.wasm.br` fetch in parallel.
  const fontsPromise = fetchFontAssets();
  const webGpuPromise = probeWebGpuAvailable();
  const brResponsePromise = isBrotli ? fetch(WASM_BR_URL, { credentials: "same-origin" }) : null;
  const brotliModulePromise = isBrotli ? initBrotliDecoder() : null;

  const loaded = await loadModule({
    script: "./netdxf-ferroui-studio-browser.js",
    element: document.getElementById("out"),
  });
  if (loaded) {
    const runtimeOptions = isBrotli
      ? {
          instantiateWasm(imports, receiveInstance) {
            createBrotliWasmResponse(brResponsePromise, brotliModulePromise)
              .then((wasmResponse) => WebAssembly.instantiateStreaming(wasmResponse, imports))
              .then(({ instance, module }) => receiveInstance(instance, module))
              .catch((err) => {
                showStartupError(err);
              });
            return {};
          },
        }
      : undefined;

    const [runtime, fonts, hasWebGpu] = await Promise.all([
      loaded.createRuntime(runtimeOptions),
      fontsPromise,
      webGpuPromise,
    ]);
    FerroExports.attach(runtime);
    if (typeof runtime.setWebGpuAvailable === "function") {
      runtime.setWebGpuAvailable(hasWebGpu);
    }
    for (const [assetPath, bytes] of fonts) {
      runtime.registerFontAsset(assetPath, bytes);
    }
    globalThis.shadowStudio = runtime;
    runtime.runMain(globalThis.location.href);
    document.documentElement.dataset.shadowReady = "true";
  }
} catch (error) {
  showStartupError(error);
}
