// @vitest-environment jsdom
import { invoke, isTauri } from "@tauri-apps/api/core";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test, vi } from "vitest";
import { NodeLinkButton, NodeLinkField } from "./node-link";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), isTauri: vi.fn() }));

test("opening a node link dispatches to the browser without selecting the node", () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const container = document.createElement("div");
  const root = createRoot(container);
  const select = vi.fn();
  const link = "https://example.org/docs?q=한글#intro";
  const open = vi.spyOn(window, "open").mockImplementation(() => null);
  try {
    act(() => root.render(<div onClick={select}><NodeLinkButton link={link} /></div>));
    const button = container.querySelector("button")!;
    vi.mocked(isTauri).mockReturnValue(true);
    button.click();
    expect(invoke).toHaveBeenCalledWith("open_node_link", { link });
    vi.mocked(isTauri).mockReturnValue(false);
    button.click();
    expect(open).toHaveBeenCalledWith(link, "_blank", "noopener,noreferrer");
    expect(select).not.toHaveBeenCalled();
  } finally {
    act(() => root.unmount());
    open.mockRestore();
  }
});

test("the inspector commits valid URLs and removal, and keeps invalid input out of the DAG", () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const container = document.createElement("div");
  const root = createRoot(container);
  const commit = vi.fn();
  try {
    act(() => root.render(<NodeLinkField link="http://example.org" disabled={false} onCommit={commit} />));
    const input = container.querySelector("input")!;
    const edit = (value: string) => {
      // Use the native setter as a browser edit would, bypassing React's tracked JS property.
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
      act(() => { input.dispatchEvent(new Event("input", { bubbles: true })); });
      act(() => { input.dispatchEvent(new FocusEvent("focusout", { bubbles: true })); });
    };
    edit("file:///tmp/doc");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(commit).not.toHaveBeenCalled();
    edit("https://example.org/new");
    expect(commit).toHaveBeenLastCalledWith("https://example.org/new");
    edit("");
    expect(commit).toHaveBeenLastCalledWith(undefined);
  } finally {
    act(() => root.unmount());
  }
});

test("an unlinked node shows no URL and leaving the field empty does not create a link", () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const container = document.createElement("div");
  const root = createRoot(container);
  const commit = vi.fn();
  try {
    act(() => root.render(<NodeLinkField disabled={false} onCommit={commit} />));
    const input = container.querySelector("input")!;
    expect(input.value).toBe("");
    expect(input.placeholder).not.toMatch(/https?:\/\//i);
    act(() => { input.dispatchEvent(new FocusEvent("focusout", { bubbles: true })); });
    expect(commit).not.toHaveBeenCalled();
  } finally {
    act(() => root.unmount());
  }
});
