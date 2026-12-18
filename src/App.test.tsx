// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { App } from "./App";

// Integration coverage for both shells: the phone shell (floating icon navigation and the
// account sheet that now owns Settings) and the desktop shell (unchanged side navigation).

const MOBILE_QUERY = /max-width:\s*760px/;

function setViewport(width: number) {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({
      matches: MOBILE_QUERY.test(query) ? width <= 760 : false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
      addListener: () => {},
      removeListener: () => {}
    })
  });
}

function json(body: unknown) {
  return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
}

function mockApi(applicationCount = 0) {
  globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url.includes("/api/me")) return json({ user: { id: "dev-1", name: "Ada Lovelace", email: "ada@example.test" } });
    if (url.includes("/api/applications")) return json({ applications: Array.from({ length: applicationCount }, (_, index) => ({ id: `app-${index + 1}`, name: `Application ${index + 1}` })) });
    if (url.includes("/api/activity")) return json({ events: [] });
    if (url.includes("/api/integration/discovery")) return json({ status: "ready" });
    if (url.includes("/api/health")) return json({ ok: true });
    if (url.includes("/api/analytics")) {
      return json({ days: 7, items: [], total: 0, failedAttempts: 0, uniqueUsers: 0, sessions: { active: 0, recent: [] }, uptime: { operational: 0, total: 0, average_percent: null, applications: [] } });
    }
    return json({});
  }) as never;
}

beforeEach(() => {
  localStorage.clear();
  window.history.replaceState(null, "", "/");
  mockApi();
  class Observer {
    observe() {}
    unobserve() {}
    disconnect() {}
    takeRecords() { return []; }
  }
  globalThis.ResizeObserver = Observer as never;
  globalThis.IntersectionObserver = Observer as never;
  window.scrollTo = vi.fn() as never;
  Element.prototype.scrollTo = vi.fn() as never;
  window.requestAnimationFrame = ((callback: FrameRequestCallback) => window.setTimeout(() => callback(0), 0)) as never;
  window.cancelAnimationFrame = ((handle: number) => window.clearTimeout(handle)) as never;
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe("phone shell", () => {
  it("keeps four destinations in the floating bar and settings behind the profile", async () => {
    setViewport(390);
    render(<App />);
    const nav = await screen.findByRole("navigation", { name: "Primary" });
    for (const label of ["Overview", "Apps", "Insights"]) {
      expect(screen.getByRole("button", { name: label })).toBeTruthy();
    }
    expect(nav.querySelectorAll("button[aria-current]")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Settings" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Ace ID menu" })).toBeNull();
    // The bar is drawn with the HackerNoon Pixel Icon Library.
    expect(nav.querySelectorAll("svg.icon")).toHaveLength(3);
  }, 20_000);

  it("moves the active state and label to the chosen destination", async () => {
    setViewport(390);
    render(<App />);
    const insights = await screen.findByRole("button", { name: "Insights" });
    expect(insights.getAttribute("aria-current")).toBeNull();
    fireEvent.click(insights);
    await waitFor(() => expect(screen.getByRole("button", { name: "Insights" }).getAttribute("aria-current")).toBe("page"));
    expect(window.location.hash).toBe("#insights");
    expect(await screen.findByRole("heading", { name: "Analytics", level: 1 })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Overview" }).getAttribute("aria-current")).toBeNull();
  }, 20_000);

  it("opens the account sheet from the profile photo and reaches settings from it", async () => {
    setViewport(390);
    render(<App />);
    const profile = await screen.findByRole("button", { name: /ace id and settings/i });
    expect(profile.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(profile);
    const dialog = await screen.findByRole("dialog", { name: "Ace ID" });
    expect(dialog.textContent).toContain("Ada Lovelace");
    expect(dialog.textContent).toContain("ada@example.test");
    expect(profile.getAttribute("aria-expanded")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: /^Settings/ }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Settings", level: 1 })).toBeTruthy(), { timeout: 5_000 });
    expect(window.location.hash).toBe("#settings");
    // A settings page is not a bar destination; the profile slot carries the state instead.
    await waitFor(() => expect(screen.getByRole("button", { name: /ace id and settings/i }).className).toContain("is-active"));
  }, 20_000);
});

describe("desktop shell", () => {
  it("still uses the side navigation and account menu", async () => {
    setViewport(1280);
    render(<App />);
    expect(await screen.findByRole("button", { name: "Applications" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Ace ID menu" })).toBeTruthy();
    expect(screen.queryByRole("navigation", { name: "Primary" })).toBeNull();
    expect(screen.getAllByRole("button", { name: "Settings" }).length).toBeGreaterThan(0);
  }, 20_000);
});


describe("sign-in entry point", () => {
  function mockFetchForAuthProbe(probe: () => Promise<Response>) {
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes("/api/me")) {
        return new Response(JSON.stringify({ error: "Sign in to continue.", code: "AUTH_REQUIRED" }), { status: 401, headers: { "content-type": "application/json" } });
      }
      return probe();
    }) as never;
  }

  it("leaves the user on the landing page when the host routes /auth to the backend", async () => {
    setViewport(1280);
    // A redirect is opaque to fetch, which is exactly what a correctly routed host returns.
    mockFetchForAuthProbe(async () => ({ type: "opaqueredirect", status: 0 }) as unknown as Response);
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Continue with Ace ID" }));
    // Give the probe a chance to misreport; a working host must not raise the error screen.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByText(/not routing \/auth/i)).toBeNull();
    expect(screen.getByRole("button", { name: "Continue with Ace ID" })).toBeTruthy();
  }, 20_000);

  it("explains a host that answers 404 for /auth instead of dropping the user on a bare Not found page", async () => {
    setViewport(1280);
    mockFetchForAuthProbe(async () => new Response("Not found", { status: 404 }));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Continue with Ace ID" }));
    expect(await screen.findByText(/not routing \/auth to the AIDC backend/i)).toBeTruthy();
  }, 20_000);

  it("reports an unreachable backend when sign-in starts", async () => {
    setViewport(1280);
    mockFetchForAuthProbe(async () => new Response("down", { status: 502 }));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Continue with Ace ID" }));
    expect(await screen.findByText(/backend answered 502/i)).toBeTruthy();
  }, 20_000);
});

describe("sign-in failure banner", () => {
  it("explains the backend's ?auth=failed landing and clears the marker", async () => {
    setViewport(1280);
    window.history.replaceState(null, "", "/?auth=failed");
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes("/api/me")) {
        return new Response(JSON.stringify({ error: "Sign in to continue.", code: "AUTH_REQUIRED" }), { status: 401, headers: { "content-type": "application/json" } });
      }
      return json({});
    }) as never;
    render(<App />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("could not complete the sign-in");
    expect(window.location.search).toBe("");
  }, 20_000);
});

describe("fixed application limit", () => {
  it("caps each Ace ID at seven applications without requesting a quota endpoint", async () => {
    setViewport(1280);
    mockApi(7);
    render(<App />);
    await screen.findByRole("button", { name: "Ace ID menu" });
    fireEvent.click(screen.getByRole("button", { name: "Applications" }));
    const limitButton = await screen.findByRole("button", { name: "Limit reached" });
    expect(limitButton.getAttribute("aria-disabled")).toBe("true");
    expect(vi.mocked(globalThis.fetch).mock.calls.some(([input]) => String(input).includes("/api/quota"))).toBe(false);
  }, 20_000);
});
