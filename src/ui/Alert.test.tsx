// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Alert } from "./Alert";

afterEach(cleanup);

describe("Componentry Alert adaptation", () => {
  it("exposes an alert role and a screen-reader-only title", () => {
    render(<Alert ariaTitle="Sign-in failed">Session was not created.</Alert>);
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("Session was not created.");
    expect(alert.querySelector(".sr-only")?.textContent).toBe("Sign-in failed");
  });

  it("defaults the accessible title to the colour", () => {
    render(<Alert color="warning">Heads up.</Alert>);
    expect(screen.getByRole("alert").querySelector(".sr-only")?.textContent).toBe("warning alert");
  });

  it("unmounts the content once dismissed (mounted=\"visible\")", () => {
    render(<Alert dismissible>Session was not created.</Alert>);
    fireEvent.click(screen.getByRole("button", { name: "Dismiss alert" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps the content mounted but hidden when mounted=\"always\"", () => {
    render(<Alert dismissible mounted="always">Session was not created.</Alert>);
    fireEvent.click(screen.getByRole("button", { name: "Dismiss alert" }));
    // The alert stays in the tree but leaves the accessibility tree.
    const alert = screen.getByRole("alert", { hidden: true });
    expect(alert.getAttribute("aria-hidden")).toBe("true");
    expect(alert.textContent).toContain("Session was not created.");
  });

  it("renders the dismiss button with exactly one close class", () => {
    render(<Alert dismissible>Session was not created.</Alert>);
    const close = screen.getByRole("button", { name: "Dismiss alert" });
    expect(close.className).toBe("c9y-alert-close");
    expect(close.classList.length).toBe(1);
  });

  it("supports a controlled active state and reports the dismiss event", () => {
    const deactivate = vi.fn();
    const { rerender } = render(<Alert dismissible active deactivate={deactivate}>Controlled.</Alert>);
    fireEvent.click(screen.getByRole("button", { name: "Dismiss alert" }));
    expect(deactivate).toHaveBeenCalledTimes(1);
    // Still active: the owner has not reacted yet.
    expect(screen.getByRole("alert")).toBeTruthy();
    rerender(<Alert dismissible active={false} deactivate={deactivate}>Controlled.</Alert>);
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
