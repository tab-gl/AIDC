// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { AUTH_FAILURE_MESSAGE, consumeAuthFailure, hasAuthFailure } from "./authFailure";

afterEach(() => window.history.replaceState(null, "", "/"));

describe("auth failure marker", () => {
  it("recognises the backend's failure landing", () => {
    window.history.replaceState(null, "", "/?auth=failed");
    expect(hasAuthFailure()).toBe(true);
    window.history.replaceState(null, "", "/?auth=ok");
    expect(hasAuthFailure()).toBe(false);
  });

  it("reads and clears the marker in one step so a refresh cannot resurrect it", () => {
    window.history.replaceState(null, "", "/?auth=failed#overview");
    expect(consumeAuthFailure()).toBe(true);
    expect(window.location.search).toBe("");
    expect(window.location.hash).toBe("#overview");
    expect(consumeAuthFailure()).toBe(false);
  });

  it("ignores unrelated query strings", () => {
    window.history.replaceState(null, "", "/?auth=failed&x=1");
    consumeAuthFailure();
    expect(window.location.search).toBe("?x=1");
  });

  it("carries an honest, non-technical message", () => {
    expect(AUTH_FAILURE_MESSAGE).toMatch(/could not complete the sign-in/i);
  });
});
