// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { ReactFlowProvider } from "@xyflow/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { type Dag } from "../../../entities/dag";
import * as files from "../../../entities/dag/api/documents";
import { useEditor } from "../../../features/edit-dag";
import * as kept from "../../../features/drafts/api";
import * as recorded from "../../../features/history/api";

const nativeWindow = vi.hoisted(() => ({ label: "w-test", onCloseRequested: vi.fn(), destroy: vi.fn() }));
vi.mock("@tauri-apps/api/core", async (original) => ({
  ...await original<typeof import("@tauri-apps/api/core")>(), isTauri: () => true, invoke: async () => null,
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => nativeWindow }));
vi.mock("../../../entities/dag/api/documents");
vi.mock("../../../features/drafts/api");
vi.mock("../../../features/history/api");

type Edit = { document: Dag; revision: number };
type Editor = ReturnType<typeof useEditor>;
let editor: Editor;
let root: Root;
let emit: (edit: Edit) => void;
let container: HTMLElement;

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (cause: Error) => void;
  const promise = new Promise<T>((done, fail) => { resolve = done; reject = fail; });
  return { promise, resolve, reject };
}

function sample(): Dag {
  return {
    version: 2, documentId: crypto.randomUUID(),
    nodes: ["local", "remote"].map((id) => ({ id, title: id, prompt: "", x: 0, y: 0 })), edges: [],
    workspace: { directory: "/project", agent: "pi", sessionId: "conversation" },
  };
}

function title(document: Dag, id: string, text: string): Dag {
  return { ...document, nodes: document.nodes.map((node) => node.id === id ? { ...node, title: text } : node) };
}

function EditorProbe() {
  editor = useEditor();
  return null;
}


async function open(document: Dag, revision: number, path = "/A.yaml") {
  vi.mocked(files.openDocument).mockResolvedValueOnce({ document, path });
  vi.mocked(files.switchDocument).mockResolvedValueOnce(revision);
  await act(async () => { editor.open(); });
}

/** Closes the window; `choice` answers the question about unsaved work, which must then be asked. */
async function closeWindow(choice?: "save" | "keep" | "discard" | "cancel") {
  const preventDefault = vi.fn();
  const handler = nativeWindow.onCloseRequested.mock.calls[0][0];
  let closing!: Promise<void>;
  await act(async () => { closing = handler({ preventDefault }); });
  if (choice) await answer(choice);
  else expect(editor.drafts.asking).toBeNull();
  await act(async () => { await closing; });
  return preventDefault;
}

async function answer(choice: "save" | "keep" | "discard" | "cancel") {
  expect(editor.drafts.asking).not.toBeNull();
  await act(async () => editor.drafts.asking!(choice));
}

async function pause() {
  await act(async () => { await vi.advanceTimersByTimeAsync(600); });
}

beforeEach(async () => {
  vi.resetAllMocks();
  vi.useFakeTimers();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.mocked(kept.listDrafts).mockResolvedValue([]);
  vi.mocked(kept.boundDraft).mockResolvedValue(null);
  vi.mocked(recorded.openHistory).mockResolvedValue("history-of-file");
  vi.mocked(recorded.bindHistory).mockImplementation(async (id) => id);
  vi.mocked(kept.onFlushDrafts).mockResolvedValue(() => {});
  vi.mocked(kept.onShowDrafts).mockResolvedValue(() => {});
  vi.mocked(files.onAgentDocument).mockImplementation(async (listener) => { emit = listener; return () => {}; });
  vi.mocked(files.onCloseWindow).mockResolvedValue(() => {});
  vi.mocked(files.onRunState).mockResolvedValue(() => {});
  vi.mocked(files.getRunState).mockResolvedValue({ active: false, failures: {}, branches: {} });
  vi.mocked(files.listTemplates).mockResolvedValue([]);
  vi.mocked(files.liveDocument).mockResolvedValue(null);
  nativeWindow.onCloseRequested.mockResolvedValue(() => {});
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => { root.render(<ReactFlowProvider><EditorProbe /></ReactFlowProvider>); });
  expect(editor.documentReady).toBe(true);
});

afterEach(async () => {
  await act(async () => { root.unmount(); });
  container.remove();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

test("open applies the newest buffered edit for the incoming UUID and filters old-window events", async () => {
  const a = sample(), b = sample();
  await open(a, 1);
  expect(editor.dirty).toBe(false);
  await act(async () => editor.setStatus("local", "doing"));
  const switchReply = deferred<number>();
  vi.mocked(files.openDocument).mockResolvedValueOnce({ document: b, path: "/B.yaml" });
  vi.mocked(files.switchDocument).mockReturnValueOnce(switchReply.promise);
  await act(async () => { editor.open(); });
  await answer("keep");
  // the outgoing work is written and let go before the next document takes the window over
  expect(kept.keepDraft).toHaveBeenLastCalledWith(expect.objectContaining({
    path: "/A.yaml", document: expect.objectContaining({ documentId: a.documentId }),
  }));
  expect(kept.releaseDraft).toHaveBeenCalledOnce();
  expect(editor.pending).toBe(true);
  expect(editor.dag.documentId).toBe(a.documentId);
  await act(async () => {
    emit({ document: title(b, "remote", "newer change"), revision: 4 });
    emit({ document: title(b, "remote", "older change"), revision: 3 });
    switchReply.resolve(2);
  });
  expect(editor.path).toBe("/B.yaml");
  expect(editor.dag.nodes[1].title).toBe("newer change");
  expect(editor.revision).toBe(4);
  expect(editor.dirty).toBe(true);
  await act(async () => { emit({ document: title(a, "remote", "late change for A"), revision: 8 }); });
  expect(editor.dag.documentId).toBe(b.documentId);
  expect(editor.revision).toBe(4);
});

test("a rejected open keeps the outgoing document, its pending edits", async () => {
  const a = sample(), b = sample();
  await open(a, 1);
  const switchReply = deferred<number>();
  vi.mocked(files.openDocument).mockResolvedValueOnce({ document: b, path: "/B.yaml" });
  vi.mocked(files.switchDocument).mockReturnValueOnce(switchReply.promise);
  await act(async () => { editor.open(); });
  await act(async () => { editor.setStatus("local", "doing"); });
  await act(async () => {
    emit({ document: title(a, "remote", "current document edit"), revision: 2 });
    emit({ document: b, revision: 3 });
    switchReply.reject(new Error("document changed during selection"));
  });
  expect(editor.error).toContain("document changed during selection");
  expect(editor.path).toBe("/A.yaml");
  expect(editor.dag.documentId).toBe(a.documentId);
  expect(editor.dag.nodes[0].status).toBe("doing");
  expect(editor.dag.nodes[1].title).toBe("current document edit");
  expect(editor.revision).toBe(2);
  expect(editor.dirty).toBe(true);
});

test("Save As merges source and fork MCP revisions with an unsynced local edit", async () => {
  const source = sample();
  await open(source, 1);
  const saveReply = deferred<Edit & { path: string }>();
  vi.mocked(files.saveDocument).mockReturnValueOnce(saveReply.promise);
  await act(async () => { editor.save(); });
  const [sourceId, forkId] = vi.mocked(files.saveDocument).mock.calls[0];
  expect(sourceId).toBe(source.documentId);
  expect(editor.pending).toBe(true);
  await act(async () => { editor.setStatus("local", "doing"); });
  const sourceEdit = title(source, "remote", "manual edit to source");
  await act(async () => { emit({ document: sourceEdit, revision: 2 }); });
  expect(editor.dag.nodes[0].status).toBe("doing");
  expect(editor.dag.nodes[1].title).toBe("manual edit to source");
  const disk = { ...sourceEdit, documentId: forkId, workspace: { ...source.workspace, sessionId: undefined } };
  await act(async () => {
    emit({ document: title(disk, "remote", "manual edit to fork"), revision: 4 });
    saveReply.resolve({ document: disk, revision: 3, path: "/fork.yaml" });
  });
  expect(editor.pending).toBe(false);
  expect(editor.dag.documentId).toBe(forkId);
  expect(editor.dag.workspace?.sessionId).toBeUndefined();
  expect(editor.path).toBe("/fork.yaml");
  expect(editor.dag.nodes[0].status).toBe("doing");
  expect(editor.dag.nodes[1].title).toBe("manual edit to fork");
  expect(editor.revision).toBe(4);
  expect(editor.dirty).toBe(true);
  await act(async () => { emit({ document: source, revision: 5 }); });
  await act(async () => { await editor.syncNow(); });
  expect(vi.mocked(files.syncDocument).mock.lastCall).toEqual([editor.dag, editor.prompts, "/fork.yaml", 4]);
  vi.mocked(files.saveDocument).mockResolvedValueOnce({ document: editor.dag, revision: 4, path: "/fork.yaml" });
  await act(async () => { editor.save(); });
  expect(editor.dirty).toBe(false);
});

test.each(["same file", "fork"])("a %s save keeps the disk snapshot distinct from MCP edits made during the write", async (destination) => {
  const source = sample();
  await open(source, 1);
  vi.mocked(files.saveDocument).mockImplementationOnce(async (id, forkId) => {
    const fork = destination === "fork";
    const disk = { ...source, documentId: fork ? forkId : id,
      workspace: fork ? { ...source.workspace, sessionId: undefined } : source.workspace };
    return {
      document: title(disk, "remote", "edited during disk I/O"), savedDocument: disk,
      revision: 2, path: fork ? "/fork.yaml" : "/A.yaml",
    };
  });
  await act(async () => { editor.save(); });
  expect(editor.dag.nodes[1].title).toBe("edited during disk I/O");
  expect(editor.dirty).toBe(true);
  // The next native edit builds on the committed graph, not the older disk snapshot.
  const next = title(editor.dag, "remote", "next MCP edit");
  await act(async () => { emit({ document: next, revision: 3 }); });
  expect(editor.dag.nodes[1].title).toBe("next MCP edit");
  expect(editor.error).toBeNull();
});

test("unsaved work reaches the disk by itself and leaves it once saved", async () => {
  const a = sample();
  await open(a, 1);
  await pause();
  expect(kept.keepDraft).not.toHaveBeenCalled();
  await act(async () => editor.setStatus("local", "doing"));
  await pause();
  expect(kept.keepDraft).toHaveBeenLastCalledWith(expect.objectContaining({ path: "/A.yaml", document: editor.dag }));
  expect(kept.dropDraft).not.toHaveBeenCalled();
  vi.mocked(files.saveDocument).mockResolvedValueOnce({ document: editor.dag, revision: 1, path: "/A.yaml" });
  await act(async () => { editor.save(); });
  expect(editor.dirty).toBe(false);
  expect(kept.dropDraft).toHaveBeenCalled();
});

test("closing asks about unsaved work and deletes its draft only when told to", async () => {
  await open(sample(), 1);
  await act(async () => editor.setStatus("local", "doing"));
  expect(await closeWindow("cancel")).toHaveBeenCalledOnce();
  expect(kept.dropDraft).not.toHaveBeenCalled();
  expect(await closeWindow("keep")).not.toHaveBeenCalled();
  expect(kept.keepDraft).toHaveBeenCalled();
  expect(kept.releaseDraft).toHaveBeenCalledOnce();
  expect(kept.dropDraft).not.toHaveBeenCalled();
  expect(await closeWindow("discard")).not.toHaveBeenCalled();
  expect(kept.dropDraft).toHaveBeenCalledOnce();
});

test("closing after a cancelled save stays open", async () => {
  await open(sample(), 1);
  await act(async () => editor.setStatus("local", "doing"));
  vi.mocked(files.saveDocument).mockResolvedValueOnce(null);
  expect(await closeWindow("save")).toHaveBeenCalledOnce();
  expect(kept.dropDraft).not.toHaveBeenCalled();
});

test("a kept draft comes back as unsaved work under its own document id", async () => {
  const a = sample();
  const draft = { id: "draft", title: "A", path: null, keptAt: 1, history: null };
  vi.mocked(kept.claimDraft).mockResolvedValueOnce({ ...draft, document: a });
  vi.mocked(files.switchDocument).mockResolvedValueOnce(1);
  await act(async () => { await editor.drafts.open(draft); });
  expect(editor.dag.documentId).toBe(a.documentId);
  expect(editor.dag.workspace).toEqual(a.workspace);
  expect(editor.dirty).toBe(true);
  // this window is taken now, so the next draft gets its own
  await act(async () => { await editor.drafts.open({ ...draft, id: "other" }); });
  expect(kept.openDraftWindow).toHaveBeenCalledWith("other");
});

test("a draft that fails to load is let go, never deleted", async () => {
  const draft = { id: "draft", title: "A", path: null, keptAt: 1, history: null };
  vi.mocked(kept.claimDraft).mockResolvedValueOnce({ ...draft, document: sample() });
  vi.mocked(files.switchDocument).mockRejectedValueOnce(new Error("already open"));
  await act(async () => { await editor.drafts.open(draft); });
  await pause();
  expect(editor.error).toContain("already open");
  expect(kept.releaseDraft).toHaveBeenCalledOnce();
  expect(kept.dropDraft).not.toHaveBeenCalled();
});

test("MCP close reports unsaved changes without a dialog, honors a cancellation and closes an approved window", async () => {
  const a = sample();
  await open(a, 1);
  await act(async () => editor.setStatus("local", "doing"));
  const close = vi.mocked(files.onCloseWindow).mock.calls[0][0];
  const request = { documentId: a.documentId!, reply: "receipt", confirm: false };
  const send = async (confirm: boolean) => { await act(async () => { void close({ ...request, confirm }); }); };
  await send(false);
  expect(files.replyToClose).toHaveBeenLastCalledWith(request, "blocked", "저장하지 않은 문서 변경");
  expect(editor.drafts.asking).toBeNull();
  await send(true);
  await answer("cancel");
  expect(nativeWindow.destroy).not.toHaveBeenCalled();
  await send(true);
  await answer("keep");
  expect(kept.releaseDraft).toHaveBeenCalledOnce();
  expect(nativeWindow.destroy).toHaveBeenCalledTimes(1);
});

/** What was recorded so far: who, in which history, and the title of the first node. */
function records() {
  return vi.mocked(recorded.recordHistory).mock.calls.map(([id, by, document]) => [id, by, (document as Dag).nodes[0].title]);
}

test("the edit history tells the user's changes from those an agent made", async () => {
  const document = sample();
  await open(document, 1);
  await act(async () => { emit({ document: title(document, "local", "by agent"), revision: 2 }); });
  await act(async () => editor.setTitle("by me"));
  await act(async () => { await vi.advanceTimersByTimeAsync(4000); });
  expect(records()).toEqual([
    ["history-of-file", "file", "local"], ["history-of-file", "agent", "by agent"], ["history-of-file", "me", "by agent"],
  ]);
  expect(vi.mocked(recorded.recordHistory).mock.calls[2][2]).toMatchObject({ title: "by me" });
  expect(vi.mocked(recorded.recordHistory).mock.calls[2][2]).not.toHaveProperty("documentId");
});

test("restoring a version is the user's own edit of the same document", async () => {
  const document = sample();
  await open(document, 1);
  const id = editor.dag.documentId;
  await act(async () => { emit({ document: title(document, "local", "by agent"), revision: 2 }); });
  vi.mocked(recorded.listHistory).mockResolvedValue([{ name: "2", at: 2, by: "agent" }, { name: "1", at: 1, by: "file" }]);
  const { documentId: _, workspace: __, ...earlier } = document;
  vi.mocked(recorded.readHistory).mockResolvedValue(earlier);
  await act(async () => editor.versions.show());
  await act(async () => editor.versions.view(editor.versions.versions![1]));
  await act(async () => { editor.restoreVersion(editor.versions.viewing!.document); editor.versions.close(); });
  expect(editor.dag).toMatchObject({ documentId: id, nodes: [{ title: "local" }, { title: "remote" }] });
  expect(editor.dirty).toBe(false);
  await act(async () => { await vi.advanceTimersByTimeAsync(4000); });
  expect(records().pop()).toEqual(["history-of-file", "me", "local"]);
});

test("a history that cannot be opened never mixes two documents", async () => {
  await open(sample(), 1);
  vi.mocked(recorded.openHistory).mockRejectedValueOnce("disk");
  await open(sample(), 2, "/B.yaml");
  await act(async () => editor.setStatus("local", "doing"));
  await act(async () => { await vi.advanceTimersByTimeAsync(4000); });
  expect(records().every(([id]) => id !== "history-of-file")).toBe(true);
  expect(editor.error).toContain("disk");
});
