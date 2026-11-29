import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import { resolveProxyTarget } from "../lib/vercel-proxy.js";

const BASE = "https://aidc-backend.example.com";

describe("Vercel API proxy routing", () => {
  it("forwards multi-segment API paths and preserves query params without leaking __proxy_path", () => {
    expect(resolveProxyTarget("/api/proxy?__proxy_path=integration/discovery", BASE)?.toString())
      .toBe("https://aidc-backend.example.com/api/integration/discovery");

    expect(resolveProxyTarget("/api/proxy?__proxy_path=analytics/operations&days=30", BASE)?.toString())
      .toBe("https://aidc-backend.example.com/api/analytics/operations?days=30");

    expect(resolveProxyTarget("/api/proxy?__proxy_path=applications/123e4567-e89b-12d3-a456-426614174000/redirect-uris", BASE)?.toString())
      .toBe("https://aidc-backend.example.com/api/applications/123e4567-e89b-12d3-a456-426614174000/redirect-uris");

    expect(resolveProxyTarget("/api/proxy?__proxy_path=applications/123e4567-e89b-12d3-a456-426614174000/scopes", BASE)?.toString())
      .toBe("https://aidc-backend.example.com/api/applications/123e4567-e89b-12d3-a456-426614174000/scopes");
  });

  it("forwards auth routes to /auth/* with query parameters intact", () => {
    expect(resolveProxyTarget("/api/auth-proxy?__proxy_path=login", BASE, { auth: true })?.toString())
      .toBe("https://aidc-backend.example.com/auth/login");

    expect(resolveProxyTarget("/api/auth-proxy?__proxy_path=callback&code=abc&state=xyz", BASE, { auth: true })?.toString())
      .toBe("https://aidc-backend.example.com/auth/callback?code=abc&state=xyz");
  });

  it("rejects traversal and scheme-relative paths", () => {
    expect(resolveProxyTarget("/api/proxy?__proxy_path=../admin", BASE)).toBeNull();
    expect(resolveProxyTarget("/api/proxy?__proxy_path=//evil.example/steal", BASE)).toBeNull();
    expect(resolveProxyTarget("//evil.example/steal", BASE)).toBeNull();
  });

  it("configures vercel.json with explicit multi-segment /api/:path* and /auth/:path* rewrites", () => {
    const config = JSON.parse(fs.readFileSync(path.resolve("vercel.json"), "utf8"));
    const sources = (config.rewrites || []).map((r) => `${r.source} -> ${r.destination}`);
    expect(sources).toContain("/api/:path* -> /api/proxy?__proxy_path=:path*");
    expect(sources).toContain("/auth/:path* -> /api/auth-proxy?__proxy_path=:path*");
  });
});
