![squire](assets/hero.jpg)

squire gives a Claude Code session one tool, `launch_agent`, that starts each subagent with only what its job needs and records what each one cost.

A session calls `launch_agent` with a `description`, a `prompt` and a `subagent_type`. squire starts the agent as a separate `claude` run. For an agent that only reads, the call waits and returns the agent's final report. For an agent that changes files, the call returns as soon as the agent is at work, and `squire report` returns its report when it ends. Calls sent in the same turn run at the same time. A call that also names an earlier agent with `continue_agent` sends that agent another message.

## What it launches

Six kinds, named by the job. Any other `subagent_type` is refused by name.

| Kind | What it does | Tools | Instructions |
|---|---|---|---|
| `explorer` | searches and reads code to answer questions and map where things are | Bash, Read, Grep, Glob | the Explore agent built into `claude` |
| `challenger` | argues against a plan or a conclusion, checking each of its claims against the code | Bash, Read, Grep, Glob | the Explore agent built into `claude` |
| `reviewer` | reviews a code change for faults from the task handed to it | Bash, Read | its own, held in squire |
| `simplifier` | reviews a change for code that could be simpler, reused, more efficient or at a better altitude | Bash, Read, Grep, Glob | the Explore agent built into `claude` |
| `builder` | carries out a build step: writes code, runs builds and commits | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run |
| `spiker` | builds something throwaway to answer one question, runs it and reports what it found | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run |

`explorer`, `challenger` and `simplifier` are the same agent under three names; `builder` and `spiker` are the same agent under two. Instructions of their own for each are added only once measured against the agent they replace.

Every agent:

- starts with no settings and no MCP servers
- runs on Opus 5.5 at high effort
- runs in the folder the session runs in

squire adds one instruction to the prompt an agent starts with: make every independent tool call in the same turn, all the searches together and then all the reads together.

An agent that only reads starts with no memory and is stopped if it is still running after an hour. Its launch returns its report.

A `builder` or `spiker` differs in five ways:

- It holds the memory index of the folder it runs in, which `claude` loads by itself.
- It runs the `PreToolUse` and `PostToolUse` hooks of `~/.claude/settings.json` and of the folder's `.claude/settings.json` and `.claude/settings.local.json`. A settings file that cannot be read as JSON refuses the launch.
- It is never stopped by squire.
- Its launch returns as soon as it is at work, with the agent's id and the command that returns its report: `squire report AGENT_ID`. That command waits until the agent ends and prints the report, so a session runs it in the background and is told when the agent ends.
- It can be sent more messages. A later call with the agent's id as `continue_agent`, the same `subagent_type` and a `prompt` sends the same agent that prompt, with everything it read and did still in view. One agent works on one message at a time: a second message sent before the first has ended is refused.

A `builder` or `spiker` has no MCP tools, no skills, no web tools and no agents of its own. A job that needs one of those stays with the session.

The measurements behind each kind are in reeve's README: the seventh to ninth tests for the Explore reader behind `explorer`, `challenger` and `simplifier`, the tenth for `reviewer`, the eleventh for the coder behind `builder` and `spiker`.

`launch_agent` is marked read-only for the session, because `claude` runs an MCP tool's calls at the same time only when the tool carries that mark. A `builder` or `spiker` changes files all the same, so the plugin's hook refuses to launch one while the session is in plan mode.

## Build

```
make lint
make build    # target/release/squire
```

squire uses reeve as a library, taken from reeve's repository at the commit `cli/Cargo.toml` names.

## Use

```
squire tools [--runs FOLDER]
squire report AGENT_ID [--runs FOLDER]
squire hook --launch-agent-is TOOL_NAME
```

`squire tools` serves `launch_agent` over MCP on standard input and output.

`squire report` waits until the agent with that id ends, then prints its report. It fails when the agent reported an error or squire stopped waiting on it.

`squire hook` answers a session's `PreToolUse` hook, reading the tool call on standard input. It refuses two calls and says why:

- a call of the built-in Agent tool for an `Explore` or `general-purpose` agent, or one with no kind named, or one naming a kind of squire's, unless the call asks for a worktree of its own, which squire does not make
- a `launch_agent` call for a `builder` or `spiker` while the session is in plan mode

### As a plugin

```
make plugin
claude plugin marketplace add /path/to/this/repo
claude plugin install squire@squire
```

`make plugin` builds squire and puts the program in `plugin/bin`. The install copies the `plugin` folder, program included, so after a rebuild run `claude plugin update squire@squire`. A session started after the install reaches the tool as `mcp__plugin_squire_squire__launch_agent`.

The plugin adds the tool and the hook. A session with the built-in Agent tool reaches for that one first when asked for an agent; the hook refuses the call and names `launch_agent`, and the session then uses it. Disabling the plugin takes both away.

The session runs `squire report` with its Bash tool, so the first time it asks for permission like any other command.

### Without the plugin

A session reaches the tool as `mcp__squire__launch_agent` once its MCP configuration names the program:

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
| `tool-hooks.json` | the hooks a `builder` or `spiker` ran with |
| `at-work.lock` | nothing; squire holds a lock on it while the agent works, which is what `squire report` waits on |

Each later message to an agent leaves the same files in a folder of its own inside the agent's folder: `message-2`, `message-3` and so on.

The cost comes from reeve: squire has reeve read the run's transcript into reeve's store at `~/.reeve/reeve.sqlite` and asks it for the session's cost. When the cost cannot be read, `cost.json` says why.
