# How squire works

## What it launches

Two tools, six kinds named by the job. `launch_reader` launches the four kinds that only read, and `launch_writer` the two that change files. A kind asked of the other tool, or any other `subagent_type`, is refused by name.

| Kind | What it does | Tools | Instructions |
|---|---|---|---|
| `explorer` | searches and reads code to answer questions and map where things are | Bash, Read, Grep, Glob | the Explore agent built into `claude` |
| `challenger` | argues against a plan or a conclusion, checking each of its claims against the code | Bash, Read, Grep, Glob | its own, held in squire |
| `reviewer` | reviews a code change for faults from the task handed to it | Bash, Read | its own, held in squire |
| `simplifier` | reviews a change for code that could be simpler, reused, more efficient or at a better altitude | Bash, Read, Grep, Glob | the Explore agent built into `claude` |
| `builder` | carries out a build step: writes code, runs builds and commits | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run |
| `spiker` | builds something throwaway to answer one question, runs it and reports what it found | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run |

`explorer` and `simplifier` are the same agent under two names, and so are `builder` and `spiker`. Instructions of their own for each are added only once measured against the agent they replace.

Every agent:

- starts with no MCP servers and none of the session's settings, except the model and effort they choose and the permission rules that take away
- runs on the model and effort your Claude Code settings choose: `model`, `effortLevel` and `modelSettings` from `~/.claude/settings.json`, then the folder's `.claude/settings.json` and `.claude/settings.local.json`, the narrower file winning
- keeps every `permissions.deny` and `permissions.ask` rule of those three files. With nobody to ask, an `ask` rule refuses the call. `permissions.allow` rules are not carried over
- runs in the folder the session runs in
- is stopped after `time_limit_minutes`, 60 for `launch_reader` and 240 for `launch_writer` when the call leaves it out, and when the session that launched it ends. Stopping it stops every process it started

A settings file that cannot be read as JSON refuses the launch.

squire adds one instruction to the prompt an agent starts with: make every independent tool call in the same turn, all the searches together and then all the reads together.

Every launch returns as soon as the agent is at work, with the agent's id and the command that returns its report: `squire report AGENT_ID`. That command waits until the agent ends and prints the report, so a session runs it in the background and is told when the agent ends.

An agent launched with `launch_reader` starts with no memory, writes no file, and its reply is its report. Its Bash runs only the commands `claude` itself counts as changing nothing, such as `git show`, `git grep`, `grep`, `rg`, `ls` and `sed -n`, and refuses the rest, `git -C` included; squire tells it to run git from inside the repository. It always runs in `claude`'s default permission mode, whatever mode the session is in.

A `builder` or `spiker` differs in four ways:

- It holds the memory index of the folder it runs in, which `claude` loads by itself.
- It runs the `PreToolUse` and `PostToolUse` hooks of `~/.claude/settings.json` and of the folder's `.claude/settings.json` and `.claude/settings.local.json`.
- It runs in the session's permission mode, and every tool it has runs without asking.
- It can be sent more messages. A later call with the agent's id as `continue_agent`, the same `subagent_type` and a `prompt` sends the same agent that prompt, with everything it read and did still in view. One agent works on one message at a time: a second message sent before the first has ended is refused.

A `builder` or `spiker` has no MCP tools, no skills, no web tools and no agents of its own. A job that needs one of those stays with the session.

The measurements behind each kind are in [reeve's tests](https://github.com/DrewKiino/reeve/blob/master/docs/tests.md): the seventh to ninth tests for the Explore reader behind `explorer` and `simplifier`, the tenth for `reviewer`, the eleventh for the coder behind `builder` and `spiker`, the twelfth for `challenger`.

`launch_reader` is marked read-only for the session and `launch_writer` is not. `claude` runs a tool's calls at the same time only when it carries that mark, so readers asked for in one turn start together and writers start one after another; either way the agents then work at the same time. The plugin's hook also refuses `launch_writer` while the session is in plan mode.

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
squire hook --tools-start-with PREFIX
```

`squire tools` serves `launch_reader` and `launch_writer` over MCP on standard input and output. Each launch starts a `squire watch` process that stays with its agent: it applies the time limit, stops the agent when the server that launched it is gone, and records the result and the cost. It never needs the server again.

`squire report` waits until the agent with that id ends, then prints its report. It fails when the agent reported an error or squire stopped waiting on it.

`squire hook` answers a session's `PreToolUse` hook, reading the tool call on standard input. It refuses two calls and says why:

- a call of the built-in Agent tool for an `Explore` or `general-purpose` agent, or one with no kind named, or one naming a kind of squire's, unless the call asks for a worktree of its own, which squire does not make
- a `launch_writer` call while the session is in plan mode

### As a plugin

```
make plugin
claude plugin marketplace add /path/to/this/repo
claude plugin install squire@squire
```

`make plugin` builds squire and puts the program in `plugin/bin`. The install copies the `plugin` folder, program included, so after a rebuild run `claude plugin update squire@squire`. A session started after the install reaches the tools as `mcp__plugin_squire_agents__launch_reader` and `mcp__plugin_squire_agents__launch_writer`.

The plugin adds the tools and the hook. A session with the built-in Agent tool reaches for that one first when asked for an agent; the hook refuses the call and names both tools, and the session then uses the one that fits. Disabling the plugin takes all of it away.

The session runs `squire report` with its Bash tool, so the first time it asks for permission like any other command.

### Without the plugin

A session reaches the tools as `mcp__squire__launch_reader` and `mcp__squire__launch_writer` once its MCP configuration names the program:

```json
{"mcpServers": {"squire": {"command": "/path/to/squire", "args": ["tools"]}}}
```

## What a run leaves

Each launch gets a folder under `~/.squire/runs`, or under `--runs`, named by the agent's session id.

| File | Holds |
|---|---|
| `asked.json` | the call's inputs, the folder it was launched from and its time limit |
| `result.json` | what `claude` printed: the report and the harness's own figures, or why squire stopped the agent |
| `cost.json` | the seconds the run took, why squire stopped it if it did, and the agent's cost so far at list prices |
| `stderr.txt` | what `claude` wrote to standard error |
| `no-mcp-servers.json` | the empty MCP configuration the agent started with |
| `own-instructions.json` | the kind's instructions, for a kind not built into `claude` |
| `settings.json` | the model, effort and permission rules the agent ran with, and the hooks a `builder` or `spiker` ran with |
| `at-work.lock` | nothing; squire holds a lock on it while the agent works, which is what `squire report` waits on |
| `taking-a-message.lock` | nothing, and only in the agent's own folder; squire holds a lock on it while the agent works on a message, so a second message is refused, from any session |

Each later message to an agent leaves the same files in a folder of its own inside the agent's folder: `message-2`, `message-3` and so on.

The cost comes from reeve: squire has reeve read the run's transcript into reeve's store at `~/.reeve/reeve.sqlite` and asks it for the session's cost. When the cost cannot be read, `cost.json` says why.
