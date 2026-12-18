import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api, request, resolveApiOrigin } from "./api";

describe("API origin resolution", () => {
  it("stays same-origin unless a valid http(s) origin is configured", () => {
    expect(resolveApiOrigin(undefined)).toBe("");
    expect(resolveApiOrigin("   ")).toBe("");
    expect(resolveApiOrigin("ftp://nope")).toBe("");
    expect(resolveApiOrigin("https://user:pass@nope")).toBe("");
    expect(resolveApiOrigin("https://nope.test/?x=1")).toBe("");
    expect(resolveApiOrigin("https://api.console.ace-base.cc/")).toBe("https://api.console.ace-base.cc");
  });

  it("ignores a configured /api prefix so the base is not doubled into /api/api", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(resolveApiOrigin("https://api.console.ace-base.cc/api")).toBe("https://api.console.ace-base.cc");
    expect(resolveApiOrigin("https://api.console.ace-base.cc/api/")).toBe("https://api.console.ace-base.cc");
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });
});

describe("API requests", () => {
  let events: EventTarget;

  beforeEach(() => {
    events = new EventTarget();
    vi.stubGlobal("window", Object.assign(events, { setTimeout, clearTimeout }));
    vi.stubGlobal("document", { cookie: "other=1; aidc_csrf=token%20value" });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("sends credentials, decoded CSRF token and JSON content type on mutations", async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ deleted: true }), { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.applications.remove("app/id");
    const [url, options] = fetch.mock.calls[0]!;
    expect(url).toBe("/api/applications/app%2Fid");
    expect(options.credentials).toBe("include");
    expect(options.method).toBe("DELETE");
    expect(options.headers.get("X-CSRF-Token")).toBe("token value");
    expect(options.headers.has("Content-Type")).toBe(false);
  });

  it("uses the correct non-API logout endpoint and emits auth-required on 401", async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: "Expired", code: "EXPIRED" }), { status: 401 }));
    const listener = vi.fn();
    events.addEventListener("aidc-auth-required", listener);
    vi.stubGlobal("fetch", fetch);
    await expect(api.auth.logout()).rejects.toMatchObject({ status: 401, code: "EXPIRED", message: "Expired" });
    expect(fetch.mock.calls[0]![0]).toBe("/auth/logout");
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it("does not emit auth-required during the initial session check", async () => {
    const listener = vi.fn();
    events.addEventListener("aidc-auth-required", listener);
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(null, { status: 401 })));
    await expect(api.auth.me()).rejects.toMatchObject({ status: 401 });
    expect(listener).not.toHaveBeenCalled();
  });

  it("preserves a caller's content type and supports empty successful responses", async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetch);
    await expect(request("/test", { method: "POST", headers: { "Content-Type": "text/plain" }, body: "hi" })).resolves.toBeNull();
    expect(fetch.mock.calls[0]![1].headers.get("Content-Type")).toBe("text/plain");
  });

  it("encodes a JSON body and does not send CSRF headers on safe requests", async () => {
    const fetch = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetch);
    await api.applications.create({ name: "Test", description: "Example" });
    const [, post] = fetch.mock.calls[0]!;
    expect(post.headers.get("Content-Type")).toBe("application/json");
    expect(JSON.parse(post.body)).toEqual({ name: "Test", description: "Example" });
    await api.applications.list();
    expect(fetch.mock.calls[1]![1].headers.has("X-CSRF-Token")).toBe(false);
  });

  it("propagates caller cancellation while the response is being read", async () => {
    const controller = new AbortController();
    vi.stubGlobal("fetch", vi.fn((_url, options: RequestInit) => Promise.resolve({
      ok: true,
      json: () => new Promise((_resolve, reject) => options.signal!.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")), { once: true }))
    })));
    const result = request("/slow", { signal: controller.signal });
    await Promise.resolve();
    controller.abort();
    await expect(result).rejects.toMatchObject({ name: "AbortError" });
  });


  it("shares one in-flight read between simultaneous callers", async () => {
    let release: (value: Response) => void = () => {};
    const fetch = vi.fn(() => new Promise<Response>((resolve) => { release = resolve; }));
    vi.stubGlobal("fetch", fetch);
    const first = request<{ ok: boolean }>("/shared-read");
    const second = request<{ ok: boolean }>("/shared-read");
    expect(fetch).toHaveBeenCalledTimes(1);
    release(new Response(JSON.stringify({ ok: true }), { status: 200 }));
    await expect(first).resolves.toEqual({ ok: true });
    await expect(second).resolves.toEqual({ ok: true });
    expect(fetch).toHaveBeenCalledTimes(1);
    // The next read is a fresh request rather than a cached response.
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({ ok: false }), { status: 200 })));
    await expect(request<{ ok: boolean }>("/shared-read")).resolves.toEqual({ ok: false });
  });

  it("reports timeout if the response body is aborted while being read", async () => {
    vi.useFakeTimers();
    vi.stubGlobal("window", Object.assign(events, { setTimeout, clearTimeout }));
    vi.stubGlobal("fetch", vi.fn((_url, options: RequestInit) => Promise.resolve({
      ok: true,
      json: () => new Promise((_resolve, reject) => options.signal!.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")), { once: true }))
    })));
    const result = request("/slow");
    const assertion = expect(result).rejects.toMatchObject({ name: "TimeoutError", status: 408 });
    await vi.advanceTimersByTimeAsync(15_000);
    await assertion;
  });
});
