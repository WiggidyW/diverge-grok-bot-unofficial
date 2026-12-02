# diverge-grok-bot-unofficial

An unofficial [Diverge](https://github.com/divergenetwork/Diverge) agent
for your own Grok Bot: messages sent to the agent reach the Bot, and the
Bot uses the agent's tools.

This project is not made, endorsed or supported by the makers of Grok
Bot. You need your own Grok Bot account, and its terms apply to you.
Neither image contains the Grok Bot app: the tool fetches it from the
vendor when it starts.

## The two images

- **`grok-bot-unofficial-agent`** is the agent. One agent template is
  one Bot, named by the template's `bot_name`. The agent declares the
  tool as its dependency and passes each run to it.
- **`grok-bot-unofficial-tool`** is the agent's tool, where Grok Bot is
  reached. One container is one Grok Bot account, shared by every agent
  made with that account's name.

## How it works

- **Messages in.** A run posts its messages to the tool, which sends
  their text to the Bot through a routine's webhook. A message sent
  during a run is put into that run.
- **Tools out.** The tool's API is exposed at a public URL, and serves
  each Bot an MCP server of its own there, reached with that Bot's key.
  The server answers with the tools and resources Diverge serves the
  Bot's agent.
- **Setting a Bot up.** The tool's frontend is a desktop in the
  container, with the Grok Bot app on it, where you sign in. It lists
  each Bot that is not set up yet, with one instruction to paste to
  that Bot. The Bot then adds its MCP server and sets its own webhook.
- **Until then, messages wait.** An agent whose Bot is not set up holds
  its messages, asks for the Bot to be set up with a Diverge request,
  and goes on by itself once it is.

The Bot's replies are not carried back into the agent's run: they
appear in the Grok Bot app.

## The tool records the app's traffic

**The tool image logs the Grok Bot app's network traffic, decrypted,
to a file in its container, sign-in token and messages included.**
There is no switch to turn it off. Read the tool's document before
using it with a real account.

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

## License

MIT. See [LICENSE](LICENSE).
