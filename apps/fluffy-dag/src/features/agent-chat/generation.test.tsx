// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it } from "vitest";
import { useGeneration } from "@yoophi/workbench-agent-chat";

it("starts the agent over only when the document changes", () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const seen: number[] = [];
  function Probe({ id }: { id: string | null }) { seen.push(useGeneration(id)); return null; }
  const root = createRoot(document.createElement("div"));
  act(() => root.render(<Probe id={null} />));
  act(() => root.render(<Probe id="a" />));
  act(() => root.render(<Probe id="a" />));
  act(() => root.render(<Probe id="b" />));
  expect([...new Set(seen)]).toEqual([0, 1, 2]);
  expect(seen[seen.length - 1]).toBe(2);
});
