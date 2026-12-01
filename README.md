# squire

squire gives a Claude Code session one tool, `launch_agent`, that starts each subagent with only what its job needs and records what each one cost.

A session calls `launch_agent` with a `description`, a `prompt` and a `subagent_type`. squire starts the agent as a separate `claude` run, waits for it, and returns its final report as the tool's result. Calls sent in the same turn run at the same time.

## What it launches

One kind so far: `Explore`, an agent that searches and reads code. Any other `subagent_type` is refused by name. A kind is added once it has been measured against the agent it replaces.

An `Explore` agent:

- starts with no settings, no memory and no MCP servers
- has the tools Bash, Read, Grep and Glob
- runs on Opus 5.5 at high effort
- runs in the folder the session runs in
- is stopped if it is still running after an hour

squire adds one instruction to its prompt: make every independent tool call in the same turn, all the searches together and then all the reads together.

The measurements behind these choices are in reeve's README.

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
| `cost.json` | the seconds the run took and its cost at list prices |
| `stderr.txt` | what `claude` wrote to standard error |
| `no-mcp-servers.json` | the empty MCP configuration the agent started with |
The cost comes from reeve: squire has reeve read the run's transcript into reeve's store at `~/.reeve/reeve.sqlite` and asks it for the session's cost. When the cost cannot be read, `cost.json` says why.
