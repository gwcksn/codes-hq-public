// Codes HQ's OpenCode plugin (E6, D38). The office writes this folder at
// every start and passes it with OPENCODE_CONFIG_CONTENT, so the user's own
// OpenCode config is never edited.
//
// It turns OpenCode's events into the same JSON Claude Code gives its hooks
// and pipes each one to `codes-hq-hook`, which applies the state rules. It
// never prints, never throws and does nothing outside Codes HQ.
//
// OpenCode 2.x calls `setup(ctx)` (the v2 plugin shape) and runs it in the
// terminal's own process because the agent starts with `--standalone`, so
// CODES_HQ_AGENT here is this agent's.

import { spawn } from "node:child_process";

const AGENT = process.env.CODES_HQ_AGENT;
// Commands the agent runs inherit CODES_HQ_AGENT and this plugin. So an
// `opencode run` it starts, or the background service that starts, would
// report its own turns as this agent's. OpenCode marks the commands and the
// shells it opens with these; the agent itself has neither.
const NESTED = Boolean(process.env.OPENCODE_SESSION_ID || process.env.OPENCODE_TERMINAL);
// This build's `codes-hq-hook`, filled in when the office writes the file.
const HOOK = "@HOOK@";

// Sends one event to the hook and resolves with what it printed. The time
// is stamped here, so events that race each other still apply in order.
function send(event) {
  return new Promise((resolve) => {
    let out = "";
    try {
      const child = spawn(HOOK, [], { stdio: ["pipe", "pipe", "ignore"] });
      child.on("error", () => resolve(""));
      child.stdout.on("data", (d) => { out += d; });
      child.on("close", () => resolve(out));
      child.stdin.on("error", () => {});
      child.stdin.end(JSON.stringify({ ...event, codes_hq_ms: Date.now() }));
    } catch {
      resolve("");
    }
  });
}

// OpenCode's permission actions as the Claude tools the office knows.
function asTool(action, resources) {
  const first = resources[0] ?? "";
  switch (action) {
    case "shell":
    case "bash":
      return ["Bash", { command: resources.join(" ") }];
    case "edit":
      return ["Edit", { file_path: first }];
    case "write":
      return ["Write", { file_path: first }];
    case "webfetch":
      return ["WebFetch", { url: first }];
    case "websearch":
      return ["WebSearch", { query: first }];
    default:
      return [action || "a tool", { resources }];
  }
}

function errorText(data) {
  const e = data?.error;
  return (typeof e === "string" ? e : e?.message) ?? data?.message ?? "OpenCode stopped with an error";
}

async function setup(ctx) {
  const noop = async () => {};
  if (!AGENT || NESTED || HOOK.startsWith("@") || typeof ctx?.event?.subscribe !== "function") return noop;
  const controller = new AbortController();

  // Only top-level sessions count: a child session is a subagent at work
  // (like Claude's `agent_id`). A failed lookup counts as top-level.
  const roots = new Map();
  const isRoot = async (sessionID) => {
    if (!sessionID) return true;
    if (!roots.has(sessionID)) {
      roots.set(sessionID, (async () => {
        try {
          const s = await ctx.session.get({ sessionID });
          return !(s?.parentID ?? s?.data?.parentID);
        } catch {
          return true;
        }
      })());
    }
    return roots.get(sessionID);
  };

  const permission = async (data) => {
    const [tool_name, tool_input] = asTool(data.action, data.resources ?? []);
    const out = await send({ hook_event_name: "PermissionRequest", session_id: data.sessionID, tool_name, tool_input });
    // The office answered (E3, D37). An answer typed in the terminal comes
    // first as `permission.replied`, and then the hook prints nothing.
    let behavior;
    try {
      behavior = JSON.parse(out)?.hookSpecificOutput?.decision?.behavior;
    } catch {
      return;
    }
    if (behavior !== "allow" && behavior !== "deny") return;
    try {
      await ctx.permission.reply({ sessionID: data.sessionID, requestID: data.id, decision: behavior === "allow" ? "once" : "reject" });
    } catch {
      // Already answered in the terminal.
    }
  };

  const handle = async (type, data) => {
    const session_id = data?.sessionID;
    switch (type) {
      case "session.execution.started":
        if (await isRoot(session_id)) send({ hook_event_name: "UserPromptSubmit", session_id, prompt: "" });
        break;
      case "session.execution.succeeded":
        if (await isRoot(session_id)) send({ hook_event_name: "Stop", session_id });
        break;
      case "session.execution.failed":
        if (await isRoot(session_id)) send({ hook_event_name: "StopFailure", session_id, error: errorText(data) });
        break;
      case "session.execution.interrupted":
        if (await isRoot(session_id)) send({ hook_event_name: "Notification", session_id, notification_type: "idle_prompt" });
        break;
      case "permission.asked":
        // A subagent's question still needs you.
        permission(data);
        break;
      case "question.asked":
        send({
          hook_event_name: "Notification",
          session_id,
          notification_type: "elicitation_dialog",
          message: data?.questions?.[0]?.question ?? "OpenCode has a question",
        });
        break;
      case "permission.replied":
      case "question.replied":
      case "question.rejected":
        send({ hook_event_name: "PostToolUse", session_id });
        break;
    }
  };

  let prompt;
  try {
    prompt = await ctx.session.hook("prompt", async (p) => {
      if (await isRoot(p?.sessionID)) {
        send({ hook_event_name: "UserPromptSubmit", session_id: p?.sessionID, prompt: p?.prompt?.text ?? "" });
      }
    });
  } catch {
    // Older OpenCode: execution.started still says it's working.
  }

  send({ hook_event_name: "SessionStart" });
  (async () => {
    for await (const e of ctx.event.subscribe({ signal: controller.signal })) {
      if (controller.signal.aborted) break;
      handle(e?.type, e?.data).catch(() => {});
    }
  })().catch(() => {});

  return async () => {
    controller.abort();
    try {
      await prompt?.dispose?.();
    } catch {
      // Nothing to clean up.
    }
  };
}

export default { id: "codes-hq", setup };
