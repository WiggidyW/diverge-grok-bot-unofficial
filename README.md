# diverge-grok-bot-unofficial

An unofficial [Diverge](https://github.com/divergenetwork/Diverge) agent
that hands its messages to your own Grok Bot, and the tool it does it
through.

This project is not made, endorsed or supported by the makers of Grok
Bot. You need your own Grok Bot account, and its terms apply to you.
Neither image contains the Grok Bot app.

## The two images

- **`grok-bot-unofficial-agent`** is the agent: a thin wrapper. It
  declares the tool as its dependency and relays each run to it.
- **`grok-bot-unofficial-tool`** is the agent's tool: where Grok Bot
  is reached. One container is one Grok Bot account, shared by every
  agent made with that account's name. Each agent template is one Bot
  of the account. The tool serves each agent's run on its API, and
  serves each Bot an MCP server of its own, at a public URL, through
  which the Bot uses its agent's tools. Its
  frontend is a desktop in the container, with the Grok Bot app on it,
  where a person signs in; the sign-in page itself opens in the
  person's own browser.

**The tool image logs the Grok Bot app's network traffic, decrypted,
to a file in its container, sign-in token and messages included.** That
is how this project learns how the app works. See the tool's document
before using it with a real account.

## Status

Early and experimental. Neither image has been built or run yet.

- **Written:** a run posts its messages to the tool; the tool sends
  their text to a Bot through a routine's webhook and streams the run's
  chunks back, or refuses up front if the webhook could not be called.
- **Written:** each Bot's MCP server, which answers with its agent's
  tools and resources, and the list of Bots still to set up.
- **Written:** the tool's frontend, a remote desktop holding the Grok
  Bot app. A link the app opens is offered on the page, for the
  person's own browser.
- **Written:** a proxy in the tool that logs the app's traffic.
- **Does not exist yet:** reading the Bot's reply, files.

See each image's document for what it does and how to set it up:
[the agent's](grok-bot-unofficial-agent/.diverge/DIVERGE.md) and
[the tool's](grok-bot-unofficial-tool/.diverge/DIVERGE.md).

## Layout

- `grok-bot-unofficial-agent/` and `grok-bot-unofficial-tool/` are the
  two programs, members of one Cargo workspace, each with its
  `Containerfile` and its `.diverge/DIVERGE.md`.
- Each image builds from this repository's root:
  `podman build -f grok-bot-unofficial-tool/Containerfile .`
- `reports/` holds the research: what Grok Bot offers, what its terms
  say, and how the pieces might fit.

## License

MIT. See [LICENSE](LICENSE).
