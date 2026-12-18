// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/react";
import { SplitText } from "./SplitText";

beforeEach(() => {
  class Observer {
    observe() {}
    unobserve() {}
    disconnect() {}
    takeRecords() { return []; }
  }
  globalThis.IntersectionObserver = Observer as never;
});

afterEach(cleanup);

describe("ReactBits Split Text adaptation", () => {
  it("keeps the whole phrase as one accessible name", () => {
    const { container } = render(<SplitText text="Identity infrastructure." />);
    const wrapper = container.querySelector(".split-text");
    expect(wrapper?.getAttribute("aria-label")).toBe("Identity infrastructure.");
    const characters = wrapper?.querySelectorAll(".split-text-char") || [];
    expect(characters).toHaveLength("Identity infrastructure.".length);
    // Characters are decorative; the wrapper carries the name.
    for (const character of characters) expect(character.getAttribute("aria-hidden")).toBe("true");
  });

  it("renders one non-breaking space for a gap", () => {
    const { container } = render(<SplitText text="a b" />);
    const characters = container.querySelectorAll(".split-text-char");
    expect(characters[1]?.textContent).toBe("\u00A0");
  });
});
