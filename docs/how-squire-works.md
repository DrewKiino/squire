# How squire works

## What it launches

Two tools, seven kinds named by the job. `launch_reader` launches the four kinds that only read, and `launch_writer` the three that change files. A kind asked of the other tool, or any other `subagent_type`, is refused by name.

| Kind | What it does | Tools | Instructions |
|---|---|---|---|
| `explorer` | searches and reads code to answer questions and map where things are; why something fails or is slow is a job for a `diagnoser` | Bash, Read, Grep, Glob | its own, held in squire |
| `challenger` | argues against a plan or a conclusion, checking each of its claims against the code | Bash, Read, Grep, Glob | its own, held in squire |
| `reviewer` | reviews a code change for faults from the task handed to it | Bash, Read | its own, held in squire |
| `simplifier` | finds code that could be simpler, reused or more efficient: facts stored twice or used when out of date, code that does the same job twice, and code that nothing calls | Bash, Read, Grep, Glob | its own, held in squire |
| `builder` | carries out one build task: writes code, proves it with a small test, makes one commit and names the test suites that are left to run | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run, with its own, held in squire, added |
| `spiker` | builds something throwaway to answer one question, runs it and reports what it found | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run, with its own, held in squire, added |
| `diagnoser` | finds the root cause of a problem and how to fix it, and leaves the fix to a builder | Bash, Read, Edit, Write, Grep, Glob | those of a plain `claude` run, with its own, held in squire, added |

The `explorer` has instructions of its own that were measured on past tasks against the Explore agent built into `claude`, with a `builder` working from its report. They tell it to quote the lines the next step needs and to keep its report under about 5,000 characters. The `simplifier` has instructions of its own that are not measured against the Explore agent they replace yet. The `diagnoser` has instructions of its own that are not measured against a `spiker` yet. They tell it to work in a throwaway copy and to leave the fix to others; squire does not enforce either. The `spiker` has instructions of its own that were measured on past questions against a plain `claude` run. They tell it to answer from something it ran, to try again when a first build fails, and to work in a throwaway copy; squire does not enforce these. The `builder` has instructions of its own that were measured on past bugs, twice against a plain `claude` run. They tell it to make only the change the task asks for, to run only its own test and the few that go through the changed lines, and to make one commit; squire does not enforce these either.

Every agent:

- starts with no MCP servers, unless a named skill launches agents (below), and none of the session's settings, except the model and effort they choose and the permission rules that take away
- runs on `model` and `effort` when the call sets them, and otherwise on the model and effort your Claude Code settings choose: `model`, `effortLevel` and `modelSettings` from `~/.claude/settings.json`, then the folder's `.claude/settings.json` and `.claude/settings.local.json`, the narrower file winning
- keeps every `permissions.deny` and `permissions.ask` rule of those three files. With nobody to ask, an `ask` rule refuses the call. `permissions.allow` rules are not carried over
- runs in the folder the session runs in
- is stopped after `time_limit_minutes`, 60 when the call leaves it out, and when the session that launched it ends. Stopping it stops every process it started

A settings file that cannot be read as JSON refuses the launch.

squire adds one instruction to the prompt an agent starts with: make every independent tool call in the same turn, all the searches together and then all the reads together.

Every launch returns as soon as the agent is at work, with the agent's id, the command that returns its report, `squire report AGENT_ID`, and the command that stops it, `squire stop AGENT_ID`. That command waits until the agent ends and prints the report, so a session runs it in the background and is told when the agent ends.

An agent launched with `launch_reader` starts with no memory, writes no file, and its reply is its report. Its Bash runs only the commands `claude` itself counts as changing nothing, such as `git show`, `git grep`, `grep`, `rg`, `ls` and `sed -n`, and refuses the rest, `git -C` and `cd <repo> && git` included; squire tells it to `cd` into the repository as a command of its own and run git in the commands after it. It always runs in `claude`'s default permission mode, whatever mode the session is in, so it reads only the folder it was launched from and the folders the call names in `folders`: absolute paths, such as another clone or worktree, which squire passes to `claude` with `--add-dir`. A folder that does not exist refuses the launch.

A `builder`, `spiker` or `diagnoser` differs in five ways:

- It holds the memory index of the folder it runs in, which `claude` loads by itself.
- It runs the `PreToolUse` and `PostToolUse` hooks of `~/.claude/settings.json` and of the folder's `.claude/settings.json` and `.claude/settings.local.json`.
- It runs in the session's permission mode, and every tool it has runs without asking.
- It can be sent more messages. A later call with the agent's id as `continue_agent`, the same `subagent_type` and a `prompt` sends the same agent that prompt, with everything it read and did still in view. One agent works on one message at a time: a second message sent before the first has ended is refused.
- It compacts its context at about 100K tokens instead of `claude`'s normal limit, through `CLAUDE_CODE_AUTO_COMPACT_WINDOW=200000` and `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=50`.

A `builder`, `spiker` or `diagnoser` has no MCP tools and no web tools, and skills and agents of its own only when the call names skills that need them.

The measurements behind each kind are in [reeve's tests](https://github.com/DrewKiino/reeve/blob/master/docs/tests.md): the tenth for `reviewer`, the eleventh for the coder behind `builder` and `spiker`, the twelfth for `challenger`, the fourteenth for the compaction limit of `builder` and `spiker`.

`launch_reader` is marked read-only for the session and `launch_writer` is not. `claude` runs a tool's calls at the same time only when it carries that mark, so readers asked for in one turn start together and writers start one after another; either way the agents then work at the same time. The plugin's hook also refuses `launch_writer` while the session is in plan mode.

## Skills

An agent runs no skill unless the call names it in `skills`, a list of `{name, tools}`. The call names every skill a named skill uses in turn, each exactly.

squire looks for a skill's `SKILL.md` in the launch folder's `.claude/skills/<name>`, then `~/.claude/skills/<name>`, then among the skills of enabled plugins, named `plugin:skill`. A name found in two places is refused. A name found in none runs as a skill built into Claude Code, such as `code-review` or `simplify`, and a name that is neither ends the agent with `MISSING: <name>`.

A skill whose `SKILL.md` has an `allowed-tools` line takes its tools from that line, and a call that lists tools for it is refused. For every other skill, a built-in one included, the call lists in `tools` every tool the skill uses.

- An agent launched with `launch_reader` may be given Bash, Read, Grep, Glob, Agent and Skill. A skill that needs Edit, Write or a shell command written as `Bash(<command>)` is refused, and the refusal says to launch it with `launch_writer`.
- An agent launched with `launch_writer` may be given those and Edit and Write.
- A skill that needs an MCP tool, AskUserQuestion, the web or any other tool is refused.

A skill on disk reaches the agent as its text, in `skills.md`, which squire adds to the agent's prompt with every message. squire drops the frontmatter, adds the line `Base directory for this skill: <folder>`, and turns each `` !`command` `` into an instruction to run that command first and use its output. It ends the text with one rule: when a skill needs a tool, a skill or anything else the agent was not given, the agent stops and replies `MISSING: <what>`.

A skill built into Claude Code runs through the agent's Skill tool. squire's hook allows the Skill tool only for the skills the call named, and tells a Skill call for a skill given as text to follow that text.

A skill that needs Agent or Task launches squire agents. Its agent gets squire's own MCP server, named `agents`, with `launch_reader` alone for a reader, and squire's hook, which refuses every call of the built-in Agent or Task tool inside it. An `explorer` or `simplifier` that launches agents runs as a plain `claude` run, with the kind's instructions at the top of `skills.md`. The agents it launches run no skills and launch no agents of their own.

A later message to an agent keeps the skills, model and effort of its first launch. A call that names different ones is refused.

## Build

```
make lint
make build    # target/release/squire, or squire.exe on Windows
```

`cli/src/common` holds what squire does on every system. What differs between them is in `cli/src/sys/mac` and `cli/src/sys/win`, which offer the same names, and `cli/src/sys/mod.rs` picks one.

squire uses reeve as a library, taken from reeve's repository at the commit `cli/Cargo.toml` names.

`make plugin` puts the build at `plugin/bin/squire-local`, or `squire-local.exe` on Windows, which the plugin's `bin/squire` runs in place of a download. On Windows, Claude Code starts the tools through `bin/squire.cmd` and Git Bash runs the hook through `bin/squire`; both do the same.

## Release

```
make release VERSION=0.2.0
```

It sets the version in `plugin.json` and `cli/Cargo.toml`, commits, and pushes the tag `v0.2.0`. GitHub then builds squire for Apple silicon and Intel Macs and for 64-bit Windows, and publishes them as one release. Master is pushed only once the release is out, so Claude Code never offers users a version they can't download. The plugin's `bin/squire` downloads the build matching its own version the first time it runs.

## On Windows

squire does the same on Windows as on a Mac. These parts work differently underneath:

- **Stopping:** each agent runs in a Windows job, which holds every process the agent starts, and stopping the agent ends the job.
- **The session's end:** `squire watch` holds on to the process that launched it and stops the agent once that process has ended.
- **The prompt:** `claude` reads it from `message.txt` in the run's folder, because a Windows command line holds at most 32,767 characters.
- **Paths:** the commands squire prints are written with `/`, for Git Bash. `folders` takes `C:\code`, `C:/code` and `/c/code` alike.
- **Denied commands:** a program is recognized in any case and with or without `.exe`. A denied command is also refused inside `cmd /c`, `powershell -Command`, a `.bat`, `.cmd` or `.ps1` file, and behind `winpty` and `wsl`.

The user's folder is `USERPROFILE`, so `~/.squire/runs` is `C:\Users\<you>\.squire\runs`.

## Use

```
squire tools [--runs FOLDER] [--inside-an-agent-squire-launched] [--reads-only]
squire report AGENT_ID [--runs FOLDER]
squire stop AGENT_ID [--runs FOLDER]
squire hook --tools-start-with PREFIX [--inside-an-agent-squire-launched] [--built-in-skills SKILLS] [--skills-given-as-text SKILLS]
```

`squire tools` serves `launch_reader` and `launch_writer` over MCP on standard input and output. squire passes `--inside-an-agent-squire-launched` to the server it gives an agent whose skills launch agents, and `--reads-only` as well for a reader, which then serves `launch_reader` alone. Each launch starts a `squire watch` process that stays with its agent: it applies the time limit, stops the agent when the server that launched it is gone, and records the result and the cost. It never needs the server again.

`squire report` waits until the agent with that id ends, then prints its report. It fails when the agent reported an error or squire stopped it for its time limit or because its session ended. For an agent stopped with `squire stop` it prints that the agent was stopped, and succeeds.

`squire stop` stops the agent with that id while it works on a message: its `squire watch` stops it with every process it started, its shells' process groups included, and records why. The command returns once the agent has ended, and says whether it was stopped or had already ended on its own. It fails when the agent is not at work.

`squire hook` answers a session's `PreToolUse` hook, reading the tool call on standard input. In a session it refuses two calls and says why:

- a call of the built-in Agent tool for an `Explore` or `general-purpose` agent, or one with no kind named, or one naming a kind of squire's, unless the call asks for a worktree of its own, which squire does not make
- a `launch_writer` call while the session is in plan mode

Inside an agent squire launched, it refuses every call of the built-in Agent or Task tool, and every Skill call for a skill the launch did not name, which ends the agent with `MISSING`.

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
| `asked.json` | the call's inputs, the folder it was launched from and its time limit, and what squire chose for it: tools, skills, model, effort and the folders it reads |
| `result.json` | what `claude` printed: the report and the harness's own figures, or why squire stopped the agent |
| `cost.json` | the seconds the run took, why squire stopped it if it did, and what this message cost at list prices, earlier messages to the same agent left out |
| `message.txt` | the prompt `claude` read, only on Windows |
| `stderr.txt` | what `claude` wrote to standard error |
| `no-mcp-servers.json` | the empty MCP configuration the agent started with |
| `agents-mcp-server.json` | squire's own server, in place of `no-mcp-servers.json`, for an agent whose skills launch agents |
| `skills.md` | the instructions added to a plain `claude` run: a `diagnoser`'s own, and when the call names skills, their text and the rule that stops the agent |
| `own-instructions.json` | the kind's instructions, for a kind not built into `claude` |
| `settings.json` | the model, effort and permission rules the agent ran with, the hooks a `builder`, `spiker` or `diagnoser` ran with, and squire's own hook when the agent runs built-in skills or launches agents |
| `at-work.lock` | nothing; squire holds a lock on it while the agent works, which is what `squire report` waits on |
| `stop-asked` | nothing, and only once `squire stop` asked for the agent to be stopped |
| `taking-a-message.lock` | nothing, and only in the agent's own folder; squire holds a lock on it while the agent works on a message, so a second message is refused, from any session |

Each later message to an agent leaves the same files in a folder of its own inside the agent's folder: `message-2`, `message-3` and so on.

The cost comes from reeve's own store at `~/.reeve/reeve.sqlite`. When reeve's farm is on, squire waits up to 20 seconds for the farm to read the end of the run's transcript. When the farm is off, squire reads that transcript into the store itself. It looks for the transcript in the Claude folder the session uses, then in `~/.claude`. When the cost cannot be read, `cost.json` says why.
