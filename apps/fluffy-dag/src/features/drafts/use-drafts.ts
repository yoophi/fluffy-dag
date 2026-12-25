import { isTauri } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import * as api from "./api";
import type { Draft, DraftInfo, Unsaved } from "./api";

/**
 * Writes unsaved work to disk soon after each change. It deletes a draft only when the work it wrote
 * itself has been saved, or on `drop`, so a draft that failed to load is never lost.
 */
export function createKeeper(read: () => Unsaved | null, onError: (cause: unknown) => void, delay = 500) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let kept = false;
  let queue: Promise<unknown> = Promise.resolve();
  function run(job: () => Promise<void>) {
    clearTimeout(timer);
    timer = undefined;
    const result = queue.then(job);
    queue = result.catch(() => {});
    return result;
  }
  const flush = () => run(async () => {
    const unsaved = read();
    if (unsaved) {
      await api.keepDraft(unsaved);
      kept = true;
    } else if (kept) {
      await api.dropDraft();
      kept = false;
    }
  });
  return {
    flush,
    // not restarted by later changes, so continuous editing is written too
    touch() { timer ??= setTimeout(() => void flush().catch(onError), delay); },
    drop: () => run(async () => { await api.dropDraft(); kept = false; }),
    async release() {
      await flush();
      await run(async () => { await api.releaseDraft(); kept = false; });
    },
  };
}

/** Ends typing: a field reports its text when it loses focus. */
export function commitTyping() {
  const active = document.activeElement;
  if (active instanceof HTMLElement) flushSync(() => active.blur());
}

export type LeaveChoice = "save" | "keep" | "discard" | "cancel";

type Options<T> = {
  /** The unsaved work as it is now, or null while everything is saved. */
  read: () => Unsaved | null;
  /** Saves to the document's file. False when the user cancels or it fails. */
  save: () => Promise<boolean>;
  /** Shows a draft in this window as unsaved work. Rejects when it cannot. */
  restore: (draft: Draft<T>) => void | Promise<void>;
  /** Whether a draft of `path` may replace what this window shows. */
  replaceable: (path: string | null) => boolean;
  /** The user discarded the unsaved work, whose draft is already gone. */
  discarded?: () => unknown;
  /** Finishes saves already under way before the app quits. */
  settle?: () => unknown;
  onError: (cause: unknown) => void;
};

/** `changes` are the values whose change may leave unsaved work. */
export function useDrafts<T>(options: Options<T>, changes: unknown[]) {
  const latest = useRef(options);
  latest.current = options;
  const [keeper] = useState(() => createKeeper(() => latest.current.read(), (cause) => latest.current.onError(cause)));
  const [asking, setAsking] = useState<((choice: LeaveChoice) => void) | null>(null);
  const [list, setList] = useState<DraftInfo[] | null>(null);

  function touch() {
    if (isTauri()) keeper.touch();
  }
  useEffect(touch, changes);

  /** Call after writing the file: a draft of anything newer starts over from the file as it is now. */
  function saved() {
    if (isTauri()) void keeper.drop().then(keeper.flush).catch((cause) => latest.current.onError(cause));
  }

  /**
   * Asks what to do with unsaved work before this window shows something else. Resolves to null to stay,
   * otherwise to a function that carries out the choice: call it right before leaving.
   */
  async function leave(): Promise<(() => Promise<void>) | null> {
    commitTyping();
    const unsaved = latest.current.read();
    if (!isTauri()) return !unsaved || window.confirm("저장하지 않은 변경을 버릴까요?") ? async () => {} : null;
    if (!unsaved) return keeper.flush;
    const choice = await new Promise<LeaveChoice>((resolve) => setAsking(() => resolve));
    setAsking(null);
    if (choice === "cancel") return null;
    if (choice === "keep") return keeper.release;
    // ask again about changes that arrived while saving or while the question was open
    if (choice === "save") return await latest.current.save() ? leave() : null;
    if (JSON.stringify(latest.current.read()) !== JSON.stringify(unsaved)) return leave();
    return async () => {
      await keeper.drop();
      await latest.current.discarded?.();
    };
  }

  /** Lists kept drafts: all of them, or only those of the file at `path` when it has any. */
  async function show(path?: string, startup = false) {
    if (!isTauri()) return;
    try {
      const drafts = (await api.listDrafts(startup)).filter((draft) => path === undefined || draft.path === path);
      if (drafts.length || (path === undefined && !startup)) setList(drafts);
    } catch (cause) {
      latest.current.onError(cause);
    }
  }

  function forget(id: string) {
    setList((current) => {
      const rest = current?.filter((draft) => draft.id !== id) ?? [];
      return rest.length ? rest : null;
    });
  }

  async function open(draft: DraftInfo) {
    try {
      if (latest.current.replaceable(draft.path)) await adopt(await api.claimDraft<T>(draft.id));
      else await api.openDraftWindow(draft.id);
      forget(draft.id);
    } catch (cause) {
      latest.current.onError(cause);
    }
  }

  async function adopt(draft: Draft<T>) {
    try {
      await latest.current.restore(draft);
    } catch (cause) {
      await api.releaseDraft();
      throw cause;
    }
  }

  /** Loads the draft this window was opened for. Call it once the window can show a document. */
  async function resume() {
    const draft = await api.boundDraft<T>();
    if (draft) await adopt(draft);
  }

  async function discard(id: string) {
    try {
      await api.discardDraft(id);
      forget(id);
    } catch (cause) {
      latest.current.onError(cause);
    }
  }

  useEffect(() => {
    if (!isTauri()) return;
    const listeners = [
      api.onFlushDrafts(async () => {
        commitTyping();
        await latest.current.settle?.();
        await keeper.flush();
      }),
      api.onShowDrafts(() => void show()),
    ];
    void show(undefined, true);
    return () => {
      for (const listener of listeners) void listener.then((stop) => stop()).catch(() => {});
    };
  }, []);

  return { leave, touch, saved, show, resume, open, discard, asking, list, close: () => setList(null) };
}

export type Drafts = ReturnType<typeof useDrafts>;
