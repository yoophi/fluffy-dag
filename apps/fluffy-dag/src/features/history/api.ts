import { invoke } from "@tauri-apps/api/core";

/** `file` is the document as it was opened, when that differs from the last known version. */
export type Author = "me" | "agent" | "file";
export type Version = { name: string; at: number; by: Author };

/** The id of the history that belongs to the file at `path`. */
export const openHistory = (path: string) => invoke<string>("open_history", { path });
/** The document was saved or moved to `path`; resolves to the history it goes on with. */
export const bindHistory = (id: string, path: string) => invoke<string>("bind_history", { id, path });
/** `apart` starts a new version even right after a change by the same author. */
export const recordHistory = (id: string, by: Author, document: unknown, apart = false) => invoke<void>("record_history", { id, by, document, apart });
export const listHistory = (id: string) => invoke<Version[]>("list_history", { id });
export const readHistory = (id: string, name: string) => invoke<unknown>("read_history", { id, name });
export const forgetHistory = (id: string) => invoke<void>("forget_history", { id });
