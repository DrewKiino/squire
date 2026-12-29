![squire](assets/squire-hero.jpg)

Squire is how Claude Code launches its agents when you want them lean. Each agent starts with only what its job needs, instead of a copy of everything your session carries, and spends far fewer tokens doing the same work.

## Tokens saved

![Tokens per agent, one dot per agent from Nov 4 to Dec 2](assets/tokens-per-agent.png)

Every agent launched on one machine from Nov 4 to Dec 2, one dot each, at the tokens it spent. Each gridline is ten times the one below. The white tick marks each day's middle agent, and the boxes group the agents of the eight sessions that spent the most. Agents launched through squire start on Dec 1, the last two days.

Six recorded jobs, each run again word for word: once as an agent launched inside a session, once launched through squire. Each cell is the average of two or three runs, except the in-session readers, which ran once.

| Job | Inside a session | Through squire | Fewer tokens |
|---|---|---|---|
| Reader: work out how a style and layout call behaves | 10.6M | 1.5M | 86% |
| Reader: check a planner's list and checks | 9.7M | 2.1M | 78% |
| Reviewer: one commit of 13 files | 3.9M | 1.3M | 65% |
| Reviewer: a range of four commits | 5.2M | 1.8M | 65% |
| Builder: one step of a plan | 7.0M | 1.7M | 75% |
| Builder: three steps across four files | 10.4M | 4.7M | 55% |
| **All six** | **46.7M** | **13.0M** | **72%** |

The work held up:

- **Builders:** all 18 results built and linted clean, and graders who didn't know which builder wrote each one judged them as complete as the in-session ones.
- **Reviewers:** squire's reviewers found as many real faults and caught 17 of the 27 bugs a later commit fixed, against 11 for the in-session reviewers.
- **Readers:** the readers launched through squire weren't graded. The same lean, batched reader was graded on two other jobs, and its answers were about as accurate as in-session readers'.

Two things make the difference. Inside a session, an agent starts with up to about 104K tokens of context and sends it again on every request; through squire a reader starts at about 6K and a builder at about 18K. And squire tells every agent to send its searches and reads together, which roughly halves its requests. Dollars fall less than tokens (7 to 52% on these jobs), because most tokens are cache reads.

Every number comes from [reeve](https://github.com/DrewKiino/reeve), which read each run's transcript. Each run's figures are in [reeve's tests](https://github.com/DrewKiino/reeve/blob/master/docs/tests.md), the seventh to eleventh.

## Install

On a Mac or on Windows, with [Claude Code](https://claude.com/claude-code):

```
claude plugin install squire --marketplace DrewKiino/squire
```

Then turn on updates once: in Claude Code, run `/plugin`, open **Marketplaces**, pick **squire** and turn on auto-update. Claude Code then installs each new release of squire by itself. Start a new session afterwards; the first one downloads squire for your computer.

On Windows, squire needs [Git for Windows](https://git-scm.com/downloads/win), whose Git Bash is the shell its agents run commands in.

To build squire yourself instead, you need [Rust](https://rustup.rs), plus `git` and `make`, which a Mac has once you run `xcode-select --install`. On Windows, run these in Git Bash:

```
git clone https://github.com/DrewKiino/squire
cd squire
make install
```

On Windows without `make`, run these in place of `make install`:

```
cargo build --release
cp target/release/squire.exe plugin/bin/squire-local.exe
claude plugin install squire --marketplace "$(pwd -W)"
```

To update a build of your own, run `git pull` and `make install` again.

Agents run on the model and effort your Claude Code settings choose, unless the call sets `model` or `effort`.

## Use

Ask Claude Code for agents the way you already do. When it reaches for its built-in Agent tool, squire's hook turns the call away and names squire's two tools, and the session launches through squire instead.

| Tool | Kind | Job |
|---|---|---|
| `launch_reader` | `explorer` | searches and reads code to answer questions; why something fails or is slow is a job for a `diagnoser` |
| `launch_reader` | `challenger` | argues against a plan, checking each claim against the code |
| `launch_reader` | `reviewer` | reviews a code change for faults |
| `launch_reader` | `simplifier` | looks for code that could be simpler or reused, facts stored twice or out of date, and code that nothing calls |
| `launch_writer` | `builder` | writes code, proves it with a small test and makes one commit |
| `launch_writer` | `spiker` | builds something throwaway to answer one question |
| `launch_writer` | `diagnoser` | finds the root cause of a problem and how to fix it, and leaves the fix to a builder |

A reader's shell runs only commands that change nothing, in the session's folder and the folders the call names in `folders`. Every agent keeps your `deny` and `ask` permission rules, and is stopped after its time limit (an hour, unless the call sets `time_limit_minutes`) or when your session ends.

A call can name `skills` for the agent to run. A skill on disk reaches the agent as its text, and a skill built into Claude Code runs through its Skill tool. A skill whose SKILL.md has an `allowed-tools` line takes its tools from it; for every other skill the call lists them. A skill that launches agents launches squire agents. A skill that needs an MCP tool or asks questions is refused.

Every launch returns as soon as the agent starts, and `squire report AGENT_ID` prints its report when it ends. `squire stop AGENT_ID` stops it sooner, with every process it started. A builder, spiker or diagnoser can be sent more messages.

## Keep chats running

Squire can also keep whole Claude Code chats running in the background, reachable from claude.ai and the Claude app through Remote Control, and start them again when your Mac restarts.

```
squire sessions add kiln CHAT_ID --folder ~/projects
squire sessions list
squire sessions start kiln
squire sessions remove kiln
squire sessions install
```

`CHAT_ID` is the Session ID that `/status` shows inside the chat. The chat keeps its history and the memory of the folder it was started in.

1. Pick the folder the chat will run in. Open `claude` there once and trust it. Claude Code never remembers trust for your home folder, so pick another one.
2. Close the chat in every other window.
3. Run `squire sessions add`.
4. Pin the chat: run `claude agents`, select it and press Ctrl+T. Claude Code can stop an unpinned chat after about an hour without use.
5. Run `squire sessions install` once. It copies squire to `~/.squire/bin/squire` and adds a login entry to `~/Library/LaunchAgents`, on a Mac only. Run it again after you update squire.

At login squire tries each chat once. `list` shows a chat that failed, with the reason, and `start` tries it again. A chat comes back waiting for your message; work it was doing when the Mac went down does not continue.

Inside Claude Code, `squire` is already a command its shell knows. In your own terminal, use `~/.squire/bin/squire` after `install`.

To stop starting chats at login, delete `~/Library/LaunchAgents/com.github.drewkiino.squire.sessions.plist`.

## What it keeps on your computer

Squire works out what each agent cost with [reeve](https://github.com/DrewKiino/reeve), which is built in. Reeve keeps the full text of each agent's transcript in `~/.reeve/reeve.sqlite`, with the keys and passwords it recognises removed. The file stays on your computer and grows as you launch agents. If you also use reeve yourself, it is the same file.

## More

[How squire works](docs/how-squire-works.md): each kind's tools and limits, the hook, using squire without the plugin, and what each run leaves on disk.

MIT licensed.
