# diverge-grok-bot-unofficial

An unofficial [Diverge](https://github.com/divergenetwork/Diverge) agent
for your own Grok Bot: messages sent to the agent reach the Bot, and the
Bot uses the agent's tools.

This project is not made, endorsed or supported by the makers of Grok
Bot. You need your own Grok Bot account, and its terms apply to you.
Neither image contains the Grok Bot app: the tool fetches it from the
vendor when it starts.

## The two images

- **`grok-bot-unofficial-tool`** is where Grok Bot is reached. One
  tool template is one Grok Bot account, with one container and one
  sign-in, shared by every agent that names it.
- **`grok-bot-unofficial-agent`** is the agent. One agent template is
  one Bot, named by its `bot_name`. It names the account's tool by the
  tool's template id, and passes each run to it.

## How it works

- **Messages in.** A run posts its messages to the tool, which sends
  their text to the Bot through a routine's webhook. A message sent
  during a run is put into that run.
- **Replies back.** The tool reads what the vendor tells the Grok Bot
  app about the Bot, and streams it to the run as it happens: the
  Bot's messages, what it is doing, the tools of the agent's it calls,
  and any approval it is waiting for. The agent emits each as Diverge's
  own chunks, and asks for a pending approval with a Diverge request.
  The run ends ten seconds after the Bot goes idle. The agent is
  eager: it watches its Bot for as long as it exists, and when the Bot
  does something with no run open, it starts a run of its own for it.
- **Tools out.** The tool's API is exposed at a public URL, and serves
  each Bot an MCP server of its own there, reached with that Bot's key.
  The server answers with the tools and resources Diverge serves the
  Bot's agent.
- **Setting a Bot up.** The tool's frontend is a desktop in the
  container, with the Grok Bot app on it, where you sign in. It lists
  each Bot that is not set up yet, with one instruction to paste to
  that Bot. The Bot then adds its MCP server and registers its own
  webhook.
- **Until then, messages wait.** An agent whose Bot is not set up holds
  its messages, asks for the Bot to be set up with a Diverge request,
  and goes on by itself once it is.
- **The tool learns its Bots from the agents that call it.** A Bot goes
  on with a new agent once every agent of the template that had it is
  deleted.

## The tool reads the app's traffic

**The tool image decrypts the Grok Bot app's network traffic, inside
its container, to follow each Bot.** It takes the vendor's live stream
of the account's chats and its list of Bots from it, and keeps nothing:
no traffic is written to a file. There is no switch to turn it off.
Read the tool's document before using it with a real account.

## On the registry

- [`ronald/grok-bot-unofficial-agent`](https://diverge.network/registry/ronald/grok-bot-unofficial-agent)
- [`ronald/grok-bot-unofficial-tool`](https://diverge.network/registry/ronald/grok-bot-unofficial-tool)

## Documents

Each image's document states what it does, its arguments, and how to
set it up:

- [The agent's](grok-bot-unofficial-agent/.diverge/DIVERGE.md)
- [The tool's](grok-bot-unofficial-tool/.diverge/DIVERGE.md)

## Layout

- `grok-bot-unofficial-agent/` and `grok-bot-unofficial-tool/` are the
  two programs, members of one Cargo workspace, each with its
  `Containerfile` and its `.diverge/DIVERGE.md`.
- Each image builds from this repository's root:
  `podman build -f grok-bot-unofficial-tool/Containerfile .`
- `reports/` holds the research: what Grok Bot offers, what its terms
  say, and how the pieces fit.

## Releasing

Each image is released by itself, by hand, to `registry.diverge.network`:
on GitHub, **Actions**, then **release tool** or **release agent**, then
**Run workflow**.

- **What a release publishes.** The image, for `linux/amd64` and
  `linux/arm64`, as
  [`ronald/grok-bot-unofficial-tool`](https://diverge.network/registry/ronald/grok-bot-unofficial-tool)
  or
  [`ronald/grok-bot-unofficial-agent`](https://diverge.network/registry/ronald/grok-bot-unofficial-agent),
  tagged with its version and with
  `latest`. The run's summary states the image's digest, which is what a
  Diverge template names it by.
- **The version** is the `version` in the image's own `Cargo.toml`. A
  version released again takes its tag, as `latest` is taken by every
  release.
- **The version of Diverge it is built for** is the version of the
  `diverge-sdk` dependency in the image's `Cargo.toml`, or in the root's
  `[workspace.dependencies]` where the image inherits it. The registry
  is told it of the image just published. The dependency must name one
  version, as `"1.0.4"` or `{ version = "1.0.4" }` do: a range, or a
  `git` or `path` dependency with no version, stops the run before the
  build.
- **In any order.** Neither image names the other.
- **No secret is stored.** Each registry repository lists this GitHub
  repository under its Publishers, so a run proves which repository it
  is. The registry repository, and that publisher, have to be there
  before an image's first release.

## License

MIT. See [LICENSE](LICENSE).
