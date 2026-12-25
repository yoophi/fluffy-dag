import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export type DraftInfo = { id: string; title: string; path: string | null; keptAt: number; history: string | null };
export type Draft<T> = DraftInfo & { document: T };
/** Work that is not in the document's file yet. */
export type Unsaved = { title: string; path: string | null; history: string | null; document: unknown };

export const keepDraft = (unsaved: Unsaved) => invoke<void>("keep_draft", unsaved);
/** Deletes this window's draft. */
export const dropDraft = () => invoke<void>("drop_draft");
/** Leaves this window's draft on disk for later. */
export const releaseDraft = () => invoke<void>("release_draft");
export const listDrafts = (startup: boolean) => invoke<DraftInfo[]>("list_drafts", { startup });
export const claimDraft = <T>(id: string) => invoke<Draft<T>>("claim_draft", { id });
/** The draft this window was opened for, or was writing to before a reload. */
export const boundDraft = <T>() => invoke<Draft<T> | null>("bound_draft");
export const openDraftWindow = (id: string) => invoke<void>("open_draft_window", { id });
export const discardDraft = (id: string) => invoke<void>("discard_draft", { id });

/** The app is about to quit and waits for `flush`. */
export function onFlushDrafts(flush: () => Promise<void>) {
  const view = getCurrentWebviewWindow();
  return view.listen<string>("flush-drafts", ({ payload: reply }) =>
    void flush().then(() => true, () => false).then((kept) => view.emit(reply, kept)));
}

export function onShowDrafts(show: () => void) {
  return getCurrentWebviewWindow().listen("show-drafts", show);
}
