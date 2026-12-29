import { isTauri } from "@tauri-apps/api/core";
import { useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import * as api from "./api";
import type { Author, Version } from "./api";

type Viewing<T> = { version: Version; document: T };

/** Records each change to `document` with its author, and shows earlier versions. `check` throws for a version, maybe from someone else's file, that cannot be shown. */
export function useHistory<T>(document: T, onError: (cause: unknown) => void, check = (version: unknown) => version as T) {
  const report = useRef(onError);
  report.current = onError;
  const id = useRef("");
  id.current ||= crypto.randomUUID();
  // the document before its first change, written only once there is one
  const opened = useRef<T | null>(document);
  const text = useRef<string | null>(null);
  text.current ??= JSON.stringify(document);
  const agent = useRef(false);
  const pending = useRef<{ by: Author; document: T; apart: boolean } | null>(null);
  const apart = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const [versions, setVersions] = useState<Version[] | null>(null);
  const [viewing, setViewing] = useState<Viewing<T> | null>(null);
  const requested = useRef("");

  // a failure is reported and never stops the document itself from being saved
  function run(job: () => Promise<void>) {
    return queue.current = queue.current.then(job).catch((cause) => report.current(cause));
  }

  function flush() {
    clearTimeout(timer.current);
    timer.current = undefined;
    const change = pending.current;
    if (!change) return queue.current;
    const before = opened.current;
    pending.current = opened.current = null;
    return run(async () => {
      if (before) await api.recordHistory(id.current, "file", before);
      await api.recordHistory(id.current, change.by, change.document, change.apart);
    });
  }

  // before paint, so that it runs inside byAgent
  useLayoutEffect(() => {
    if (!isTauri()) return;
    const now = JSON.stringify(document);
    if (now === text.current) return;
    text.current = now;
    const by = agent.current ? "agent" : "me";
    if (pending.current && pending.current.by !== by) void flush();
    pending.current = { by, document, apart: apart.current || !!pending.current?.apart };
    apart.current = false;
    timer.current ??= setTimeout(() => void flush(), 3000);
  }, [document]);

  async function view(version: Version) {
    requested.current = version.name;
    try {
      const document = check(await api.readHistory(id.current, version.name));
      if (requested.current === version.name) setViewing({ version, document });
    } catch (cause) {
      report.current(cause);
    }
  }

  return {
    /** Another document takes the window over. `known` is the history a draft was kept with. */
    open(document: T, path: string | null, known?: string | null) {
      if (!isTauri()) return;
      void flush();
      opened.current = document;
      text.current = JSON.stringify(document);
      void run(async () => {
        // a new id first, so a failure never mixes this document into the last one's history
        id.current = known ?? crypto.randomUUID();
        if (!known && path) id.current = await api.openHistory(path);
      });
    },
    /** The document was saved to `path`. */
    bind(path: string) {
      if (!isTauri()) return;
      void flush();
      void run(async () => { id.current = await api.bindHistory(id.current, path); });
    },
    /** Applies a change that came over MCP. */
    byAgent(change: () => void) {
      agent.current = true;
      try { flushSync(change); }
      finally { agent.current = false; }
    },
    /** The next change starts a version of its own, so what it replaces stays in the history. */
    split() {
      void flush();
      apart.current = true;
    },
    flush,
    /** Deletes the history of a document that was discarded before it had a file. */
    forget() {
      clearTimeout(timer.current);
      timer.current = undefined;
      pending.current = null;
      return run(() => api.forgetHistory(id.current));
    },
    id: () => id.current,
    versions, viewing, view,
    async show() {
      try {
        await flush();
        const before = opened.current;
        opened.current = null;
        if (before) await run(() => api.recordHistory(id.current, "file", before));
        const list = await api.listHistory(id.current);
        setViewing(null);
        setVersions(list);
        if (list.length) await view(list[0]);
      } catch (cause) {
        report.current(cause);
      }
    },
    close() {
      requested.current = "";
      setVersions(null);
      setViewing(null);
    },
  };
}

export type History<T> = ReturnType<typeof useHistory<T>>;
