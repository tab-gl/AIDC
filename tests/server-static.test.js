import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { spawn } from "node:child_process";
import http from "node:http";
import net from "node:net";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";
import { gzipStatic, resolveStaticPath } from "../server.mjs";

// Static serving is the only thing between the public internet and the bundle directory,
// so containment and headers are checked directly as well as over HTTP.

describe("static path containment", () => {
  const root = path.join(path.sep, "srv", "app", "dist");

  test("keeps ordinary paths inside the bundle", () => {
    expect(resolveStaticPath(root, "/index.html")).toBe(path.join(root, "index.html"));
    expect(resolveStaticPath(root, "/")).toBe(root + path.sep);
    expect(resolveStaticPath(root, "/assets/app.js")).toBe(path.join(root, "assets", "app.js"));
  });

  test("rejects parent traversal and sibling directories that share the prefix", () => {
    expect(resolveStaticPath(root, "/../secret")).toBeNull();
    expect(resolveStaticPath(root, "/../../etc/passwd")).toBeNull();
    expect(resolveStaticPath(root, "/../dist-evil/secret")).toBeNull();
    expect(resolveStaticPath(root, "/assets/../../package.json")).toBeNull();
  });

  test("rejects null bytes and non-string input", () => {
    expect(resolveStaticPath(root, "/index.html\0.png")).toBeNull();
    expect(resolveStaticPath(root, undefined)).toBeNull();
  });
});

const serverPath = fileURLToPath(new URL("../server.mjs", import.meta.url));
const workspace = path.dirname(serverPath);
let child;
let port;
let shellMissing = false;
let fixtureCreated = false;
const fixture = path.join(workspace, "dist", "assets", "compression-fixture.css");

async function availablePort() {
  const server = net.createServer();
  await new Promise((resolve, reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  await new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve()));
  return port;
}

async function waitForServer() {
  const deadline = Date.now() + 5_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error(`Server exited with code ${child.exitCode}.`);
    try {
      const response = await fetch(`http://127.0.0.1:${port}/healthz`, { signal: AbortSignal.timeout(300) });
      if (response.ok) return;
    } catch { /* not up yet */ }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw new Error("Server did not start in time.");
}

function request(method, pathname) {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: "127.0.0.1", port, method, path: pathname }, (response) => {
      const chunks = [];
      response.on("data", (chunk) => chunks.push(chunk));
      response.on("end", () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks).toString("utf8") }));
    });
    req.on("error", reject);
    req.end();
  });
}

beforeAll(async () => {
  // The suite must pass on a fresh checkout, where `dist/` does not exist yet. The SPA
  // fallback reads `dist/index.html`, so stand one in for the real build if it is absent.
  const shell = path.join(workspace, "dist", "index.html");
  shellMissing = !fs.existsSync(shell);
  if (shellMissing) {
    fs.mkdirSync(path.dirname(shell), { recursive: true });
    fs.writeFileSync(shell, "<!doctype html><title>AIDC test shell</title>");
  }
  // A text asset large enough to compress, so the HTTP assertions have something real to
  // fetch whether or not a build has been run. Removed again in afterAll.
  fs.mkdirSync(path.dirname(fixture), { recursive: true });
  fixtureCreated = !fs.existsSync(fixture);
  if (fixtureCreated) fs.writeFileSync(fixture, `/* ${"compression fixture ".repeat(80)} */\n`);
  port = await availablePort();
  child = spawn(process.execPath, [serverPath], {
    cwd: workspace,
    env: { ...process.env, PORT: String(port), AIDC_BACKEND_URL: "http://127.0.0.1:1" },
    stdio: "ignore"
  });
  await waitForServer();
}, 10_000);

afterAll(async () => {
  if (child && child.exitCode === null) {
    child.kill("SIGTERM");
    await new Promise((resolve) => {
      child.once("exit", resolve);
      setTimeout(resolve, 2_000).unref();
    });
  }
  if (fixtureCreated) fs.rmSync(fixture, { force: true });
  if (shellMissing) fs.rmSync(path.join(workspace, "dist"), { recursive: true, force: true });
});

describe("static responses", () => {
  test("sends the security policy with a not-found response", async () => {
    const response = await request("GET", "/definitely-not-here");
    expect([200, 404]).toContain(response.status);
    expect(response.headers["x-content-type-options"]).toBe("nosniff");
    expect(response.headers["x-frame-options"]).toBe("DENY");
    expect(response.headers["content-security-policy"]).toContain("default-src 'self'");
    expect(response.headers["content-security-policy"]).toContain("frame-ancestors 'none'");
  });

  test("refuses to read outside the bundle", async () => {
    const response = await request("GET", "/..%2fpackage.json");
    expect(response.status).toBe(403);
    expect(response.body).not.toContain("\"name\"");
  });

  test("only serves static files with GET and HEAD", async () => {
    const response = await request("POST", "/");
    expect(response.status).toBe(405);
    expect(response.headers.allow).toBe("GET, HEAD");
  });

  test("404s a missing hashed asset instead of returning the SPA shell as JavaScript", async () => {
    const response = await request("GET", "/assets/aidc-missing.js");
    expect(response.status).toBe(404);
    expect(response.headers["content-type"]).toContain("text/plain");
    expect(response.body).toBe("Not found");
  });

  test("serves the SPA shell for an unknown extension-less route", async () => {
    const response = await request("GET", "/applications/anything");
    expect(response.status).toBe(200);
    expect(response.headers["content-type"]).toContain("text/html");
  });
});

// Most of the payload is text and the console is routinely opened on a phone, so the text
// types must go out gzipped — while images, fonts and anything too small stay as they are.
describe("response compression", () => {
  const gzipReq = { headers: { "accept-encoding": "gzip, br" } };
  const payload = Buffer.alloc(2048, 97);

  test("gzips a text asset once and reuses the compressed copy", () => {
    const first = gzipStatic(path.join(workspace, "bundle.css"), payload, gzipReq);
    expect(first).toBeInstanceOf(Buffer);
    expect(gunzipSync(first).equals(payload)).toBe(true);
    expect(first.length).toBeLessThan(payload.length);
    expect(gzipStatic(path.join(workspace, "bundle.css"), payload, gzipReq)).toBe(first);
  });

  test("skips binary types, tiny payloads and clients that do not accept gzip", () => {
    expect(gzipStatic(path.join(workspace, "logo.png"), payload, gzipReq)).toBeNull();
    expect(gzipStatic(path.join(workspace, "bundle.css"), Buffer.alloc(64, 97), gzipReq)).toBeNull();
    expect(gzipStatic(path.join(workspace, "bundle.css"), payload, { headers: {} })).toBeNull();
    expect(gzipStatic(path.join(workspace, "bundle.css"), payload, { headers: { "accept-encoding": "br" } })).toBeNull();
  });

  function requestRaw(method, pathname, headers = {}) {
    return new Promise((resolve, reject) => {
      const req = http.request({ host: "127.0.0.1", port, method, path: pathname, headers }, (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) }));
      });
      req.on("error", reject);
      req.end();
    });
  }

  test("gzips an asset over HTTP and advertises the negotiation", async () => {
    const response = await requestRaw("GET", "/assets/compression-fixture.css", { "accept-encoding": "gzip" });
    expect(response.status).toBe(200);
    expect(response.headers["content-encoding"]).toBe("gzip");
    expect(response.headers.vary).toBe("accept-encoding");
    expect(gunzipSync(response.body).length).toBeGreaterThan(512);
  });

  test("leaves the same asset uncompressed for a client without gzip", async () => {
    const response = await requestRaw("GET", "/assets/compression-fixture.css", { "accept-encoding": "identity" });
    expect(response.status).toBe(200);
    expect(response.headers["content-encoding"]).toBeUndefined();
    expect(response.body.length).toBeGreaterThan(512);
  });
});

// The sign-in flow is a top-level navigation: `/auth/login` and `/auth/callback` must reach
// the backend through the proxy. On a static publish they used to 404, which surfaced to the
// user as "Not found" right in the middle of authenticating.
describe("auth proxy routing", () => {
  const documentNavigation = { "sec-fetch-dest": "document" };

  function requestWithHeaders(method, pathname, headers) {
    return new Promise((resolve, reject) => {
      const req = http.request({ host: "127.0.0.1", port, method, path: pathname, headers }, (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks).toString("utf8") }));
      });
      req.on("error", reject);
      req.end();
    });
  }

  test("proxies the OAuth entry points instead of serving a static 404", async () => {
    for (const pathname of ["/auth/login", "/auth/callback?code=abc&state=xyz", "/auth", "/api/me"]) {
      const response = await request("GET", pathname);
      expect(response.status).not.toBe(404);
      expect(response.headers["content-type"]).toContain("application/json");
    }
  });

  test("shows a readable page for a browser navigation when the backend is down", async () => {
    const response = await requestWithHeaders("GET", "/auth/login", documentNavigation);
    expect(response.status).toBe(502);
    expect(response.headers["content-type"]).toContain("text/html");
    expect(response.body).toContain("cannot reach Ace ID");
    expect(response.body).toContain('href="/"');
  });

  test("keeps machine-readable errors for fetch callers", async () => {
    const response = await request("GET", "/api/me");
    expect(response.status).toBe(502);
    expect(JSON.parse(response.body).code).toBe("AIDC_BACKEND_UNAVAILABLE");
  });
});
