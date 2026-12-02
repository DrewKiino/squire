# squire

squire gives a Claude Code session one tool, `launch_agent`, that starts each subagent with only what its job needs and records what each one cost.

A session calls `launch_agent` with a `description`, a `prompt` and a `subagent_type`. squire starts the agent as a separate `claude` run, waits for it, and returns its final report as the tool's result. Calls sent in the same turn run at the same time. A call that also names an earlier agent with `continue_agent` sends that agent another message.

## What it launches

Three kinds so far. Any other `subagent_type` is refused by name. A kind is added once it has been measured against the agent it replaces.

| Kind | What it does | Tools | Instructions |
|---|---|---|---|
| `Explore` | searches and reads code | Bash, Read, Grep, Glob | the Explore agent built into `claude` |
| `reviewer` | reviews or challenges a code change from the task handed to it | Bash, Read | its own, held in squire |
| `general-purpose` | does a job that changes files, such as writing code and running builds | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run |

Every agent:

- starts with no settings and no MCP servers
- runs on Opus 5.5 at high effort
- runs in the folder the session runs in

squire adds one instruction to the prompt an agent starts with: make every independent tool call in the same turn, all the searches together and then all the reads together.

An `Explore` or `reviewer` agent starts with no memory and is stopped if it is still running after an hour.

A `general-purpose` agent differs in four ways:

- It holds the memory index of the folder it runs in, which `claude` loads by itself.
- It runs the `PreToolUse` and `PostToolUse` hooks of `~/.claude/settings.json` and of the folder's `.claude/settings.json` and `.claude/settings.local.json`. A settings file that cannot be read as JSON refuses the launch.
- It is never stopped by squire.
- It can be sent more messages. Its launch returns the agent's id after the report. A later call with that id as `continue_agent`, the same `subagent_type` and a `prompt` sends the same agent that prompt, with everything it read and did still in view. One agent works on one message at a time: a second message sent before the first returns is refused.

A `general-purpose` agent has no MCP tools, no skills, no web tools and no agents of its own. A job that needs one of those stays with the session.

The measurements behind each kind are in reeve's README: the seventh to ninth tests for `Explore`, the tenth for `reviewer`, the eleventh for `general-purpose` given one brief.

`launch_agent` is marked read-only for the session, because `claude` runs an MCP tool's calls at the same time only when the tool carries that mark. A `general-purpose` agent changes files all the same.

## Build

```
make lint
make build    # target/release/squire
```

squire uses reeve as a library, taken from reeve's repository at the commit `cli/Cargo.toml` names.

## Use

```
squire tools [--runs FOLDER]
```

serves `launch_agent` over MCP on standard input and output. A session reaches it as `mcp__squire__launch_agent` once its MCP configuration names the program:

```json
{"mcpServers": {"squire": {"command": "/path/to/squire", "args": ["tools"]}}}
```

## What a run leaves

Each launch gets a folder under `~/.squire/runs`, or under `--runs`, named by the agent's session id.

| File | Holds |
|---|---|
| `asked.json` | the call's inputs and the folder it was launched from |
| `result.json` | what `claude` printed: the report and the harness's own figures |
| `cost.json` | the seconds the run took and the agent's cost so far at list prices |
| `stderr.txt` | what `claude` wrote to standard error |
| `no-mcp-servers.json` | the empty MCP configuration the agent started with |
| `own-instructions.json` | the kind's instructions, for a kind not built into `claude` |
| `tool-hooks.json` | the hooks a `general-purpose` agent ran with |

Each later message to an agent leaves the same files in a folder of its own inside the agent's folder: `message-2`, `message-3` and so on.

The cost comes from reeve: squire has reeve read the run's transcript into reeve's store at `~/.reeve/reeve.sqlite` and asks it for the session's cost. When the cost cannot be read, `cost.json` says why.
