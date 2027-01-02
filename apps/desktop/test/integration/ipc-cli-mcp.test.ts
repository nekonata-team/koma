import { waitUntil } from "../helpers/wait-until.js";
import { isObjectRecord } from "../../src/shared/record.js";
import assert from "node:assert/strict";
import { execFile, execFileSync, spawn, type ChildProcess } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer, type Server } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, it } from "node:test";
import { promisify } from "node:util";
import { inflateSync } from "node:zlib";

const execFileAsync = promisify(execFile);

const electronBin: unknown = require("electron");
assert.ok(typeof electronBin === "string", "Electron must export an executable path");

const APP_ROOT = resolve(__dirname, "..", "..", "..");
const REPO_ROOT = resolve(APP_ROOT, "..", "..");

function parseJsonObject(text: string): Record<string, unknown> {
  const result: unknown = JSON.parse(text);
  assert.ok(isObjectRecord(result), "Expected a JSON object");
  return result;
}

function readStringField(text: string, field: string): string {
  const value = parseJsonObject(text)[field];
  assert.ok(typeof value === "string", `Expected a string for ${field}`);
  return value;
}

function resolveKomaCliBin(): string {
  const targetDir = process.env.CARGO_TARGET_DIR
    ? resolve(REPO_ROOT, process.env.CARGO_TARGET_DIR)
    : join(REPO_ROOT, "target");
  const bin = join(targetDir, "debug", process.platform === "win32" ? "koma.exe" : "koma");
  if (!existsSync(bin)) {
    execFileSync("cargo", ["build", "--locked", "-p", "koma-cli"], {
      cwd: REPO_ROOT,
      stdio: "pipe",
      timeout: 120_000,
    });
  }
  return bin;
}

const MAX_CHILD_LOG_CHARS = 16 * 1024;

interface TrackedProcess {
  child: ChildProcess;
  label: string;
  isExited(): boolean;
  formatDiagnostics(): string;
}

function appendTail(current: string, chunk: string): string {
  const combined = current + chunk;
  return combined.length > MAX_CHILD_LOG_CHARS
    ? combined.slice(combined.length - MAX_CHILD_LOG_CHARS)
    : combined;
}

function spawnTracked(
  command: string,
  args: string[],
  env: Record<string, string | undefined>,
  label: string,
): TrackedProcess {
  const child = spawn(command, args, { env, stdio: "pipe" });
  let stdoutTail = "";
  let stderrTail = "";
  let exitCode: number | null = null;
  let exitSignal: NodeJS.Signals | null = null;
  let exited = false;

  child.stdout?.on("data", (chunk: Buffer) => {
    stdoutTail = appendTail(stdoutTail, chunk.toString("utf8"));
  });
  child.stderr?.on("data", (chunk: Buffer) => {
    stderrTail = appendTail(stderrTail, chunk.toString("utf8"));
  });
  child.once("exit", (code, signal) => {
    exited = true;
    exitCode = code;
    exitSignal = signal;
  });

  return {
    child,
    label,
    isExited: () => exited || child.exitCode !== null || child.signalCode !== null,
    formatDiagnostics: () => {
      const status =
        exited || child.exitCode !== null || child.signalCode !== null
          ? `exited(code=${String(exitCode ?? child.exitCode)}, signal=${String(exitSignal ?? child.signalCode)})`
          : "running";
      const parts = [`${label}[${status}]`];
      const out = stdoutTail.trim();
      const err = stderrTail.trim();
      if (out.length > 0) parts.push(`stdout:\n${out}`);
      if (err.length > 0) parts.push(`stderr:\n${err}`);
      return parts.join("\n");
    },
  };
}

function formatCliError(err: unknown): string {
  if (!(err instanceof Error)) {
    return String(err);
  }
  const parts = [err.message];
  if (isObjectRecord(err)) {
    if (typeof err.stdout === "string" && err.stdout.trim().length > 0) {
      parts.push(`cli stdout: ${err.stdout.trim()}`);
    }
    if (typeof err.stderr === "string" && err.stderr.trim().length > 0) {
      parts.push(`cli stderr: ${err.stderr.trim()}`);
    }
  }
  return parts.join(" | ");
}

function paethPredictor(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

function decodePngPixels(png: Buffer): {
  width: number;
  height: number;
  channels: number;
  pixels: Uint8Array;
} {
  assert.equal(png[0], 0x89);
  assert.equal(png.subarray(1, 4).toString("ascii"), "PNG");
  let offset = 8;
  let width = 0;
  let height = 0;
  let channels = 0;
  const idatChunks: Buffer[] = [];
  while (offset + 12 <= png.length) {
    const length = png.readUInt32BE(offset);
    const type = png.subarray(offset + 4, offset + 8).toString("ascii");
    const data = png.subarray(offset + 8, offset + 8 + length);
    offset += 12 + length;
    if (type === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      const bitDepth = data[8];
      const colorType = data[9];
      const interlace = data[12];
      assert.equal(bitDepth, 8, `Expected 8-bit PNG, got ${String(bitDepth)}`);
      assert.equal(interlace, 0, `Expected non-interlaced PNG, got ${String(interlace)}`);
      assert.ok(
        colorType === 2 || colorType === 6,
        `Unsupported PNG colorType ${String(colorType)}`,
      );
      channels = colorType === 6 ? 4 : 3;
    } else if (type === "IDAT") {
      idatChunks.push(data);
    } else if (type === "IEND") {
      break;
    }
  }
  assert.ok(width > 0 && height > 0 && channels > 0, "Missing PNG IHDR metadata");
  const raw = inflateSync(Buffer.concat(idatChunks));
  const stride = width * channels;
  assert.equal(raw.length, height * (stride + 1), "Unexpected inflated PNG byte length");
  const pixels = new Uint8Array(height * stride);
  for (let y = 0; y < height; y++) {
    const rowStart = y * (stride + 1);
    const filter = raw[rowStart];
    const srcOffset = rowStart + 1;
    const dstOffset = y * stride;
    for (let x = 0; x < stride; x++) {
      const a = x >= channels ? (pixels[dstOffset + x - channels] ?? 0) : 0;
      const b = y > 0 ? (pixels[dstOffset - stride + x] ?? 0) : 0;
      const c = x >= channels && y > 0 ? (pixels[dstOffset - stride + x - channels] ?? 0) : 0;
      const value = raw[srcOffset + x] ?? 0;
      let recon: number;
      if (filter === 0) recon = value;
      else if (filter === 1) recon = (value + a) & 0xff;
      else if (filter === 2) recon = (value + b) & 0xff;
      else if (filter === 3) recon = (value + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) recon = (value + paethPredictor(a, b, c)) & 0xff;
      else throw new Error(`Unsupported PNG filter type: ${String(filter)}`);
      pixels[dstOffset + x] = recon;
    }
  }
  return { width, height, channels, pixels };
}

function countDifferentPixels(
  first: ReturnType<typeof decodePngPixels>,
  second: ReturnType<typeof decodePngPixels>,
  maxRows?: number,
): number {
  assert.equal(first.width, second.width);
  assert.equal(first.height, second.height);
  assert.equal(first.channels, second.channels);
  const rows = Math.min(first.height, maxRows ?? first.height);
  const totalPixels = rows * first.width;
  let diffs = 0;
  for (let p = 0; p < totalPixels; p++) {
    const base = p * first.channels;
    for (let ch = 0; ch < first.channels; ch++) {
      if (first.pixels[base + ch] !== second.pixels[base + ch]) {
        diffs++;
        break;
      }
    }
  }
  return diffs;
}

function glyphFrameCommand(glyph: string): string {
  return process.platform === "win32"
    ? `cls && echo ${glyph.repeat(12)}`
    : `printf '\\033[?25l\\033[2J\\033[H${glyph.repeat(12)}\\r\\n'`;
}

function waitForFile(path: string, timeoutMs = 15_000, proc?: TrackedProcess): Promise<void> {
  return waitUntil(
    () => {
      if (existsSync(path)) return true;
      if (proc?.isExited()) {
        throw new Error(
          `${proc.label} exited before creating ${path}\n${proc.formatDiagnostics()}`,
        );
      }
      return false;
    },
    timeoutMs,
    () => (proc ? `file ${path}\n${proc.formatDiagnostics()}` : `file ${path}`),
    50,
  );
}

async function runCli(
  komaBin: string,
  args: string[],
  env: Record<string, string | undefined>,
  timeoutMs = 15_000,
): Promise<{ stdout: string; stderr: string }> {
  return await execFileAsync(komaBin, args, {
    env: { ...process.env, ...env },
    timeout: timeoutMs,
  });
}

async function waitForCliOutput(
  komaBin: string,
  args: string[],
  env: Record<string, string | undefined>,
  predicate: (stdout: string) => boolean,
  timeoutMs = 10_000,
  proc?: TrackedProcess,
): Promise<string> {
  let lastOut = "";
  let lastErr = "";
  await waitUntil(
    async () => {
      if (proc?.isExited()) {
        throw new Error(
          `${proc.label} exited while waiting for CLI [${args.join(" ")}]\n${proc.formatDiagnostics()}\nlastOut=${lastOut}\nlastErr=${lastErr}`,
        );
      }
      try {
        const { stdout } = await runCli(komaBin, args, env, 5_000);
        lastOut = stdout;
        return predicate(stdout);
      } catch (err) {
        lastErr = formatCliError(err);
        if (proc?.isExited()) {
          throw new Error(
            `${proc.label} exited while waiting for CLI [${args.join(" ")}]\n${proc.formatDiagnostics()}\nlastOut=${lastOut}\nlastErr=${lastErr}`,
            { cause: err },
          );
        }
        return false;
      }
    },
    timeoutMs,
    () =>
      `CLI output [${args.join(" ")}]; last=${lastOut}; err=${lastErr}${proc ? `\n${proc.formatDiagnostics()}` : ""}`,
    100,
  );
  return lastOut;
}

async function mcpPost(
  endpoint: string,
  body: Record<string, unknown>,
  sessionId?: string,
): Promise<{ json: Record<string, unknown>; sessionId: string | undefined }> {
  const headers: Record<string, string> = {
    "content-type": "application/json",
    accept: "application/json, text/event-stream",
  };
  if (sessionId) {
    headers["mcp-session-id"] = sessionId;
  }
  const res = await fetch(endpoint, {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
  const nextSession = res.headers.get("mcp-session-id") ?? sessionId;
  const text = await res.text();
  if (!res.ok) {
    throw new Error(`MCP HTTP ${res.status}: ${text}`);
  }
  if (text.trim().length === 0) {
    return { json: {}, sessionId: nextSession };
  }
  if (text.startsWith("{")) {
    return { json: parseJsonObject(text), sessionId: nextSession };
  }
  const dataLines = text
    .split("\n")
    .filter((line) => line.startsWith("data:"))
    .map((line) => line.slice(5).trim())
    .filter((line) => line.length > 0);
  const last = dataLines[dataLines.length - 1] ?? "{}";
  return { json: parseJsonObject(last), sessionId: nextSession };
}

function listenServer(server: Server): Promise<number> {
  return new Promise((resolvePort, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      if (!addr || typeof addr === "string") {
        reject(new Error("Invalid server address"));
        return;
      }
      resolvePort(addr.port);
    });
  });
}

function closeServer(server: Server): Promise<void> {
  return new Promise((resolveClose) => {
    server.close(() => resolveClose());
  });
}

async function stopChild(target: TrackedProcess | ChildProcess | null): Promise<void> {
  const child = target && "child" in target ? target.child : target;
  if (!child || child.exitCode !== null || child.killed) {
    return;
  }
  await new Promise<void>((resolveExit) => {
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      resolveExit();
    }, 3_000);
    child.once("exit", () => {
      clearTimeout(timer);
      resolveExit();
    });
    child.kill("SIGTERM");
  });
}

const restoreProfile = (komaBin: string, tempRoot: string) => {
  const env = {
    ...process.env,
    KOMA_STATE_DIR: tempRoot,
    KOMA_CONFIG: join(tempRoot, "config.toml"),
    KOMA_SOCKET: join(tempRoot, "koma.sock"),
    KOMA_PROFILE_ID: undefined,
    KOMA_KOMA_ID: undefined,
    KOMA_PRIVATE: undefined,
    KOMA_HEADLESS: "1",
    ...(process.platform === "win32" ? {} : { SHELL: "/bin/sh" }),
  };
  writeFileSync(env.KOMA_CONFIG, "");
  let latest: TrackedProcess | undefined;
  const start = () => {
    latest = spawnTracked(electronBin, [APP_ROOT], env, "electron-restore");
    return latest;
  };
  const cli = (args: string[]) => runCli(komaBin, ["--json", ...args], env);
  const ready = () =>
    waitForCliOutput(komaBin, ["--json", "health"], env, (s) => s.includes("true"), 10_000, latest);
  return { env, start, cli, ready };
};

void describe("Profile IPC, CLI, and MCP Electron integration", () => {
  void it("restores inactive Web Komas only on first CLI use or Sheet visit", async () => {
    const komaBin = resolveKomaCliBin();
    const tempRoot = mkdtempSync(join(tmpdir(), "koma-web-restore-"));
    const { start, cli, ready } = restoreProfile(komaBin, tempRoot);
    const hits: string[] = [];
    const server = createServer((req, res) => {
      if (req.url === "/favicon.ico") {
        res.writeHead(404).end();
        return;
      }
      hits.push(req.url ?? "");
      res.setHeader("Cache-Control", "no-store");
      res.end("<title>Restored</title><input>");
    });
    const base = "http://127.0.0.1:" + (await listenServer(server));
    let app = start();
    try {
      await ready();
      const sheet = readStringField((await cli(["sheet", "new", "Later"])).stdout, "sheet_id");
      const add = async (path: string) =>
        readStringField(
          (await cli(["web", "new", "--end-of", sheet, "--wait", base + path])).stdout,
          "koma_id",
        );
      const first = await add("/first");
      const navigate = await add("/old");
      const reload = await add("/reload");
      await add("/second");
      const allowed = join(tempRoot, "allowed.html");
      const other = join(tempRoot, "other.html");
      writeFileSync(allowed, "<title>Allowed</title>");
      writeFileSync(other, "<title>Other</title>");
      const local = readStringField(
        (await cli(["web", "new", "--end-of", sheet, "--wait", "--koma-api", allowed])).stdout,
        "koma_id",
      );
      await cli(["sheet", "focus", "1"]);
      await stopChild(app);
      hits.length = 0;
      app = start();
      await ready();
      const evaluate = async (id: string, expr: string) =>
        readStringField((await cli(["web", "eval", "--koma", id, expr])).stdout, "value");
      assert.equal(
        await evaluate(first, 'document.querySelector("input").value = "draft"'),
        "draft",
      );
      assert.deepEqual(hits, ["/first"]);
      await cli(["web", "navigate", "--koma", navigate, "--wait", base + "/new"]);
      await cli(["web", "reload", "--koma", reload, "--wait"]);
      assert.deepEqual(hits, ["/first", "/new", "/reload"]);
      await cli(["web", "navigate", "--koma", local, "--wait", other]);
      assert.equal(await evaluate(local, "typeof window.koma"), "undefined");
      await cli(["sheet", "focus", "2"]);
      await waitUntil(() => hits.includes("/second"), 4000, "first Sheet visit");
      await cli(["sheet", "focus", "1"]);
      await cli(["sheet", "focus", "2"]);
      assert.equal(await evaluate(first, 'document.querySelector("input").value'), "draft");
      assert.deepEqual(hits, ["/first", "/new", "/reload", "/second"]);
    } finally {
      await stopChild(app);
      await closeServer(server);
      rmSync(tempRoot, { recursive: true, force: true });
    }
  });

  void it("starts a fresh PTY in the saved directory after a Profile restarts", async () => {
    const komaBin = resolveKomaCliBin();
    const tempRoot = mkdtempSync(join(tmpdir(), "koma-terminal-restore-"));
    const { env, start, cli, ready } = restoreProfile(komaBin, tempRoot);
    const marker = join(tempRoot, "one-shot");
    const waitText = (id: string, text: string) =>
      waitForCliOutput(komaBin, ["--json", "terminal", "text", "--koma", id], env, (out) =>
        readStringField(out, "text")
          .split(/\r?\n/)
          .some((line) => line.trim() === text),
      );
    // The first prompt can arrive after the command echo. Keep the result on its own line.
    const runCmd =
      process.platform === "win32"
        ? `echo once>> "${marker}" && echo CREATED`
        : `echo once >> '${marker}' && printf '\\nCREATED\\n'`;
    const pwdCmd = process.platform === "win32" ? "cd" : "pwd";
    let app = start();
    try {
      await ready();
      const before = await cli(["list"]);
      await assert.rejects(
        cli(["terminal", "new", join(tempRoot, "missing")]),
        /Invalid terminal cwd/,
      );
      assert.equal((await cli(["list"])).stdout, before.stdout);

      const { stdout } = await cli(["terminal", "new", tempRoot, "--run", runCmd]);
      const id = readStringField(stdout, "koma_id");
      await waitText(id, "CREATED");
      assert.equal(readFileSync(marker, "utf8").trim(), "once");
      await stopChild(app);

      app = start();
      await ready();
      await cli(["terminal", "run", "--koma", id, pwdCmd]);
      await waitForCliOutput(komaBin, ["--json", "terminal", "text", "--koma", id], env, (out) =>
        readStringField(out, "text").replaceAll(/\r?\n/g, "").includes(realpathSync(tempRoot)),
      );
      assert.equal(readFileSync(marker, "utf8").trim(), "once");
    } finally {
      await stopChild(app);
      rmSync(tempRoot, { recursive: true, force: true });
    }
  });

  void it("routes all 8 IPC families across two live Profiles, CLI, and loopback MCP", async () => {
    const komaBin = resolveKomaCliBin();
    const tempRoot = mkdtempSync(join(tmpdir(), "koma-e2e-"));
    const workDir = join(tempRoot, "workdir");
    mkdirSync(workDir, { recursive: true });
    mkdirSync(join(tempRoot, "profiles", "alpha"), { recursive: true });
    mkdirSync(join(tempRoot, "profiles", "beta"), { recursive: true });
    const configPath = join(tempRoot, "config.toml");
    writeFileSync(configPath, "[layout]\ngap = 12\n[scale]\nweb = 1.5\n", "utf8");

    const slowHolders: Array<() => void> = [];
    const serverB = createServer((req, res) => {
      if (req.url === "/frame.html") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><html><body>
          <input id="frame-input" type="text" value="" />
          <button id="frame-btn" onclick="document.getElementById('frame-status').textContent = document.getElementById('frame-input').value">Apply</button>
          <div id="frame-status">idle</div>
        </body></html>`);
        return;
      }
      res.writeHead(404);
      res.end("not found");
    });
    const portB = await listenServer(serverB);

    const serverA = createServer((req, res) => {
      if (req.url === "/main.html") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><html><head><title>Main Page</title></head><body>
          <h1>Main Heading</h1>
          <p id="main-copy">Alpha content</p>
          <button id="main-btn" onclick="document.getElementById('main-copy').textContent='Clicked Main'">Main Action</button>
          <iframe src="http://127.0.0.1:${portB}/frame.html" width="320" height="160"></iframe>
        </body></html>`);
        return;
      }
      if (req.url === "/broken") {
        res.destroy();
        return;
      }
      if (req.url === "/with-frame.html") {
        res.writeHead(200, { "content-type": "text/html" });
        res.end('<title>Parent</title><iframe src="/broken"></iframe>');
        return;
      }
      if (req.url === "/fast.html") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          "<!doctype html><html><head><title>Fast Page</title></head><body><p>Fast Ready</p></body></html>",
        );
        return;
      }
      if (req.url === "/slow.html") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.write("<!doctype html><html><body><p>Loading...</p>");
        slowHolders.push(() => {
          if (!res.writableEnded) {
            res.end("</body></html>");
          }
        });
        return;
      }
      res.writeHead(404);
      res.end("not found");
    });
    const portA = await listenServer(serverA);

    let alphaProc: TrackedProcess | null = null;
    let betaProc: TrackedProcess | null = null;
    let mcpProc: ChildProcess | null = null;

    try {
      const baseEnv: Record<string, string | undefined> = {
        ...process.env,
        KOMA_STATE_DIR: tempRoot,
        KOMA_CONFIG: configPath,
        KOMA_SOCKET: undefined,
        KOMA_PRIVATE: undefined,
        KOMA_PROFILE_ID: undefined,
        ...(process.platform === "win32" ? {} : { SHELL: "/bin/sh" }),
      };
      delete baseEnv.KOMA_SOCKET;
      delete baseEnv.KOMA_PRIVATE;
      delete baseEnv.KOMA_PROFILE_ID;
      baseEnv.KOMA_HEADLESS = "1";

      alphaProc = spawnTracked(
        electronBin,
        [APP_ROOT, "--profile", "alpha"],
        baseEnv,
        "electron-alpha",
      );
      betaProc = spawnTracked(
        electronBin,
        [APP_ROOT, "--profile", "beta"],
        baseEnv,
        "electron-beta",
      );

      const alphaEndpointFile = join(tempRoot, "profiles", "alpha", "endpoint");
      const betaEndpointFile = join(tempRoot, "profiles", "beta", "endpoint");
      await waitForFile(alphaEndpointFile, 15_000, alphaProc);
      await waitForFile(betaEndpointFile, 15_000, betaProc);
      const alphaSock = readFileSync(alphaEndpointFile, "utf8").trim();
      const betaSock = readFileSync(betaEndpointFile, "utf8").trim();

      const alphaEnv = { ...baseEnv, KOMA_SOCKET: alphaSock, KOMA_PROFILE_ID: "alpha" };
      const betaEnv = { ...baseEnv, KOMA_SOCKET: betaSock, KOMA_PROFILE_ID: "beta" };

      await waitForCliOutput(
        komaBin,
        ["--json", "health"],
        alphaEnv,
        (s) => s.includes("true"),
        10_000,
        alphaProc,
      );
      await waitForCliOutput(
        komaBin,
        ["--json", "health"],
        betaEnv,
        (s) => s.includes("true"),
        10_000,
        betaProc,
      );

      // Cross-Profile misdelivery rejection (KOMA_PROFILE_ID=alpha sent to beta's socket).
      await assert.rejects(
        () =>
          runCli(komaBin, ["--json", "health"], {
            ...baseEnv,
            KOMA_SOCKET: betaSock,
            KOMA_PROFILE_ID: "alpha",
          }),
        (err: unknown) => {
          const msg = err instanceof Error ? err.message : String(err);
          assert.match(msg, /different Profile/i);
          return true;
        },
      );

      // Terminal: new with cwd & command, text, run, send, press, kill, screenshot.
      const termNew = await runCli(
        komaBin,
        [
          "--json",
          "terminal",
          "new",
          workDir,
          "--run",
          process.platform === "win32"
            ? "cd && echo TERM_READY_MARKER"
            : "pwd; echo TERM_READY_MARKER",
        ],
        alphaEnv,
      );
      const termId = readStringField(termNew.stdout, "koma_id");
      assert.ok(termId.length > 0);

      const termText = await waitForCliOutput(
        komaBin,
        ["--json", "terminal", "text", "--koma", termId, "--lines", "20"],
        alphaEnv,
        (out) => out.includes("TERM_READY_MARKER"),
      );
      const text = readStringField(termText, "text");
      assert.ok(text.includes("TERM_READY_MARKER"));

      await runCli(
        komaBin,
        ["--json", "terminal", "run", "--koma", termId, "echo SECOND_CMD"],
        alphaEnv,
      );
      await waitForCliOutput(
        komaBin,
        ["--json", "terminal", "text", "--koma", termId],
        alphaEnv,
        (out) => out.includes("SECOND_CMD"),
      );
      await runCli(komaBin, ["--json", "terminal", "press", "--koma", termId, "Enter"], alphaEnv);
      if (process.platform !== "win32") {
        await runCli(
          komaBin,
          ["--json", "terminal", "kill", "--koma", termId, "--signal", "INT"],
          alphaEnv,
        );
      }

      const shotPath = join(tempRoot, "term-shot.png");
      await runCli(
        komaBin,
        ["--json", "terminal", "screenshot", "--koma", termId, shotPath],
        alphaEnv,
      );
      const shotBytes = readFileSync(shotPath);
      assert.equal(shotBytes[0], 0x89);
      assert.equal(shotBytes.subarray(1, 4).toString("ascii"), "PNG");
      const visibleWidth = shotBytes.readUInt32BE(16);
      const visibleHeight = shotBytes.readUInt32BE(20);
      assert.ok(visibleWidth > 320 && visibleHeight > 192, "expected real canvas resolution");

      // Sheet, Drawer, Notification, Status, Settings reload.
      const sheetNew = await runCli(
        komaBin,
        ["--json", "sheet", "new", "Aux", "--focus"],
        alphaEnv,
      );
      const sheetId = readStringField(sheetNew.stdout, "sheet_id");
      const sheetList = await runCli(komaBin, ["--json", "sheet", "list"], alphaEnv);
      assert.ok(sheetList.stdout.includes("Aux"));

      // Hidden Sheet terminal screenshot uses the same offscreen canvas renderer without switching Sheets.
      const hiddenShotPath = join(tempRoot, "term-shot-hidden.png");
      await runCli(
        komaBin,
        ["--json", "terminal", "screenshot", "--koma", termId, hiddenShotPath],
        alphaEnv,
      );
      const hiddenShotBytes = readFileSync(hiddenShotPath);
      assert.equal(hiddenShotBytes[0], 0x89);
      assert.equal(hiddenShotBytes.subarray(1, 4).toString("ascii"), "PNG");
      assert.equal(hiddenShotBytes.readUInt32BE(16), visibleWidth);
      assert.equal(hiddenShotBytes.readUInt32BE(20), visibleHeight);

      // Verify actual glyph pixels change when different characters occupy the same cells.
      const glyphShotA = join(tempRoot, "term-glyph-a.png");
      const glyphShotB = join(tempRoot, "term-glyph-b.png");
      await runCli(
        komaBin,
        ["--json", "terminal", "run", "--koma", termId, glyphFrameCommand("A")],
        alphaEnv,
      );
      await waitForCliOutput(
        komaBin,
        ["--json", "terminal", "text", "--koma", termId, "--lines", "10"],
        alphaEnv,
        (out) => {
          const textOut = readStringField(out, "text");
          return textOut.includes("AAAAAAAAAAAA") && !textOut.includes("BBBBBBBBBBBB");
        },
        10_000,
        alphaProc,
      );
      await runCli(
        komaBin,
        ["--json", "terminal", "screenshot", "--koma", termId, glyphShotA],
        alphaEnv,
      );
      await runCli(
        komaBin,
        ["--json", "terminal", "run", "--koma", termId, glyphFrameCommand("B")],
        alphaEnv,
      );
      await waitForCliOutput(
        komaBin,
        ["--json", "terminal", "text", "--koma", termId, "--lines", "10"],
        alphaEnv,
        (out) => {
          const textOut = readStringField(out, "text");
          return textOut.includes("BBBBBBBBBBBB") && !textOut.includes("AAAAAAAAAAAA");
        },
        10_000,
        alphaProc,
      );
      await runCli(
        komaBin,
        ["--json", "terminal", "screenshot", "--koma", termId, glyphShotB],
        alphaEnv,
      );
      const decodedA = decodePngPixels(readFileSync(glyphShotA));
      const decodedB = decodePngPixels(readFileSync(glyphShotB));
      const topBandRows = Math.max(1, Math.floor(decodedA.height / 4));
      const glyphDiffs = countDifferentPixels(decodedA, decodedB, topBandRows);
      assert.ok(
        glyphDiffs > 0,
        `Expected rendered glyph pixel differences between A and B frames (got ${String(glyphDiffs)})`,
      );
      const sheetListAfterShot = await runCli(komaBin, ["--json", "sheet", "list"], alphaEnv);
      const { sheets: sheetsAfterShot } = parseJsonObject(sheetListAfterShot.stdout);
      assert.ok(Array.isArray(sheetsAfterShot));
      const activeAfterShot: unknown = sheetsAfterShot.find(
        (entry: unknown) => isObjectRecord(entry) && entry.is_active === true,
      );
      assert.ok(isObjectRecord(activeAfterShot));
      assert.equal(activeAfterShot.id, sheetId);

      await runCli(komaBin, ["--json", "sheet", "close", "--sheet", sheetId, "--force"], alphaEnv);

      // Terminals created on an unvisited hidden Sheet adopt their requested layout width before ever opening it.
      const unvisitedSheetNew = await runCli(
        komaBin,
        ["--json", "sheet", "new", "HiddenSized"],
        alphaEnv,
      );
      const unvisitedSheetId = readStringField(unvisitedSheetNew.stdout, "sheet_id");
      const narrowNew = await runCli(
        komaBin,
        ["--json", "terminal", "new", workDir, "--end-of", unvisitedSheetId, "--width", "400"],
        alphaEnv,
      );
      const narrowId = readStringField(narrowNew.stdout, "koma_id");
      const wideNew = await runCli(
        komaBin,
        ["--json", "terminal", "new", workDir, "--end-of", unvisitedSheetId, "--width", "1000"],
        alphaEnv,
      );
      const wideId = readStringField(wideNew.stdout, "koma_id");
      const narrowShotPath = join(tempRoot, "term-narrow-hidden.png");
      const wideShotPath = join(tempRoot, "term-wide-hidden.png");
      await runCli(
        komaBin,
        ["--json", "terminal", "screenshot", "--koma", narrowId, narrowShotPath],
        alphaEnv,
      );
      await runCli(
        komaBin,
        ["--json", "terminal", "screenshot", "--koma", wideId, wideShotPath],
        alphaEnv,
      );
      const narrowPng = readFileSync(narrowShotPath);
      const widePng = readFileSync(wideShotPath);
      assert.ok(
        widePng.readUInt32BE(16) > narrowPng.readUInt32BE(16) * 2,
        `expected wide hidden terminal (${String(widePng.readUInt32BE(16))}) > 2x narrow (${String(narrowPng.readUInt32BE(16))})`,
      );
      await runCli(
        komaBin,
        ["--json", "sheet", "close", "--sheet", unvisitedSheetId, "--force"],
        alphaEnv,
      );

      // Beta must not see alpha's terminal.
      const betaKomas = await runCli(komaBin, ["--json", "list"], betaEnv);
      assert.ok(!betaKomas.stdout.includes(termId));

      await runCli(
        komaBin,
        ["--json", "drawer", "keep", `:terminal ${workDir}`, "--title", "WorkDrawer"],
        alphaEnv,
      );
      const drawerList = await runCli(komaBin, ["--json", "drawer", "list"], alphaEnv);
      const { items: drawerItems } = parseJsonObject(drawerList.stdout);
      assert.ok(Array.isArray(drawerItems));
      const firstDrawerItem: unknown = drawerItems[0];
      assert.ok(isObjectRecord(firstDrawerItem) && typeof firstDrawerItem.id === "string");
      await runCli(
        komaBin,
        ["--json", "drawer", "discard", "--koma", firstDrawerItem.id],
        alphaEnv,
      );
      await runCli(komaBin, ["--json", "drawer", "restore"], alphaEnv);
      await runCli(komaBin, ["--json", "drawer", "place", "--koma", firstDrawerItem.id], alphaEnv);

      await runCli(
        komaBin,
        [
          "--json",
          "terminal",
          "run",
          "--koma",
          firstDrawerItem.id,
          process.platform === "win32" ? "echo DRAWER_%CD%" : "echo DRAWER_$(pwd)",
        ],
        alphaEnv,
      );
      await waitForCliOutput(
        komaBin,
        ["--json", "terminal", "text", "--koma", firstDrawerItem.id],
        alphaEnv,
        (out) =>
          readStringField(out, "text")
            .replaceAll(/\r?\n/g, "")
            .includes("DRAWER_" + realpathSync(workDir)),
      );

      const sentNotif = await runCli(
        komaBin,
        ["--json", "notification", "send", "--koma", termId, "--title", "Build", "Succeeded"],
        alphaEnv,
      );
      const notifId = readStringField(sentNotif.stdout, "notification_id");
      const notifList = await runCli(
        komaBin,
        ["--json", "notification", "list", "--unread"],
        alphaEnv,
      );
      assert.ok(notifList.stdout.includes("Succeeded"));
      await runCli(komaBin, ["--json", "notification", "read", notifId], alphaEnv);
      await runCli(komaBin, ["--json", "notification", "unread", notifId], alphaEnv);
      await runCli(komaBin, ["--json", "status", "list"], alphaEnv);

      writeFileSync(configPath, "[layout]\ngap = 20\n[scale]\nweb = 1.5\n", "utf8");
      await runCli(komaBin, ["--json", "settings", "reload"], alphaEnv);

      // Web CLI: OOPIF, zoom 1.5, read, text, eval, scroll, devtools, cancel on navigate, closed ID.
      const webNew = await runCli(
        komaBin,
        ["--json", "web", "new", "--wait", `http://127.0.0.1:${portA}/main.html`],
        alphaEnv,
      );
      const webId = readStringField(webNew.stdout, "koma_id");
      assert.ok(webId.length > 0);

      const snapOut = await waitForCliOutput(
        komaBin,
        ["--json", "web", "snapshot", "--koma", webId],
        alphaEnv,
        (out) => out.includes("Main Action") && out.includes("[iframe]"),
      );
      const snapshotText = readStringField(snapOut, "snapshot");
      assert.ok(snapshotText.includes("[iframe]"));

      // Interact with cross-process iframe element.
      await runCli(
        komaBin,
        ["--json", "web", "fill", "--koma", webId, "#frame-input", "from-oopif"],
        alphaEnv,
      );
      await runCli(komaBin, ["--json", "web", "click", "--koma", webId, "#frame-btn"], alphaEnv);
      await waitForCliOutput(komaBin, ["--json", "web", "text", "--koma", webId], alphaEnv, (out) =>
        out.includes("from-oopif"),
      );

      const readOut = await runCli(komaBin, ["--json", "web", "read", "--koma", webId], alphaEnv);
      assert.ok(readOut.stdout.includes("Main Heading"));

      const evalOut = await runCli(
        komaBin,
        ["--json", "web", "eval", "--koma", webId, "1 + 2"],
        alphaEnv,
      );
      assert.equal(readStringField(evalOut.stdout, "value"), "3");

      await runCli(komaBin, ["--json", "web", "scroll", "--koma", webId, "down"], alphaEnv);
      await runCli(komaBin, ["--json", "web", "devtools"], alphaEnv);

      // Navigation cancellation: start slow wait, then supersede with fast navigate.
      const baseUrlA = `http://127.0.0.1:${portA}`;
      const navigate = (path: string) =>
        runCli(
          komaBin,
          ["--json", "web", "navigate", "--koma", webId, "--wait", baseUrlA + path],
          alphaEnv,
        );
      const slowNavPromise = navigate("/slow.html").then(
        () => ({ ok: true }),
        (err: unknown) => ({ ok: false, msg: err instanceof Error ? err.message : String(err) }),
      );
      await new Promise((r) => setTimeout(r, 150));
      await navigate("/fast.html");
      const slowNavResult = await slowNavPromise;
      assert.equal(slowNavResult.ok, false);

      // The same network error only fails --wait when it affects the main frame.
      await navigate("/with-frame.html");
      await assert.rejects(navigate("/broken"), /Load failed/);

      // Closed Koma ID returns error promptly.
      await runCli(komaBin, ["--json", "close", "--koma", webId], alphaEnv);
      const readClosed = runCli(komaBin, ["--json", "web", "read", "--koma", webId], alphaEnv);
      await assert.rejects(readClosed);

      // Loopback MCP over HTTP.
      mcpProc = spawn(
        komaBin,
        ["--socket", alphaSock, "mcp", "--http", "--port", "0", "--enable-unsafe-tools"],
        { env: alphaEnv, stdio: "pipe" },
      );
      const mcpEndpoint = await new Promise<string>((resolveUrl, rejectUrl) => {
        const timer = setTimeout(
          () => rejectUrl(new Error("Timed out waiting for MCP HTTP URL")),
          10_000,
        );
        let buf = "";
        const onData = (chunk: Buffer): void => {
          buf += chunk.toString("utf8");
          const match = buf.match(/http:\/\/127\.0\.0\.1:\d+\/mcp/);
          if (match) {
            clearTimeout(timer);
            resolveUrl(match[0]);
          }
        };
        mcpProc?.stdout?.on("data", onData);
        mcpProc?.stderr?.on("data", onData);
        mcpProc?.once("exit", (code) => {
          clearTimeout(timer);
          rejectUrl(new Error(`MCP server exited early with code ${String(code)}: ${buf}`));
        });
      });

      const initRes = await mcpPost(mcpEndpoint, {
        jsonrpc: "2.0",
        id: 1,
        method: "initialize",
        params: {
          protocolVersion: "2025-03-26",
          capabilities: {},
          clientInfo: { name: "desktop-test", version: "1.0.0" },
        },
      });
      const mcpSessionId = initRes.sessionId;
      await mcpPost(
        mcpEndpoint,
        { jsonrpc: "2.0", method: "notifications/initialized" },
        mcpSessionId,
      );

      const toolsRes = await mcpPost(
        mcpEndpoint,
        { jsonrpc: "2.0", id: 2, method: "tools/list", params: {} },
        mcpSessionId,
      );
      const { result } = toolsRes.json;
      assert.ok(isObjectRecord(result) && Array.isArray(result.tools));
      const tools = new Set(
        result.tools.map((tool: unknown) => {
          assert.ok(isObjectRecord(tool) && typeof tool.name === "string");
          return tool.name;
        }),
      );
      assert.ok(tools.has("overview"));
      assert.ok(tools.has("open_page"));
      assert.ok(tools.has("snapshot_page"));
      assert.ok(tools.has("read_page"));
      assert.ok(tools.has("read_terminal"));
      assert.ok(tools.has("create_terminal"));

      const mcpWebRes = await mcpPost(
        mcpEndpoint,
        {
          jsonrpc: "2.0",
          id: 3,
          method: "tools/call",
          params: {
            name: "open_page",
            arguments: { url: `http://127.0.0.1:${portA}/main.html` },
          },
        },
        mcpSessionId,
      );
      const mcpWebText = JSON.stringify(mcpWebRes.json);
      const mcpWebIdMatch = mcpWebText.match(/koma-\d+/);
      assert.ok(mcpWebIdMatch, `Expected koma_id in MCP open_page response: ${mcpWebText}`);

      const mcpSnapRes = await mcpPost(
        mcpEndpoint,
        {
          jsonrpc: "2.0",
          id: 4,
          method: "tools/call",
          params: {
            name: "snapshot_page",
            arguments: { koma_id: mcpWebIdMatch[0] },
          },
        },
        mcpSessionId,
      );
      assert.ok(JSON.stringify(mcpSnapRes.json).includes("Main Action"));

      const mcpReadRes = await mcpPost(
        mcpEndpoint,
        {
          jsonrpc: "2.0",
          id: 5,
          method: "tools/call",
          params: {
            name: "read_page",
            arguments: { koma_id: mcpWebIdMatch[0] },
          },
        },
        mcpSessionId,
      );
      assert.ok(JSON.stringify(mcpReadRes.json).includes("Main Heading"));

      const mcpTermShotRes = await mcpPost(
        mcpEndpoint,
        {
          jsonrpc: "2.0",
          id: 6,
          method: "tools/call",
          params: {
            name: "screenshot_terminal",
            arguments: { koma_id: termId },
          },
        },
        mcpSessionId,
      );
      const mcpShotResult = mcpTermShotRes.json.result;
      assert.ok(isObjectRecord(mcpShotResult) && Array.isArray(mcpShotResult.content));
      const mcpImageItem: unknown = mcpShotResult.content.find(
        (item: unknown) => isObjectRecord(item) && item.type === "image",
      );
      assert.ok(isObjectRecord(mcpImageItem) && typeof mcpImageItem.data === "string");
      assert.equal(mcpImageItem.mimeType, "image/png");
      const mcpPng = Buffer.from(mcpImageItem.data, "base64");
      assert.equal(mcpPng[0], 0x89);
      assert.equal(mcpPng.subarray(1, 4).toString("ascii"), "PNG");
      assert.ok(
        mcpPng.readUInt32BE(16) > 320 && mcpPng.readUInt32BE(20) > 192,
        "expected real canvas resolution from MCP screenshot_terminal",
      );

      // Shutdown fail-fast: start slow wait on beta, then terminate beta.
      const betaSlowStartedAt = Date.now();
      const betaSlowPromise = runCli(
        komaBin,
        ["--json", "web", "new", "--wait", `http://127.0.0.1:${portA}/slow.html`],
        betaEnv,
      ).then(
        () => ({ ok: true }),
        (err: unknown) => ({ ok: false, msg: err instanceof Error ? err.message : String(err) }),
      );
      await new Promise((r) => setTimeout(r, 250));
      await stopChild(betaProc);
      betaProc = null;
      const betaSlowResult = await betaSlowPromise;
      assert.equal(betaSlowResult.ok, false);
      assert.ok(
        Date.now() - betaSlowStartedAt < 5_000,
        "Expected shutdown to fail fast without waiting for 10s IPC timeout",
      );
    } finally {
      for (const release of slowHolders) {
        release();
      }
      await stopChild(mcpProc);
      await stopChild(alphaProc);
      await stopChild(betaProc);
      await closeServer(serverA);
      await closeServer(serverB);
      rmSync(tempRoot, { recursive: true, force: true });
    }
  });
});
