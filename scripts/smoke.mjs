// Drives headless Chrome over the DevTools protocol for scripts/smoke.sh.
// Node 22+ (built-in WebSocket); no npm packages.
//
//   node scripts/smoke.mjs <chrome> <base-url> <out-dir> name=query...
//
// For each case: load base-url?query, wait until the app has rendered frames, fail on
// any console error, exception, or status message, and save <out-dir>/<name>.png.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [chromePath, base, outDir, ...cases] = process.argv.slice(2);
const WIDTH = 1400;
const HEIGHT = 900;
// The app counts rendered frames in <html data-frames>; enough for the UI to settle.
const READY_FRAMES = 30;
const TIMEOUT_MS = 20000;
// Builds without the frame counter: wait this long after the status clears.
const FALLBACK_SETTLE_MS = 2000;

const profile = mkdtempSync(join(tmpdir(), "smoke-chrome-"));
const chrome = spawn(chromePath, [
  "--headless=new",
  "--enable-unsafe-webgpu",
  "--remote-debugging-port=0",
  `--user-data-dir=${profile}`,
  `--window-size=${WIDTH},${HEIGHT}`,
  "about:blank",
]);
const exited = new Promise((resolve) => chrome.once("exit", resolve));
const cleanup = async () => {
  chrome.kill();
  await exited; // Chrome writes to its profile while shutting down.
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch (error) {
    console.warn(`could not remove ${profile}: ${error.message}`);
  }
};

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const browserUrl = await new Promise((resolve, reject) => {
  let log = "";
  chrome.stderr.on("data", (chunk) => {
    log += chunk;
    const match = log.match(/DevTools listening on (ws:\/\/\S+)/);
    if (match) resolve(match[1]);
  });
  chrome.on("exit", (code) => reject(new Error(`Chrome exited (${code}):\n${log}`)));
});

const socket = new WebSocket(browserUrl);
await new Promise((resolve) => socket.addEventListener("open", resolve, { once: true }));
let nextId = 1;
const pending = new Map();
const listeners = new Set();
socket.addEventListener("message", ({ data }) => {
  const message = JSON.parse(data);
  if (message.id && pending.has(message.id)) {
    const { resolve, reject } = pending.get(message.id);
    pending.delete(message.id);
    message.error ? reject(new Error(message.error.message)) : resolve(message.result);
  } else {
    for (const listener of listeners) listener(message);
  }
});
const send = (method, params = {}, sessionId) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    socket.send(JSON.stringify({ id, method, params, sessionId }));
  });

async function runCase(name, query) {
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const call = (method, params) => send(method, params, sessionId);
  const errors = [];
  const listener = ({ method, params, sessionId: from }) => {
    if (from !== sessionId) return;
    if (method === "Runtime.consoleAPICalled" && params.type === "error") {
      errors.push(params.args.map((a) => a.value ?? a.description).join(" "));
    } else if (method === "Runtime.exceptionThrown") {
      errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
    } else if (method === "Log.entryAdded" && params.entry.level === "error") {
      errors.push(params.entry.text);
    }
  };
  listeners.add(listener);
  await call("Runtime.enable");
  await call("Log.enable");
  await call("Page.enable");
  await call("Emulation.setDeviceMetricsOverride", {
    width: WIDTH,
    height: HEIGHT,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const url = `${base}/${query ? `?${query}` : ""}`;
  await call("Page.navigate", { url });

  let ready = false;
  let clearedAt = null;
  let status = "";
  const started = Date.now();
  while (!ready && errors.length === 0 && Date.now() - started < TIMEOUT_MS) {
    await sleep(100);
    const { result } = await call("Runtime.evaluate", {
      expression: `JSON.stringify({
        status: document.getElementById("status")?.textContent ?? "",
        frames: document.documentElement.dataset.frames,
      })`,
      returnByValue: true,
    });
    const state = JSON.parse(result.value);
    status = state.status;
    if (state.frames !== undefined) {
      ready = Number(state.frames) >= READY_FRAMES;
    } else if (status === "") {
      clearedAt ??= Date.now();
      ready = Date.now() - clearedAt >= FALLBACK_SETTLE_MS;
    }
  }
  const { data } = await call("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(outDir, `${name}.png`), Buffer.from(data, "base64"));
  listeners.delete(listener);
  await send("Target.closeTarget", { targetId });

  const problems = [...errors];
  if (!ready && problems.length === 0) {
    problems.push(status ? `status: ${status}` : `not ready after ${TIMEOUT_MS} ms`);
  }
  return { url, problems };
}

let failed = false;
try {
  for (const entry of cases) {
    const split = entry.indexOf("=");
    const name = entry.slice(0, split);
    const { url, problems } = await runCase(name, entry.slice(split + 1));
    if (problems.length) {
      failed = true;
      console.log(`FAIL ${name} (${url})`);
      for (const problem of problems.slice(0, 5)) console.log(`  ${problem}`);
    } else {
      console.log(`ok   ${name} -> ${join(outDir, `${name}.png`)}`);
    }
  }
} finally {
  socket.close();
  await cleanup();
}
process.exit(failed ? 1 : 0);
