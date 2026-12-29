//! Inbound adapter: MCP (JSON-RPC over HTTP POST) for coding agents.
// shortcut: hand-rolled MCP (tools only, no SSE, no sessions); switch to the rmcp crate when resources/prompts/streaming are needed

use std::{
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::Arc,
};

use axum::{
    extract::State,
    http::{uri::Authority, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    application::{DocumentWindows, LiveDag, RunReport},
    domain::Dag,
    infrastructure::DocumentData,
};

const FORMATS: [&str; 3] = ["markdown", "xml", "checklist"];
const ZOOM_MODES: [&str; 2] = ["free", "fit_view"];

mod protocol;

/// What every client is told on connecting. Short, because some clients show it with every tool.
const INSTRUCTIONS: &str = "fluffy-dag shows the work plan the user is drawing as a DAG in its desktop app. \
If the user supplied a documentId, send that UUID on all document calls. Use the top-level version from get_dag as expectedVersion when editing. Otherwise choose your window first: list_windows to identify the user's document, or open_window for your own new plan. \
Use its ID as window on every subsequent call. Call get_instructions before reading or changing that DAG. \
Use these tools when the user asks to show, plan or update work as a DAG, or to carry out the plan on the canvas.";

/// The full guide, the same text Claude Code gets as the plugin's skill, served here so any MCP client can have it.
const GUIDE: &str = include_str!("../../../../../plugins/claude/skills/fluffy-dag/SKILL.md");

/// The guide without the front matter that only a skill loader reads.
fn guide() -> &'static str {
    GUIDE
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(GUIDE, |(_, body)| body.trim_start())
}

const EDGE_FIELDS: [&str; 9] = [
    "shape",
    "bend",
    "sourceSide",
    "targetSide",
    "sourceSlot",
    "targetSlot",
    "strokeStyle",
    "strokeWidth",
    "arrowSize",
];

fn versioned_edit(name: &str) -> bool {
    matches!(
        name,
        "set_dag" | "add_node" | "update_node" | "connect" | "update_edge" | "remove"
    )
}

fn tools() -> Value {
    let side = json!({"enum":["top","right","bottom","left",null], "description":"Pin this end to a side. Its slot defaults to the midpoint. Null restores automatic placement."});
    let bend = json!({"type":["object","null"], "required":["x","y"], "additionalProperties":false,
        "properties":{"x":{"type":"number"},"y":{"type":"number"}},
        "description":"Offset in canvas units from the midpoint of the two endpoints to the curve grip or the orthogonal routing point. null resets it."});
    let shape = json!({"enum":["curve","straight","step"], "description":"Curve (default), straight line, or orthogonal segments with 90-degree turns."});
    let slot = json!({"enum":[-1,0,1,null], "description":"Position along the selected side: first, middle, or last."});
    let border = json!({"type": "object", "required": ["width","style"], "properties": {
        "width": {"type":"integer","minimum":0,"maximum":5}, "style": {"enum":["solid","dashed"]}
    }});
    let mut tools = json!([
        {
            "name": "get_dag",
            "description": "Read the DAG the user currently sees in the fluffy-dag desktop app, including their latest edits, \
    together with `prompt`: the execution prompt the app composed from it (steps numbered in dependency order). \
    Call this before changing the DAG and whenever you need the user's current version. \
    `prompt` is empty for a moment right after `set_dag`; read again if you need it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "format": { "enum": FORMATS, "description": "Notation of `prompt`: markdown headings (default), xml tags, or a checklist. The steps and their order are the same in all three." }
                }
            }
        },
        {
            "name": "set_dag",
            "description": "Replace the whole DAG shown in the fluffy-dag desktop app; the canvas updates immediately and the user can keep editing it. \
    For a small change prefer `add_node`, `update_node`, `connect`, `update_edge` and `remove`, which leave everything else as the user arranged it. \
    A node is a task, a condition (`kind: \"condition\"`, drawn as a diamond), or a sub DAG (`kind: \"subdag\"` with a nested `dag` of its own nodes and edges, drawn as one box and run as one step). \
    A context node (`kind: \"context\"`) is not a step but guidance text in `prompt`; a line from it to a step marks that step as one it applies to, and with no lines it applies to everything. Every edge leaving a condition needs `branch`: \"then\" or \"else\". \
    The graph must be acyclic, except that a condition branch may return to an earlier node with `back: true` to form a loop. \
    `blocks` are optional coloured rectangles drawn behind nodes to group them visually; they do not affect the order. \
    Lay nodes out left to right: about 240 apart on x, about 120 apart on y for parallel nodes. Write titles and prompts in the user's language.",
            "inputSchema": {
                "type": "object",
                "required": ["nodes", "edges"],
                "properties": {
                    "title": { "type": "string", "description": "The document's name, shown on its window. Keep it as read." },
                    "nodes": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["id", "title", "x", "y"],
                            "properties": {
                                "id": { "type": "string", "description": "Unique within the DAG." },
                                "kind": { "enum": ["task", "condition", "subdag", "context", "note", "text"], "description": "Defaults to task. A note is a remark for the user on the canvas only, and text is display text (with `style`): neither takes lines or reaches the prompt." },
                                "style": { "enum": ["title", "body", "caution"], "description": "text only, and required there: a heading, plain body text, or a highlighted warning." },
                                "dag": { "type": "object", "description": "subdag only: the nested DAG, an object with its own `nodes` and `edges` in this same shape. Inner positions are relative to this node." },
                                "each": { "type": "string", "description": "subdag only: what it repeats over, e.g. \"each open GitHub issue\" or, after a step that fetches them, \"each fetched issue\". The inner steps then run once for every item." },
                                "title": { "type": "string", "description": "Short name of the step, at most 160 characters." },
                                "link": { "type": ["string", "null"], "description": "Absolute HTTP or HTTPS URL. Send null to clear it." },
                                "prompt": { "type": "string", "description": "What the agent should do in this step; for a condition, how to decide." },
                                "color": { "type": "string", "description": "The node's own background, #rrggbb. Omit for the default." },
                                "status": { "enum": ["todo", "doing", "done"], "description": "How far the step is; defaults to todo." },
                                "thenDown": { "type": "boolean", "description": "condition only: true when the nodes are stacked top to bottom, so `then` leaves at the bottom and `else` on the right. Keep it as read." },
                                "border": border,
                                "width": { "type": "number", "minimum": 24 },
                                "height": { "type": "number", "minimum": 24 },
                                "x": { "type": "number" },
                                "y": { "type": "number" }
                            }
                        }
                    },
                    "blocks": {
                        "type": "array",
                        "description": "Background rectangles. Supply members for logical groups. A new block with omitted members groups the nodes whose top-left corners it contains. Use [] for decoration. Keep existing membership as read; size one to cover the nodes it groups with about 24 of padding.",
                        "items": {
                            "type": "object",
                            "required": ["id", "color", "x", "y", "width", "height"],
                            "properties": {
                                "id": { "type": "string" },
                                "title": { "type": "string", "description": "Label shown in the block's corner." },
                                "color": { "type": "string", "description": "#rrggbb" },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "width": { "type": "number" },
                                "height": { "type": "number" },
                                "members": { "type": "array", "items": {"type":"string"}, "uniqueItems":true, "description":"IDs of nodes grouped with this background. Set this for every logical group. An empty array creates a plain background." },
                                "locked": { "type": "boolean", "description": "True when the user locked the block so the nodes on it move with it. Keep it as read." }
                            }
                        }
                    },
                    "edges": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["source", "target"],
                            "properties": {
                                "source": { "type": "string", "description": "Id of the node that must finish first." },
                                "target": { "type": "string" },
                                "branch": { "enum": ["then", "else"], "description": "The condition's exit: `then` when it holds, `else` when it does not. Required when source is a condition, forbidden otherwise." },
                                "back": { "type": "boolean", "description": "True for a condition branch that loops back to an earlier node." },
                                "maxLoops": { "type": "integer", "description": "back only: how often the loop may be taken (1 to 100) before the agent must stop and report. Prefer this to saying so in the prompt." },
                                "shape": shape, "bend": bend, "sourceSide": side, "targetSide": side, "sourceSlot": slot, "targetSlot": slot
                            }
                        }
                    }
                }
            }
        }
        ,{
            "name": "add_node",
            "description": "Add one node without touching the rest of the DAG or the user's layout. Give `after` to connect it from an existing node. Left without `x`/`y`, it is placed to the right of that node, or of everything.",
            "inputSchema": {
                "type": "object",
                "required": ["title"],
                "properties": {
                    "id": { "type": "string", "description": "Optional; the next free `T-n` is given when omitted, and returned." },
                    "title": { "type": "string" },
                    "link": { "type": ["string", "null"], "description": "Absolute HTTP or HTTPS URL. Send null to clear it." },
                    "prompt": { "type": "string" },
                    "kind": { "enum": ["task", "condition", "context", "note", "text"], "description": "Defaults to task." },
                    "style": { "enum": ["title", "body", "caution"], "description": "text only, and required there: a heading, plain body text, or a highlighted warning." },
                    "after": { "type": "string", "description": "Id of the node this one follows; a line is drawn from it." },
                    "branch": { "enum": ["then", "else"], "description": "Needed when `after` is a condition." },
                    "x": { "type": "number" },
                    "y": { "type": "number" }
                }
            }
        },
        {
            "name": "update_node",
            "description": "Change fields of one node; fields not given stay as they are.",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "link": { "type": ["string", "null"], "description": "Absolute HTTP or HTTPS URL. Send null to clear it." },
                    "prompt": { "type": "string" },
                    "kind": { "enum": ["task", "condition", "context", "note", "text"] },
                    "style": { "enum": ["title", "body", "caution", null], "description": "text only; send null when turning a text node into another kind." },
                    "color": { "type": "string", "description": "#rrggbb" },
                    "status": { "enum": ["todo", "doing", "done"], "description": "How far the step is. Set `doing` when you start a step and `done` when you finish it: the user watches the canvas to follow your progress. `doing` shows a blue edge, `done` a tick; a done step is skipped in the prompt." }
                }
            }
        },
        {
            "name": "connect",
            "description": "Draw a line from `source` to `target`: target then waits for source. Refused when it would make a cycle, unless it is a condition branch with `back: true`.",
            "inputSchema": {
                "type": "object",
                "required": ["source", "target"],
                "properties": {
                    "source": { "type": "string" },
                    "target": { "type": "string" },
                    "branch": { "enum": ["then", "else"], "description": "Required when source is a condition." },
                    "back": { "type": "boolean" },
                    "shape": shape, "bend": bend, "sourceSide": side, "targetSide": side, "sourceSlot": slot, "targetSlot": slot,
                    "maxLoops": { "type": "integer" }
                }
            }
        },
        {
            "name":"update_edge",
            "description":"Adjust an existing line without changing its dependency or branch. Specify its two node IDs and one or more routing or appearance fields. Omitted fields keep their values.",
            "inputSchema":{"type":"object","required":["source","target"],"additionalProperties":false,
                "anyOf":[{"required":["shape"]},{"required":["bend"]},{"required":["sourceSide"]},{"required":["targetSide"]},{"required":["sourceSlot"]},{"required":["targetSlot"]}],
                "properties":{"source":{"type":"string"},"target":{"type":"string"},"shape":shape,"bend":bend,"sourceSide":side,"targetSide":side,"sourceSlot":slot,"targetSlot":slot}}
        },
        {
            "name":"close_window",
            "description":"Close one named window. By default unsaved work or a busy editor keep it open and a reason is returned. Set confirm to true to offer the user a discard dialog. Read list_windows to verify closure.",
            "inputSchema":{"type":"object","required":["window"],"additionalProperties":false,"properties":{
                "confirm":{"type":"boolean","default":false,"description":"Offer the normal confirmation dialog for unsaved changes."}}}
        },
        {
            "name":"fit_view",
            "description":"Fit this document’s nodes and routed lines into its canvas when showing the plan.",
            "inputSchema":{"type":"object","properties":{}}
        },
        {
            "name": "remove",
            "description": "Remove a node together with its lines (`node`), or one line (`source` and `target`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "source": { "type": "string" },
                    "target": { "type": "string" }
                }
            }
        }
        ,{
            "name": "set_run_mode",
            "description": "Start or end a transient run in this window. Structure is locked while active; end the run to clear failure and branch annotations.",
            "inputSchema": {"type":"object","required":["active"],"properties":{"active":{"type":"boolean"}}}
        },
        {
            "name": "report_run",
            "description": "Report a failed step with reason, or a condition exit with branch and optional loop iteration, during a run. Send just node to clear both annotations before retrying.",
            "inputSchema": {"type":"object","required":["node"],"properties":{
                "node":{"type":"string","description":"Top-level step ID"},
                "reason":{"type":"string","minLength":1},
                "branch":{"enum":["then","else"]},
                "iteration":{"type":"integer","minimum":1}
            }}
        },
        {
            "name": "set_title",
            "description": "Rename the document: the title shown on its window and at the top of the editor. An empty title clears it.",
            "inputSchema": { "type": "object", "required": ["title"], "properties": { "title": { "type": "string", "maxLength": 160 } } }
        },
        {
            "name": "get_instructions",
            "description": "How to use these tools well: when to read first, how to write tasks, conditions, loops and context notes, and how to lay nodes out. Call it for your chosen window before reading or editing the document.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ]);
    let list = tools.as_array_mut().unwrap();
    // pushed apart: one more entry in the literal above exceeds json!'s recursion limit
    list.push(json!({"name":"capture_view",
        "description":"Take a PNG picture of what the document's canvas shows now (at most 1600 px on the long side), to check a layout by eye. Call fit_view first to get every node in the picture.",
        "inputSchema":{"type":"object","properties":{}}}));
    let line_style = json!({
        "strokeStyle": {"enum": ["solid", "dashed", null]},
        "strokeWidth": {"type": ["number", "null"], "exclusiveMinimum": 0},
        "arrowSize": {"type": ["number", "null"], "exclusiveMinimum": 0}
    });
    for tool in list.iter_mut() {
        let properties = match tool["name"].as_str() {
            Some("set_dag") => tool.pointer_mut("/inputSchema/properties/edges/items/properties"),
            Some("connect" | "update_edge") => tool.pointer_mut("/inputSchema/properties"),
            _ => None,
        };
        if let Some(fields) = properties.and_then(Value::as_object_mut) {
            fields.extend(line_style.as_object().unwrap().clone());
        }
        if tool["name"] == "update_edge" {
            let alternatives = tool["inputSchema"]["anyOf"].as_array_mut().unwrap();
            alternatives.extend(
                line_style
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(|key| json!({"required": [key]})),
            );
        }
        tool["inputSchema"]["properties"]["window"] = json!({
            "type": "string", "description": "Window ID from list_windows or open_window. Use to identify a window when documentId is unavailable or ambiguous."
        });
        tool["inputSchema"]["properties"]["documentId"] = json!({
            "type":"string", "description":"Persistent root document UUID. Resolves its currently open window."
        });
        if tool["name"].as_str().is_some_and(versioned_edit) {
            tool["inputSchema"]["properties"]["expectedVersion"] = json!({
                "type":"integer", "minimum":0, "description":"Pass the top-level version from the latest get_dag. Required when editing by documentId."
            });
        }
    }
    for (name, description) in [
        ("list_windows", "List open document windows with their id, documentId, title, path (null if unsaved), and top-level nodeCount."),
        ("open_window", "Open a new document window for your own plan. Returns an object with its id. Use that id as window in every subsequent call."),
        ("close_all_windows", "Ask every document window to close. A window with unsaved changes asks the user first and stays open if they decline; call list_windows afterwards to see what remains. On macOS the app keeps running, elsewhere closing the last window quits it."),
    ] {
        list.push(json!({"name":name, "description":description, "inputSchema":{"type":"object","properties":{},"additionalProperties":false}}));
    }
    list.push(json!({"name":"focus_window", "description":"Bring a document window to the front and give it keyboard focus, restoring it if minimised.",
        "inputSchema":{"type":"object","required":["window"],"properties":{"window":{"type":"string","description":"Window ID from list_windows or open_window."}},"additionalProperties":false}}));
    list.push(json!({"name":"set_zoom_mode", "description":"Set how a document window's canvas zooms. `fit_view` fits every node in view now and again whenever the window is resized, until the user pans or zooms by hand; `free` leaves the view to the user.",
        "inputSchema":{"type":"object","required":["window","mode"],"properties":{
            "window":{"type":"string","description":"Window ID from list_windows or open_window."},
            "mode":{"enum":ZOOM_MODES}},"additionalProperties":false}}));
    tools
}

/// The native windows behind the documents, which only the app can open, close or raise.
pub trait WindowShell: Send + Sync {
    fn open(&self) -> Result<String, String>;
    fn close(&self, id: &str) -> Result<(), String>;
    fn focus(&self, id: &str) -> Result<(), String>;
    fn fit(&self, id: &str) -> Result<(), String>;
    /// A base64 PNG of the window's canvas as drawn now.
    fn capture(&self, id: &str) -> Result<String, String>;
    fn close_one(&self, id: &str, document: &str, confirm: bool) -> Result<String, String>;
    /// Sets how the window's canvas zooms, one of `ZOOM_MODES`.
    fn zoom_mode(&self, id: &str, mode: &str) -> Result<(), String>;
}

struct WindowTools {
    windows: Arc<DocumentWindows>,
    shell: Box<dyn WindowShell>,
}

fn call(server: &WindowTools, params: &Value) -> Result<String, String> {
    let name = params["name"].as_str().unwrap_or("");
    match name {
        "list_windows" => {
            let windows: Vec<_> = server
                .windows
                .list()
                .into_iter()
                .map(|(id, live)| {
                    live.read(|state| {
                        json!({
                            "title": crate::document_window_title(state.dag.title.as_deref()), "id": id,
                            "path": state.path, "documentId": state.dag.document_id, "nodeCount": state.dag.nodes.len()
                        })
                    })
                })
                .collect();
            return Ok(json!(windows).to_string());
        }
        "open_window" => return Ok(json!({"id":server.shell.open()?}).to_string()),
        "close_all_windows" => {
            let ids: Vec<_> = server
                .windows
                .list()
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            for id in &ids {
                server.shell.close(id)?;
            }
            return Ok(json!({ "closing": ids }).to_string());
        }
        "close_window" => {
            let args = &params["arguments"];
            let id = args["window"].as_str().ok_or("window must be a string")?;
            let document = args
                .get("documentId")
                .map(|v| v.as_str().ok_or("documentId must be a UUID"))
                .transpose()?;
            let confirm = args
                .get("confirm")
                .map(|v| v.as_bool().ok_or("confirm must be a boolean"))
                .transpose()?
                .unwrap_or(false);
            let uuid = server.windows.with_target(Some(id), document, |_, live| {
                live.read(|s| s.dag.document_id.clone())
                    .ok_or_else(|| "Document window is still opening".to_string())
            })?;
            return server.shell.close_one(id, &uuid, confirm);
        }
        "focus_window" | "set_zoom_mode" => {
            let id = params["arguments"]["window"]
                .as_str()
                .ok_or("window must be a string")?;
            server.windows.resolve(Some(id))?;
            if name == "focus_window" {
                server.shell.focus(id)?;
                return Ok(format!("ok: focused {id}"));
            }
            let mode = params["arguments"]["mode"].as_str().unwrap_or("");
            if !ZOOM_MODES.contains(&mode) {
                return Err(format!("unknown mode: {mode} (use one of {ZOOM_MODES:?})"));
            }
            server.shell.zoom_mode(id, mode)?;
            return Ok(format!("ok: {id} zooms as {mode}"));
        }
        _ => {}
    }
    let mut arguments = params["arguments"].clone();
    let fields = arguments.as_object_mut();
    let (window, document, expected) = match fields {
        Some(fields) => (
            fields.remove("window"),
            fields.remove("documentId"),
            fields.remove("expectedVersion"),
        ),
        None => (None, None, None),
    };
    let window = window
        .as_ref()
        .map(|v| v.as_str().ok_or("window must be a string"))
        .transpose()?;
    let document = document
        .as_ref()
        .map(|v| v.as_str().ok_or("documentId must be a UUID"))
        .transpose()?;
    let version = expected
        .as_ref()
        .map(|v| {
            v.as_u64()
                .ok_or("expectedVersion must be an unsigned integer")
        })
        .transpose()?;
    if document.is_some() && version.is_none() && versioned_edit(name) {
        return Err(
            "documentId로 편집하려면 get_dag의 최상위 version을 expectedVersion으로 보내세요."
                .into(),
        );
    }
    if name == "capture_view" {
        // outside with_target: the webview may call back into the windows while it draws
        let id = server
            .windows
            .with_target(window, document, |id, _| Ok(id.to_owned()))?;
        return server.shell.capture(&id);
    }
    server
        .windows
        .with_target(window, document, |window_id, live| {
            if name == "fit_view" {
                server.shell.fit(window_id)?;
                return Ok(format!("ok: fitted {window_id}"));
            }
            document_call(live, name, &arguments, version)
        })
}

fn document_call(
    live: &LiveDag,
    name: &str,
    arguments: &Value,
    version: Option<u64>,
) -> Result<String, String> {
    match name {
        "get_dag" => {
            let format = arguments["format"].as_str().unwrap_or("markdown");
            if !FORMATS.contains(&format) {
                return Err(format!("unknown format: {format} (use one of {FORMATS:?})"));
            }
            Ok(live.read(|state| {
                let prompt = state.prompts.get(format).map_or("", String::as_str);
                json!({ "dag": DocumentData::from(&state.dag), "version":state.version, "prompt": prompt, "runState": state.run }).to_string()
            }))
        }
        "set_run_mode" => {
            let active = arguments["active"]
                .as_bool()
                .ok_or("active must be a boolean")?;
            Ok(json!(live.set_run_mode(active)).to_string())
        }
        "report_run" => {
            let report: RunReport =
                serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
            live.report_run(report)?;
            Ok("ok: run updated".into())
        }
        "set_dag" => {
            let document: DocumentData =
                serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
            let mut document = Dag::from(document);
            let summary = format!(
                "ok: the editor now shows {} nodes and {} edges",
                document.nodes.len(),
                document.edges.len()
            );
            live.edit_at(version, false, |previous| {
                group_new_backgrounds(&mut document, Some(previous))?;
                Ok(document)
            })?;
            Ok(summary)
        }
        "get_instructions" => Ok(guide().to_owned()),
        "set_title" => edit(live, version, false, |document| {
            let title = arguments["title"]
                .as_str()
                .ok_or("title must be a string")?
                .trim();
            document["title"] = if title.is_empty() {
                Value::Null
            } else {
                json!(title)
            };
            Ok(format!("ok: the document is titled {title:?}"))
        }),
        "add_node" => edit(live, version, false, |document| {
            let mut node = arguments.clone();
            let nodes = document["nodes"].as_array().cloned().unwrap_or_default();
            let after = node
                .as_object_mut()
                .and_then(|fields| fields.remove("after"));
            let branch = node
                .as_object_mut()
                .and_then(|fields| fields.remove("branch"));
            if node.get("id").is_none() {
                // the next T-n: one past the highest in use or ever given out, so an id is never reused
                let used = nodes
                    .iter()
                    .filter_map(|other| {
                        other["id"]
                            .as_str()?
                            .strip_prefix("T-")?
                            .parse::<u64>()
                            .ok()
                    })
                    .max()
                    .unwrap_or(0);
                let next = used.max(document["serial"].as_u64().unwrap_or(0)) + 1;
                node["id"] = json!(format!("T-{next}"));
                document["serial"] = json!(next);
            }
            // left unplaced, it goes to the right of the node it follows, or of everything
            let anchor = after
                .as_ref()
                .and_then(|id| nodes.iter().find(|other| &other["id"] == id));
            let rightmost = nodes
                .iter()
                .max_by(|a, b| a["x"].as_f64().partial_cmp(&b["x"].as_f64()).unwrap());
            if let Some(fields) = node.as_object_mut() {
                let beside = anchor.or(rightmost);
                let x = beside.map_or(0.0, |n| n["x"].as_f64().unwrap_or(0.0) + 240.0);
                let y = beside.and_then(|n| n["y"].as_f64()).unwrap_or(0.0);
                fields.entry("x").or_insert(json!(x));
                fields.entry("y").or_insert(json!(y));
            }
            let id = node["id"].clone();
            push(document, "nodes", node);
            if let Some(source) = after {
                let mut edge = json!({ "source": source, "target": id });
                if let Some(branch) = branch {
                    edge["branch"] = branch;
                }
                push(document, "edges", edge);
            }
            Ok(format!("ok: added node {id}"))
        }),
        "update_node" => {
            let status_only = arguments.as_object().is_some_and(|fields| {
                fields.len() == 2 && fields.contains_key("id") && fields.contains_key("status")
            });
            edit(live, version, status_only, |document| {
                let id = &arguments["id"];
                let node = document["nodes"]
                    .as_array_mut()
                    .and_then(|nodes| nodes.iter_mut().find(|node| &node["id"] == id))
                    .ok_or(format!("no node {id}"))?;
                for (field, value) in arguments.as_object().into_iter().flatten() {
                    node[field] = value.clone();
                }
                Ok(format!("ok: updated node {id}"))
            })
        }
        "connect" => edit(live, version, false, |document| {
            push(document, "edges", arguments.clone());
            Ok(format!(
                "ok: connected {} to {}",
                arguments["source"], arguments["target"]
            ))
        }),
        "update_edge" => edit(live, version, false, |document| {
            let source = arguments["source"]
                .as_str()
                .ok_or("source must be a node ID")?;
            let target = arguments["target"]
                .as_str()
                .ok_or("target must be a node ID")?;
            let fields = arguments.as_object().unwrap();
            if fields.keys().any(|key| {
                !matches!(key.as_str(), "source" | "target") && !EDGE_FIELDS.contains(&key.as_str())
            }) || !EDGE_FIELDS.iter().any(|key| fields.contains_key(*key))
            {
                return Err(
                    "Supply one or more supported edge routing or appearance fields.".into(),
                );
            }
            let edge = document["edges"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .find(|edge| edge["source"] == source && edge["target"] == target)
                .ok_or_else(|| format!("No line from {source} to {target}"))?;
            for (side, slot) in [("sourceSide", "sourceSlot"), ("targetSide", "targetSlot")] {
                if fields.get(side).is_some_and(Value::is_null) {
                    edge[slot] = Value::Null;
                }
            }
            for field in EDGE_FIELDS {
                if let Some(value) = fields.get(field) {
                    edge[field] = value.clone();
                }
            }
            Ok(format!("ok: updated line from {source} to {target}"))
        }),
        "remove" => edit(live, version, false, |document| {
            let (node, source, target) = (
                &arguments["node"],
                &arguments["source"],
                &arguments["target"],
            );
            let before = (count(document, "nodes"), count(document, "edges"));
            if !node.is_null() {
                keep(document, "nodes", |other| &other["id"] != node);
                for block in document
                    .get_mut("blocks")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    keep(block, "members", |member| member != node);
                }
                keep(document, "edges", |edge| {
                    &edge["source"] != node && &edge["target"] != node
                });
            } else {
                keep(document, "edges", |edge| {
                    !(&edge["source"] == source && &edge["target"] == target)
                });
            }
            let removed = (
                before.0 - count(document, "nodes"),
                before.1 - count(document, "edges"),
            );
            if removed == (0, 0) {
                return Err(
                    "nothing to remove: name a `node`, or the `source` and `target` of a line"
                        .into(),
                );
            }
            Ok(format!(
                "ok: removed {} nodes and {} lines",
                removed.0, removed.1
            ))
        }),
        name => Err(format!("unknown tool: {name}")),
    }
}

/// Legacy backgrounds retain their behavior on a read/write round trip. For a new
/// background, coordinates are a shorthand for membership when the layout is unambiguous.
fn group_new_backgrounds(dag: &mut Dag, previous: Option<&Dag>) -> Result<(), String> {
    let claimed: std::collections::HashSet<_> = dag
        .blocks
        .iter()
        .filter_map(|block| block.members.as_ref())
        .flatten()
        .cloned()
        .collect();
    let mut inferred = std::collections::HashSet::new();
    for block in &mut dag.blocks {
        if block.members.is_some()
            || previous.is_some_and(|old| old.blocks.iter().any(|b| b.id == block.id))
        {
            continue;
        }
        let mut members = Vec::new();
        for node in &dag.nodes {
            if !claimed.contains(&node.id)
                && node.x >= block.x
                && node.x <= block.x + block.width
                && node.y >= block.y
                && node.y <= block.y + block.height
            {
                if !inferred.insert(node.id.clone()) {
                    return Err(
                        "Overlapping backgrounds must specify their members explicitly.".into(),
                    );
                }
                members.push(node.id.clone());
            }
        }
        if !members.is_empty() {
            block.members = Some(members);
        }
    }
    for node in &mut dag.nodes {
        if let Some(inner) = &mut node.dag {
            let old = previous
                .and_then(|dag| dag.nodes.iter().find(|n| n.id == node.id))
                .and_then(|n| n.dag.as_ref());
            group_new_backgrounds(inner, old)?;
        }
    }
    Ok(())
}

/// A partial edit: the current DAG as JSON, changed in place, then parsed and validated like a whole one.
/// A change that leaves the DAG invalid is refused and nothing moves.
fn edit(
    live: &LiveDag,
    version: Option<u64>,
    status_only: bool,
    change: impl FnOnce(&mut Value) -> Result<String, String>,
) -> Result<String, String> {
    let mut summary = String::new();
    live.edit_at(version, status_only, |current| {
        let mut document =
            serde_json::to_value(DocumentData::from(current)).map_err(|error| error.to_string())?;
        summary = change(&mut document)?;
        let data: DocumentData =
            serde_json::from_value(document).map_err(|error| error.to_string())?;
        Ok(Dag::from(data))
    })?;
    Ok(summary)
}

fn push(document: &mut Value, list: &str, item: Value) {
    if let Some(items) = document[list].as_array_mut() {
        items.push(item);
    }
}

fn keep(document: &mut Value, list: &str, wanted: impl Fn(&Value) -> bool) {
    if let Some(items) = document[list].as_array_mut() {
        items.retain(wanted);
    }
}

fn count(document: &Value, list: &str) -> usize {
    document[list].as_array().map_or(0, Vec::len)
}

/// One JSON-RPC message in, one out. `None` for notifications.
fn rpc(live: &WindowTools, req: &Value, modern: bool) -> Option<Value> {
    let id = req.get("id")?;
    let method = req["method"].as_str().unwrap_or("");
    let server_info = json!({ "name": "fluffy-dag", "version": env!("CARGO_PKG_VERSION") });
    let mut result = match method {
        "server/discover" if modern => json!({
            "supportedVersions": protocol::VERSIONS,
            "capabilities": { "tools": {} },
            "instructions": INSTRUCTIONS
        }),
        "initialize" if !modern => json!({
            "protocolVersion": protocol::legacy_version(req["params"]["protocolVersion"].as_str()),
            "capabilities": { "tools": {} },
            "instructions": INSTRUCTIONS,
            "serverInfo": server_info
        }),
        "ping" if !modern => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => match call(live, &req["params"]) {
            Ok(png) if req["params"]["name"] == "capture_view" => {
                json!({ "content": [{ "type": "image", "data": png, "mimeType": "image/png" }], "isError": false })
            }
            Ok(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
            Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
        },
        method => {
            return Some(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("method not found: {method}") } }),
            );
        }
    };
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": server_info });
        if matches!(method, "tools/list" | "server/discover") {
            result["ttlMs"] = json!(0);
            result["cacheScope"] = json!("private");
        }
    }
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

async fn mcp(
    State(live): State<Arc<WindowTools>>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if req["method"] == "tools/call"
        && matches!(
            req["params"]["name"].as_str(),
            Some("close_window" | "capture_view")
        )
    {
        return tauri::async_runtime::spawn_blocking(move || mcp_response(&live, headers, req))
            .await
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }
    mcp_response(&live, headers, req)
}

/// The addresses to listen on. Anything but this computer is refused: the server asks for no credentials.
pub fn loopback(address: &str) -> Result<Vec<SocketAddr>, String> {
    let found: Vec<_> = address
        .to_socket_addrs()
        .map_err(|error| format!("Invalid MCP address {address}: {error}"))?
        .collect();
    if found.is_empty() || found.iter().any(|found| !found.ip().is_loopback()) {
        return Err(format!(
            "The MCP address must be a loopback address: {address}"
        ));
    }
    Ok(found)
}

/// Whether the request was sent to this computer by name, not to a domain that was made to point here.
fn names_loopback(headers: &HeaderMap) -> bool {
    let host = headers.get("host").and_then(|host| host.to_str().ok());
    host.and_then(|host| host.parse::<Authority>().ok())
        .is_some_and(|authority| {
            let host = authority.host().trim_matches(['[', ']']);
            host.eq_ignore_ascii_case("localhost")
                || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        })
}

fn mcp_response(live: &WindowTools, headers: HeaderMap, req: Value) -> Response {
    // browsers always send Origin on cross-site POSTs and agents never do: keeps web pages from writing here
    if headers.contains_key("origin") || !names_loopback(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let modern = match protocol::is_modern(&headers, &req) {
        Ok(modern) => modern,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "jsonrpc": "2.0", "id": req["id"], "error": error
                })),
            )
                .into_response()
        }
    };
    match rpc(live, &req, modern) {
        Some(res) if modern && res["error"]["code"] == -32601 => {
            (StatusCode::NOT_FOUND, Json(res)).into_response()
        }
        Some(res) => Json(res).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

pub fn router(windows: Arc<DocumentWindows>, shell: impl WindowShell + 'static) -> Router {
    Router::new()
        .route("/mcp", post(mcp))
        .with_state(Arc::new(WindowTools {
            windows,
            shell: Box::new(shell),
        }))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::application::DagNotifier;

    #[derive(Default)]
    struct Count(Arc<AtomicUsize>);
    impl DagNotifier for Count {
        fn run_changed(&self, _: &crate::application::RunState) {}
        fn replaced(&self, _: &Dag, _: u64) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Stands in for the native windows: opening registers, closing removes, focusing is recorded.
    struct FakeShell {
        windows: Arc<DocumentWindows>,
        focused: Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl WindowShell for FakeShell {
        fn open(&self) -> Result<String, String> {
            Ok(self.windows.register(|_| Box::new(Count::default())))
        }
        fn close(&self, id: &str) -> Result<(), String> {
            self.windows.remove(id);
            Ok(())
        }
        fn close_one(&self, id: &str, _document: &str, _confirm: bool) -> Result<String, String> {
            self.close(id)?;
            Ok(json!({"window":id,"status":"closing"}).to_string())
        }
        fn fit(&self, id: &str) -> Result<(), String> {
            self.focused.lock().unwrap().push(format!("fit {id}"));
            Ok(())
        }
        fn capture(&self, id: &str) -> Result<String, String> {
            Ok(format!("png of {id}"))
        }
        fn focus(&self, id: &str) -> Result<(), String> {
            self.focused.lock().unwrap().push(id.to_owned());
            Ok(())
        }
        fn zoom_mode(&self, id: &str, mode: &str) -> Result<(), String> {
            self.focused.lock().unwrap().push(format!("{mode} {id}"));
            Ok(())
        }
    }

    fn server_with(
        focused: Arc<std::sync::Mutex<Vec<String>>>,
        changes: Arc<AtomicUsize>,
    ) -> WindowTools {
        let windows = Arc::new(DocumentWindows::default());
        windows.register(|_| Box::new(Count(changes)));
        let shell = FakeShell {
            windows: windows.clone(),
            focused,
        };
        WindowTools {
            windows,
            shell: Box::new(shell),
        }
    }

    fn server() -> WindowTools {
        server_with(Default::default(), Default::default())
    }

    #[test]
    fn renames_the_document_and_clears_an_empty_title() {
        let live = server();
        let result = tool(&live, "set_title", json!({"title":"  배포 계획  "}));
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(read(&live)["dag"]["title"], "배포 계획");
        tool(&live, "set_title", json!({"title":""}));
        assert!(read(&live)["dag"].get("title").is_none());
        let long = "가".repeat(161);
        assert_eq!(
            tool(&live, "set_title", json!({"title":long}))["isError"],
            true
        );
    }

    #[test]
    fn closes_every_window_and_focuses_only_known_ones() {
        let focused = Arc::new(std::sync::Mutex::new(Vec::new()));
        let live = server_with(focused.clone(), Default::default());
        tool(&live, "open_window", json!({}));
        let result = tool(&live, "focus_window", json!({"window":"w-2"}));
        assert_eq!(result["isError"], false, "{result}");
        let result = tool(&live, "focus_window", json!({"window":"w-9"}));
        assert_eq!(result["isError"], true, "{result}");
        assert_eq!(
            tool(&live, "fit_view", json!({"window":"w-1"}))["isError"],
            false
        );
        assert_eq!(
            tool(&live, "fit_view", json!({"window":"w-9"}))["isError"],
            true
        );
        let result = tool(
            &live,
            "set_zoom_mode",
            json!({"window":"w-1","mode":"fit_view"}),
        );
        assert_eq!(result["isError"], false, "{result}");
        let result = tool(
            &live,
            "set_zoom_mode",
            json!({"window":"w-1","mode":"zoomed"}),
        );
        assert_eq!(result["isError"], true, "{result}");
        assert_eq!(*focused.lock().unwrap(), ["w-2", "fit w-1", "fit_view w-1"]);
        let result = tool(&live, "close_all_windows", json!({}));
        assert_eq!(result["content"][0]["text"], r#"{"closing":["w-1","w-2"]}"#);
        assert!(live.windows.list().is_empty());
    }

    #[test]
    fn captures_a_known_window_as_image_content() {
        let live = server();
        assert!(tools()
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "capture_view"
                && tool["inputSchema"]["properties"]["documentId"].is_object()));
        let result = tool(&live, "capture_view", json!({"window":"w-1"}));
        assert_eq!(
            result["content"],
            json!([{"type":"image","data":"png of w-1","mimeType":"image/png"}])
        );
        assert_eq!(
            tool(&live, "capture_view", json!({"window":"w-9"}))["isError"],
            true
        );
    }

    fn rpc(live: &WindowTools, req: &Value) -> Option<Value> {
        super::rpc(live, req, false)
    }

    fn tool(live: &WindowTools, name: &str, arguments: Value) -> Value {
        let req = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
        rpc(live, &req).unwrap()["result"].clone()
    }

    fn read(live: &WindowTools) -> Value {
        let result = tool(live, "get_dag", json!({}));
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn node_links_can_be_created_replaced_and_cleared() {
        let live = server();
        let add = tool(
            &live,
            "add_node",
            json!({"id":"docs","title":"Docs","link":"http://example.org"}),
        );
        assert_eq!(add["isError"], false);
        let update = |fields: Value| tool(&live, "update_node", fields);
        let node = || read(&live)["dag"]["nodes"][0].clone();
        assert_eq!(node()["link"], "http://example.org");
        assert_eq!(
            update(json!({"id":"docs","link":"https://example.org/a?q=1#b"}))["isError"],
            false
        );
        assert_eq!(
            update(json!({"id":"docs","title":"Guide"}))["isError"],
            false
        );
        for invalid in [
            "file:///tmp/doc",
            "javascript:alert(1)",
            "//example.org",
            "https://",
            "http:///doc",
        ] {
            assert_eq!(update(json!({"id":"docs","link":invalid}))["isError"], true);
        }
        assert_eq!(node()["link"], "https://example.org/a?q=1#b");
        assert_eq!(update(json!({"id":"docs","link":null}))["isError"], false);
        assert!(node().get("link").is_none());
    }

    #[test]
    fn only_requests_addressed_to_this_computer_are_answered() {
        let live = server();
        let status = |host: Option<&str>, origin: Option<&str>| {
            let mut headers = HeaderMap::new();
            for (name, value) in [("host", host), ("origin", origin)] {
                if let Some(value) = value {
                    headers.insert(name, value.parse().unwrap());
                }
            }
            mcp_response(&live, headers, json!({"id": 1, "method": "tools/list"})).status()
        };
        for host in [
            "127.0.0.1:7438",
            "localhost:7438",
            "LOCALHOST",
            "[::1]:7438",
        ] {
            assert_eq!(status(Some(host), None), StatusCode::OK, "{host}");
        }
        for host in [
            "evil.example:7438",
            "127.0.0.1.evil.example",
            "192.168.0.2:7438",
            "",
        ] {
            assert_eq!(status(Some(host), None), StatusCode::FORBIDDEN, "{host}");
        }
        assert_eq!(status(None, None), StatusCode::FORBIDDEN);
        assert_eq!(
            status(Some("localhost:7438"), Some("http://localhost:7438")),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn the_server_listens_on_loopback_only() {
        for address in ["127.0.0.1:7439", "[::1]:7439", "localhost:7439"] {
            assert!(loopback(address).is_ok(), "{address}");
        }
        for address in ["0.0.0.0:7439", "[::]:7439", "192.168.0.2:7439", "7439"] {
            assert!(loopback(address).is_err(), "{address}");
        }
    }

    #[test]
    fn modern_http_requests_share_an_endpoint_with_legacy_clients() {
        tauri::async_runtime::block_on(async {
            let live = Arc::new(server());
            let send = |mut headers: HeaderMap, req| {
                headers.insert("host", "127.0.0.1:7438".parse().unwrap());
                let state = State(live.clone());
                async move {
                    let res = mcp(state, headers, Json(req)).await;
                    let status = res.status();
                    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
                        .await
                        .unwrap();
                    (status, serde_json::from_slice::<Value>(&bytes).unwrap())
                }
            };
            let modern = |method: &'static str| {
                let mut headers = HeaderMap::new();
                headers.insert("mcp-protocol-version", protocol::MODERN.parse().unwrap());
                headers.insert("mcp-method", method.parse().unwrap());
                let req = json!({ "jsonrpc":"2.0", "id":7, "method":method, "params":{"_meta":{
                    "io.modelcontextprotocol/protocolVersion":protocol::MODERN,
                    "io.modelcontextprotocol/clientCapabilities":{}
                }}});
                (headers, req)
            };

            for method in ["server/discover", "tools/list"] {
                let (headers, req) = modern(method);
                let (status, res) = send(headers, req).await;
                assert_eq!(status, StatusCode::OK);
                let result = &res["result"];
                assert_eq!(result["resultType"], "complete");
                assert_eq!(result["ttlMs"], 0);
                assert_eq!(result["cacheScope"], "private");
                assert_eq!(
                    result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
                    "fluffy-dag"
                );
                if method == "server/discover" {
                    assert_eq!(result["supportedVersions"], json!(protocol::VERSIONS));
                    assert_eq!(result["instructions"], INSTRUCTIONS);
                    assert_eq!(result["capabilities"]["tools"], json!({}));
                }
            }
            let (mut headers, mut req) = modern("tools/call");
            req["params"]["name"] = json!("get_dag");
            headers.insert("mcp-name", "=?base64?Z2V0X2RhZw==?=".parse().unwrap());
            let (status, res) = send(headers.clone(), req.clone()).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(res["result"]["resultType"], "complete");
            assert_eq!(res["result"]["isError"], false);
            assert!(res["result"].get("ttlMs").is_none());

            for (key, wrong) in [
                ("mcp-protocol-version", "2025-11-25"),
                ("mcp-method", "tools/list"),
                ("mcp-name", "set_dag"),
            ] {
                for value in [None, Some(wrong)] {
                    let mut bad = headers.clone();
                    bad.remove(key);
                    if let Some(value) = value {
                        bad.insert(key, value.parse().unwrap());
                    }
                    let (status, res) = send(bad, req.clone()).await;
                    assert_eq!(status, StatusCode::BAD_REQUEST);
                    assert_eq!(res["id"], 7);
                    assert_eq!(res["error"]["code"], -32020);
                }
            }
            for field in [
                "io.modelcontextprotocol/protocolVersion",
                "io.modelcontextprotocol/clientCapabilities",
            ] {
                let mut bad = req.clone();
                bad["params"]["_meta"]
                    .as_object_mut()
                    .unwrap()
                    .remove(field);
                let (status, res) = send(headers.clone(), bad).await;
                assert_eq!(status, StatusCode::BAD_REQUEST);
                assert_eq!(res["error"]["code"], -32602);
            }
            headers.insert("mcp-protocol-version", "2999-01-01".parse().unwrap());
            req["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2999-01-01");
            let (status, res) = send(headers, req).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(res["error"]["code"], -32022);
            assert_eq!(res["error"]["data"]["supported"], json!(protocol::VERSIONS));

            let (headers, req) = modern("unknown");
            let (status, res) = send(headers, req).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(res["error"]["code"], -32601);
            let mut headers = HeaderMap::new();
            headers.insert("mcp-protocol-version", "2025-11-25".parse().unwrap());
            let (status, res) = send(headers, json!({"id": 8, "method":"tools/list"})).await;
            assert_eq!(status, StatusCode::OK);
            assert!(res["result"].get("resultType").is_none());
            assert!(res["result"].get("cacheScope").is_none());
        });
    }

    #[test]
    fn uuid_edits_follow_the_file_and_require_the_version_read_from_it() {
        let server = server();
        let first = server.windows.get("w-1").unwrap();
        let mut a = Dag::empty();
        a.ensure_document_id();
        let id = a.document_id.clone().unwrap();
        first.sync(a.clone(), Default::default(), None, 0).unwrap();
        let prior_version = first.read(|s| s.version);
        let mut b = Dag::empty();
        b.ensure_document_id();
        first
            .switch_document(&id, b.clone(), Default::default(), None, 0)
            .unwrap();
        let read = || {
            call(
                &server,
                &json!({"name":"get_dag","arguments":{"documentId":id}}),
            )
        };
        assert!(read().is_err());
        let new_window = server.shell.open().unwrap();
        let second = server.windows.get(&new_window).unwrap();
        second.sync(a.clone(), Default::default(), None, 0).unwrap();
        let version = serde_json::from_str::<Value>(&read().unwrap()).unwrap()["version"]
            .as_u64()
            .unwrap();
        assert_ne!(version, prior_version);
        let add = json!({"name":"add_node","arguments":{"documentId":id,"expectedVersion":version,"id":"check","title":"검증"}});
        call(&server, &add).unwrap();
        let stale = json!({"name":"update_node","arguments":{"documentId":id,"expectedVersion":version,"id":"check","title":"변경"}});
        assert!(call(&server, &stale).is_err());
        assert_eq!(first.read(|s| s.dag.clone()), b);
        assert_eq!(second.read(|s| s.dag.nodes[0].title.clone()), "검증");
        let duplicate = server.shell.open().unwrap();
        server
            .windows
            .get(&duplicate)
            .unwrap()
            .sync(a, Default::default(), None, 0)
            .unwrap();
        assert!(read().is_err());
        assert!(call(
            &server,
            &json!({"name":"get_dag","arguments":{"documentId":id,"window":new_window}}),
        )
        .is_ok());
        assert!(call(
            &server,
            &json!({"name":"get_dag","arguments":{"documentId":id,"window":"w-1"}}),
        )
        .is_err());
    }

    #[test]
    fn closed_window_ids_never_fall_back_to_another_document() {
        let server = server();
        let second = server.shell.open().unwrap();
        let first = server.windows.get("w-1").unwrap();
        first
            .sync(
                Dag::empty(),
                Default::default(),
                Some("/plans/alpha.dag.yaml".into()),
                0,
            )
            .unwrap();
        let list: Value =
            serde_json::from_str(&call(&server, &json!({"name":"list_windows"})).unwrap()).unwrap();
        assert_eq!(list[0]["path"], "/plans/alpha.dag.yaml");
        for name in [
            "get_dag",
            "set_dag",
            "add_node",
            "connect",
            "update_node",
            "remove",
            "get_instructions",
        ] {
            let ambiguous = tool(&server, name, json!({}));
            assert_eq!(ambiguous["isError"], true);
            let message = ambiguous["content"][0]["text"].as_str().unwrap();
            assert!(message.contains("w-1") && message.contains(&second));
        }
        server.windows.remove("w-1");
        for id in [json!("w-1"), json!(4), Value::Null] {
            assert_eq!(
                tool(&server, "get_dag", json!({"window": id}))["isError"],
                true
            );
        }
        assert_eq!(tool(&server, "get_dag", json!({}))["isError"], false);
    }

    #[test]
    fn run_annotations_lock_one_window_and_never_enter_the_document() {
        struct Silent;
        impl DagNotifier for Silent {
            fn replaced(&self, _: &Dag, _: u64) {}
            fn run_changed(&self, _: &crate::application::RunState) {}
        }
        let windows = Arc::new(DocumentWindows::default());
        let id = windows.register(|_| Box::new(Silent));
        let other = windows.register(|_| Box::new(Silent));
        let server = WindowTools {
            windows: windows.clone(),
            shell: Box::new(FakeShell {
                windows: windows.clone(),
                focused: Default::default(),
            }),
        };
        let invoke = |name, mut args: Value| {
            args["window"] = json!(&id);
            tool(&server, name, args)
        };
        let read = || {
            let reply = invoke("get_dag", json!({}));
            serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()
        };
        let graph = json!({
            "nodes":[{"id":"T-1","title":"Build","x":0,"y":0},{"id":"ok","title":"Passed?","kind":"condition","x":240,"y":0},
                     {"id":"end","title":"Ship","x":480,"y":0}],
            "edges":[{"source":"T-1","target":"ok"},{"source":"ok","target":"end","branch":"then"},
                     {"source":"ok","target":"T-1","branch":"else","back":true,"maxLoops":3}]
        });
        assert_eq!(invoke("set_dag", graph.clone())["isError"], false);
        assert_eq!(
            invoke("report_run", json!({"node":"T-1","reason":"build failed"}))["isError"],
            true
        );
        let before = read()["dag"].clone();
        assert_eq!(
            invoke("set_run_mode", json!({"active":true}))["isError"],
            false
        );
        assert_eq!(
            invoke("report_run", json!({"node":"T-1","reason":"build failed"}))["isError"],
            false
        );
        assert_eq!(
            invoke(
                "report_run",
                json!({"node":"ok","branch":"else","iteration":2})
            )["isError"],
            false
        );
        for invalid in [
            json!({"node":"missing","reason":"failure"}),
            json!({"node":"T-1","branch":"then"}),
            json!({"node":"ok","branch":"then","iteration":1}),
            json!({"node":"ok","branch":"else","iteration":0}),
            json!({"node":"ok","branch":"else","iteration":4}),
            json!({"node":"ok","reason":" "}),
            json!({"node":"ok","iteration":1}),
        ] {
            assert_eq!(invoke("report_run", invalid)["isError"], true);
        }
        for (name, args) in [
            ("set_dag", graph),
            ("add_node", json!({"title":"New"})),
            (
                "update_node",
                json!({"id":"T-1","title":"Renamed","status":"doing"}),
            ),
            ("connect", json!({"source":"T-1","target":"end"})),
            (
                "update_edge",
                json!({"source":"ok","target":"T-1","sourceSide":"top"}),
            ),
            ("remove", json!({"node":"end"})),
        ] {
            assert_eq!(invoke(name, args)["isError"], true);
        }
        invoke("set_run_mode", json!({"active":true}));
        let shown = read();
        assert_eq!(shown["dag"], before);
        assert_eq!(
            shown["runState"],
            json!({"active":true,"failures":{"T-1":"build failed"},"branches":{"ok":{"branch":"else","iteration":2}}})
        );
        assert_eq!(
            tool(
                &server,
                "set_dag",
                json!({"window":other,"nodes":[],"edges":[]})
            )["isError"],
            false
        );
        assert_eq!(
            invoke("update_node", json!({"id":"T-1","status":"doing"}))["isError"],
            false
        );
        assert_eq!(read()["dag"]["nodes"][0]["status"], "doing");

        let window = windows.get(&id).unwrap();
        let (mut view, rev) = window.read(|state| (state.dag.clone(), state.revision));
        view.serial = Some(1); // the webview remembers the T-1 it just received
        view.nodes[0].status = crate::domain::Status::Done;
        window
            .sync(view.clone(), Default::default(), None, rev)
            .unwrap();
        assert_eq!(read()["dag"]["nodes"][0]["status"], "done");
        view.nodes[0].title = "stale edit".into();
        assert!(window.sync(view, Default::default(), None, rev).is_err());
        assert_eq!(read()["dag"]["nodes"][0]["title"], "Build");

        invoke("report_run", json!({"node":"T-1"}));
        assert_eq!(read()["runState"]["failures"], json!({}));
        invoke("set_run_mode", json!({"active":false}));
        assert_eq!(
            read()["runState"],
            json!({"active":false,"failures":{},"branches":{}})
        );
        assert_eq!(invoke("remove", json!({"node":"end"}))["isError"], false);
    }

    #[test]
    fn close_one_window_checks_its_identity_and_keeps_the_other_open() {
        let live = server();
        tool(&live, "open_window", json!({}));
        tool(
            &live,
            "set_dag",
            json!({"window":"w-1","nodes":[],"edges":[]}),
        );
        let id = live
            .windows
            .get("w-1")
            .unwrap()
            .read(|s| s.dag.document_id.clone().unwrap());
        for args in [
            json!({}),
            json!({"window":"w-1","documentId":"wrong"}),
            json!({"window":"w-1","confirm":"yes"}),
        ] {
            assert_eq!(tool(&live, "close_window", args)["isError"], true);
        }
        assert_eq!(
            tool(
                &live,
                "close_window",
                json!({"window":"w-1","documentId":id})
            )["isError"],
            false
        );
        assert!(live.windows.get("w-1").is_err() && live.windows.get("w-2").is_ok());
    }

    #[test]
    fn edit_one_route_by_document_and_version() {
        let live = server();
        let graph = json!({"nodes":[{"id":"a","x":0,"y":0,"title":"A"},{"id":"b","kind":"condition","x":240,"y":0,"title":"B"}],
            "edges":[{"source":"a","target":"b"},{"source":"b","target":"a","branch":"else","back":true,"maxLoops":3}]});
        assert_eq!(tool(&live, "set_dag", graph.clone())["isError"], false);
        let before = read(&live);
        let id = &before["dag"]["documentId"];
        let version = &before["version"];
        let mut patch = json!({"documentId":id,"expectedVersion":version,"source":"b","target":"a",
            "shape":"step","sourceSide":"top","targetSide":"right","bend":{"x":10.5,"y":-80}});
        assert_eq!(tool(&live, "update_edge", patch.clone())["isError"], false);
        assert_eq!(tool(&live, "update_edge", patch.clone())["isError"], true);
        let after = read(&live);
        assert_eq!(after["dag"]["nodes"], before["dag"]["nodes"]);
        assert_eq!(after["dag"]["edges"][0], before["dag"]["edges"][0]);
        assert_eq!(
            after["dag"]["edges"][1],
            json!({"source":"b","target":"a","branch":"else","back":true,
            "maxLoops":3,"shape":"step","sourceSide":"top","targetSide":"right","bend":{"x":10.5,"y":-80.0}})
        );
        patch["expectedVersion"] = after["version"].clone();
        for (field, value) in [
            ("targetSide", json!("middle")),
            ("bend", json!({"x":1})),
            ("branch", json!("then")),
            ("target", json!("missing")),
        ] {
            let mut invalid = patch.clone();
            invalid[field] = value;
            assert_eq!(tool(&live, "update_edge", invalid)["isError"], true);
        }
        assert_eq!(read(&live), after);
        let mut reset = json!({"documentId":id,"source":"b","target":"a","sourceSide":null,"bend":null,"shape":"curve"});
        assert_eq!(tool(&live, "update_edge", reset.clone())["isError"], true);
        reset["expectedVersion"] = after["version"].clone();
        assert_eq!(tool(&live, "update_edge", reset)["isError"], false);
        assert_eq!(
            read(&live)["dag"]["edges"][1],
            json!({"source":"b","target":"a","branch":"else","back":true,"maxLoops":3,"targetSide":"right"})
        );
    }

    #[test]
    fn logical_groups_round_trip_and_track_partial_removal() {
        let server = server();
        let nodes = json!([
            {"id":"a","title":"A","x":0,"y":0}, {"id":"b","title":"B","x":500,"y":0},
            {"id":"c","title":"C","x":600,"y":0}
        ]);
        let block = |id, x| json!({"id":id,"x":x,"y":0,"width":200,"height":160,"color":"#778899"});
        let mut explicit = block("selected", 500);
        explicit["members"] = json!(["b"]);
        let plan = json!({"nodes":nodes,"edges":[],"blocks":[block("inferred", 0), explicit]});
        assert_eq!(tool(&server, "set_dag", plan.clone())["isError"], false);
        let read = || {
            serde_json::from_str::<Value>(
                tool(&server, "get_dag", json!({}))["content"][0]["text"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap()["dag"]
                .clone()
        };
        let saved = read();
        assert_eq!(saved["blocks"][0]["members"], json!(["a"]));
        assert_eq!(saved["blocks"][1]["members"], json!(["b"]));
        assert_eq!(
            tool(
                &server,
                "set_dag",
                json!({"nodes":saved["nodes"], "edges":saved["edges"], "blocks":saved["blocks"]})
            )["isError"],
            false
        );
        let mut invalid = plan;
        invalid["blocks"][1]["members"] = json!(["missing"]);
        assert_eq!(tool(&server, "set_dag", invalid)["isError"], true);
        assert_eq!(read(), saved);
        assert_eq!(
            tool(&server, "remove", json!({"node":"b"}))["isError"],
            false
        );
        assert_eq!(read()["blocks"][1]["members"], json!([]));
    }

    #[test]
    fn mcp_flow() {
        let changes = Arc::new(AtomicUsize::new(0));
        let live = server_with(Default::default(), changes.clone());
        let init = rpc(&live, &json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } })).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        // a revision this server does not speak is answered with the newest it does, not echoed back
        for requested in [json!("2026-07-28"), json!("1999-01-01"), Value::Null] {
            let params = json!({ "protocolVersion": requested });
            let reply = rpc(
                &live,
                &json!({ "id": 0, "method": "initialize", "params": params }),
            )
            .unwrap();
            assert_eq!(reply["result"]["protocolVersion"], "2025-11-25");
        }
        assert!(rpc(&live, &json!({ "method": "notifications/initialized" })).is_none());
        assert_eq!(
            rpc(&live, &json!({ "id": 1, "method": "tools/list" })).unwrap()["result"]["tools"]
                .as_array()
                .unwrap()
                .len(),
            19
        );
        // the guide comes with the server: a pointer on connecting, the full text from a tool, without the skill's front matter
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("get_instructions"));
        let guide = tool(&live, "get_instructions", json!({}));
        let text = guide["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("# fluffy-dag")
                && text.contains("add_node")
                && !text.contains("description:")
        );
        assert_eq!(
            rpc(&live, &json!({ "id": 2, "method": "nope" })).unwrap()["error"]["code"],
            -32601
        );
        assert_eq!(
            read(&live),
            json!({ "version":0,"dag": { "version": 2, "nodes": [], "edges": [] }, "prompt": "", "runState":{"active":false,"branches":{},"failures":{}} })
        );

        let loop_dag = json!({
            "nodes": [
                { "id": "do", "title": "구현", "prompt": "구현한다", "x": 0, "y": 0 },
                { "id": "ok", "kind": "condition", "title": "통과?", "x": 240, "y": 0 }
            ],
            "edges": [
                { "source": "do", "target": "ok", "shape": "step" },
                { "source": "ok", "target": "do", "branch": "else", "back": true }
            ]
        });
        assert_eq!(tool(&live, "set_dag", loop_dag.clone())["isError"], false);
        assert_eq!(changes.load(Ordering::SeqCst), 1);
        let shown = read(&live);
        assert_eq!(
            (
                shown["dag"]["nodes"][1]["kind"].as_str(),
                shown["dag"]["edges"][1]["back"].as_bool()
            ),
            (Some("condition"), Some(true))
        );
        // a curved line stays out of the output, any other shape is kept
        assert_eq!(
            (
                &shown["dag"]["edges"][0]["shape"],
                shown["dag"]["edges"][1].get("shape")
            ),
            (&json!("step"), None)
        );

        // the webview syncs the user's edit and the composed prompt back; agents then read both
        let mut edited: DocumentData = serde_json::from_value(shown["dag"].clone()).unwrap();
        edited = DocumentData::from(&{
            let mut dag = Dag::from(edited);
            dag.nodes[0].title = "사용자가 고친 제목".into();
            dag
        });
        let prompts = [
            ("markdown", "## 1. 사용자가 고친 제목"),
            ("xml", "<task id=1/>"),
        ]
        .map(|(format, text)| (format.to_owned(), text.to_owned()));
        live.windows
            .get("w-1")
            .unwrap()
            .sync(Dag::from(edited), prompts.into(), None, 1)
            .unwrap();
        // the prompt comes back in the notation asked for; one the webview did not send is empty, an unknown one an error
        let asked = |format: &str| tool(&live, "get_dag", json!({ "format": format }));
        let text = |result: Value| result["content"][0]["text"].as_str().unwrap().to_owned();
        assert!(text(asked("xml")).contains("<task id=1/>"));
        assert_eq!(
            serde_json::from_str::<Value>(&text(asked("checklist"))).unwrap()["prompt"],
            ""
        );
        assert_eq!(asked("yaml")["isError"], true);
        let shown = read(&live);
        assert_eq!(
            (
                shown["dag"]["nodes"][0]["title"].as_str(),
                shown["prompt"].as_str()
            ),
            (Some("사용자가 고친 제목"), Some("## 1. 사용자가 고친 제목"))
        );

        // rejected input changes nothing and notifies nobody
        let cyclic = json!({
            "nodes": [{ "id": "a", "title": "A", "x": 0, "y": 0 }, { "id": "b", "title": "B", "x": 0, "y": 0 }],
            "edges": [{ "source": "a", "target": "b" }, { "source": "b", "target": "a" }]
        });
        assert_eq!(tool(&live, "set_dag", cyclic)["isError"], true);
        assert_eq!(
            tool(&live, "set_dag", json!({ "nodes": "nope" }))["isError"],
            true
        );
        assert_eq!(tool(&live, "nope", json!({}))["isError"], true);
        assert_eq!(changes.load(Ordering::SeqCst), 1);
        assert_eq!(
            read(&live)["dag"]["nodes"][0]["title"],
            "사용자가 고친 제목"
        );

        // partial edits leave the rest of the DAG, its positions and its line shapes, exactly as they were
        let before = read(&live)["dag"].clone();
        let added = tool(
            &live,
            "add_node",
            json!({ "title": "검증", "after": "ok", "branch": "then" }),
        );
        assert_eq!(added["content"][0]["text"], "ok: added node \"T-1\"");
        assert_eq!(
            tool(
                &live,
                "update_node",
                json!({ "id": "T-1", "prompt": "테스트를 돌린다" })
            )["isError"],
            false
        );
        let after = read(&live)["dag"].clone();
        assert_eq!(
            after["nodes"].as_array().unwrap()[..2],
            before["nodes"].as_array().unwrap()[..]
        );
        assert_eq!(
            after["edges"].as_array().unwrap()[..2],
            before["edges"].as_array().unwrap()[..]
        );
        assert_eq!(
            after["nodes"][2],
            json!({ "id": "T-1", "kind": "task", "title": "검증", "prompt": "테스트를 돌린다", "x": 480.0, "y": 0.0 })
        );
        assert_eq!(
            after["edges"][2],
            json!({ "source": "ok", "target": "T-1", "branch": "then" })
        );
        // a change that would break the DAG is refused whole
        assert_eq!(
            tool(&live, "connect", json!({ "source": "T-1", "target": "do" }))["isError"],
            true
        );
        assert_eq!(
            tool(&live, "update_node", json!({ "id": "nope", "title": "x" }))["isError"],
            true
        );
        assert_eq!(
            tool(&live, "remove", json!({ "node": "nope" }))["isError"],
            true
        );
        assert_eq!(read(&live)["dag"], after);
        assert_eq!(
            tool(&live, "remove", json!({ "node": "T-1" }))["content"][0]["text"],
            "ok: removed 1 nodes and 1 lines"
        );
        // the node is gone, but its number is remembered: the next one made will be T-2
        let end = read(&live)["dag"].clone();
        assert_eq!(
            (&end["nodes"], &end["edges"], &end["serial"]),
            (&before["nodes"], &before["edges"], &json!(1))
        );
        assert_eq!(
            tool(&live, "add_node", json!({ "title": "다음" }))["content"][0]["text"],
            "ok: added node \"T-2\""
        );
    }
}
