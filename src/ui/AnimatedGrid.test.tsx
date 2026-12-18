// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/react";
import { AnimatedGrid } from "./AnimatedGrid";

afterEach(cleanup);

describe("ReactBits Animated Grid adaptation", () => {
  it("is a decorative layer that inherits the surface colour", () => {
    const { container } = render(<AnimatedGrid />);
    const grid = container.querySelector(".animated-grid");
    expect(grid?.getAttribute("aria-hidden")).toBe("true");
  });

  it("exposes cell size, duration and fade as custom properties", () => {
    const { container } = render(<AnimatedGrid cell={34} duration={0} fade={48} />);
    const style = (container.querySelector(".animated-grid") as HTMLElement).style;
    expect(style.getPropertyValue("--animated-grid-cell")).toBe("34px");
    expect(style.getPropertyValue("--animated-grid-duration")).toBe("0s");
    expect(style.getPropertyValue("--animated-grid-fade")).toBe("48px");
  });

  it("leaves the custom properties alone when no override is given", () => {
    const { container } = render(<AnimatedGrid className="landing-cta-grid" />);
    const style = (container.querySelector(".animated-grid") as HTMLElement).style;
    expect(style.getPropertyValue("--animated-grid-cell")).toBe("");
    expect(container.querySelector(".landing-cta-grid")).toBeTruthy();
  });
});
