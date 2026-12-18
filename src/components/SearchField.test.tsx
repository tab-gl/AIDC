// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { SearchField, type SearchItem } from "./SearchField";

const ITEMS: SearchItem[] = [
  { id: "route:overview", label: "Overview", hint: "Page" },
  { id: "app:1", label: "Billing", hint: "Application" },
  { id: "app:2", label: "Checkout", hint: "Application" }
];

afterEach(cleanup);

describe("SearchField", () => {
  it("opens a listbox of matches and chooses with the keyboard", () => {
    const onSelect = vi.fn();
    render(<SearchField items={ITEMS} onSelect={onSelect} />);
    fireEvent.click(screen.getByRole("button", { name: "Search" }));

    const input = screen.getByRole("combobox", { name: "Search pages and applications" });
    fireEvent.change(input, { target: { value: "check" } });
    const options = screen.getAllByRole("option");
    expect(options).toHaveLength(1);
    expect(options[0]?.textContent).toContain("Checkout");

    fireEvent.keyDown(input, { key: "Enter" });
    expect(onSelect).toHaveBeenCalledWith("app:2");
    // Choosing closes the field again.
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("announces no matches as a status instead of a fake option", () => {
    render(<SearchField items={ITEMS} onSelect={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    const input = screen.getByRole("combobox", { name: "Search pages and applications" });

    fireEvent.change(input, { target: { value: "zzz" } });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.queryAllByRole("option")).toHaveLength(0);
    expect(screen.getByRole("status").textContent).toBe("No matches");
    // Nothing to point at, so the combobox must not reference a missing listbox.
    expect(input.getAttribute("aria-controls")).toBeNull();
  });

  it("closes on Escape and on a pointer outside the field", () => {
    const { container } = render(<SearchField items={ITEMS} onSelect={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    const input = screen.getByRole("combobox", { name: "Search pages and applications" });

    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("combobox")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(container).toBeTruthy();
  });
});
