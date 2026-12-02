---
{
  "type": "agent",
  "name": "grok-bot-unofficial-agent",
  "description": "Unofficial. Hands each message to your own Grok Bot, through its own tool. Text only; no reply comes back.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Grok Bot agent is made with.\n\nThe agent is a thin wrapper: Grok Bot is reached from a tool\ncontainer of its own, the `grok-bot-unofficial-tool` image, which\nthe agent declares as its one dependency. The agent must be told\nwhich image that is and which account it is for. One tool is one\nGrok Bot account: every agent made with the same `tool` and\n`account_name` shares one container, and agents of another account have\nanother. Every member is required, and any other member is refused,\nso a misspelled setting is never silently ignored.\n\nWhich Bot the agent's turns reach is the webhook set for the agent\nin its tool, with the tool's `set_webhook`. `bot_name` is sent with\nevery turn, and the tool does nothing with it yet.",
    "type": "object",
    "properties": {
      "tool": {
        "description": "The `grok-bot-unofficial-tool` image the agent's tool is made\nfrom: its digest, and the references under which its bytes may\nbe fetched. For testing; a released agent image will name it\nitself.",
        "$ref": "#/$defs/Image"
      },
      "account_name": {
        "description": "A name for the Grok Bot account the agent's Bot belongs to,\nchosen by whoever makes the agents: any text that is not empty.\nIt is a label and not a credential. Agents with the same\naccount share one tool; a different account is a different\ntool.",
        "type": "string",
        "minLength": 1
      },
      "bot_name": {
        "description": "The name of the agent's Bot, as the Grok Bot app shows it: any\ntext that is not empty. The agent sends it to its tool with\nevery turn. The tool does nothing with it yet, and nothing\nchecks it against the vendor.",
        "type": "string",
        "minLength": 1
      },
      "provider": {
        "description": "The provider the tool's API is exposed on, at a public URL: its\nidentity, as the daemon knows it. It must be connected and\noffer `expose`, or the agent is not registered. The last part\nof the URL is the daemon's to derive. Agents that name another\nprovider have another tool.",
        "$ref": "#/$defs/Peer"
      }
    },
    "additionalProperties": false,
    "required": [
      "tool",
      "account_name",
      "bot_name",
      "provider"
    ],
    "$defs": {
      "Image": {
        "description": "The image, by its manifest digest and the references under which\nits bytes may be fetched — what\n[`images::read`](crate::provider::endpoints::images::read::client::request::Frame)\nasks about, so a read scope that came back held names an image a\nrun can ask for, with nothing to translate between them. The same\nvalue is the whole of the shared\n[`oci::has`](crate::shared::containers::oci::has) request a\nprovider asks a caller on a run, and the image every\n[`oci::prove`](crate::shared::containers::oci::prove) ask on a\nscope naming it is over.\n\n# The digest is the image\n\nA digest cannot be repointed at different content, so an image\nmeans the same bytes every time, wherever they come from. That is\nthe whole of what the wire asserts: the provider runs the image\nthe digest names and no other. The references are not the image:\nthe same bytes sit under different names on different registries,\nand an id that hashes an image hashes it with none — see\n[`hashed`](Self::hashed).\n\n# Where the bytes come from\n\nA provider looks in the caller's own Store first, by digest alone —\nthe images the caller\n[built](crate::provider::endpoints::images::build) or\n[pushed](crate::provider::endpoints::images::push) on it, and no\nother caller's. Failing that it asks any referenced registry its\nown policy lists, with the credential it holds for it, and ignores\na reference naming one it does not; and failing that it takes the\nimage from the caller — asking on the run scope whether the caller\nholds it, naming this image, and, when it does, for its manifest\nand blobs, then for the proof that it holds it, see\n[`oci`](crate::shared::containers::oci). The order, and which\nanswered, is stated on\n[`Source`](crate::shared::containers::response::Source), which the\nrun's answer carries. A caller need not hold what it names; one\nthat does answers so when asked.",
        "type": "object",
        "properties": {
          "digest": {
            "description": "The manifest digest, `<algorithm>:<hex>`.\n\nWhat identifies the image: a runtime hashes what it pulls, so\na source serving other bytes under it fails before anything\nruns.",
            "type": "string"
          },
          "references": {
            "description": "Where the bytes may be fetched, each a registry and a path\nthere: see [`Reference`]. Absent when there are none, and then\nthe provider has only what it holds and what the caller holds.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Reference"
            }
          }
        },
        "required": [
          "digest"
        ]
      },
      "Reference": {
        "description": "One place the bytes an image's digest names may be fetched from: a\nregistry, and the repository path there. A reference locates and\ndoes not identify — the digest does — so an image may carry none,\none or several, and two images with one digest are one image\nwhatever each lists. A provider asks a referenced registry only\nwhere its own policy lists that registry, with the credential it\nholds for it, and ignores a reference naming one it does not.",
        "type": "object",
        "properties": {
          "registry": {
            "description": "The registry's host, as a reference names it before its first\n`/`: `docker.io`, `ghcr.io`, `registry.example.com:5000`. No\nscheme and no path.",
            "type": "string"
          },
          "name": {
            "description": "The repository path at that registry — `library/nginx`,\n`myorg/myimage`. No host and no tag: the image is\n`<registry>/<name>@<digest>` there.\n\nIt lands in a reference by concatenation wherever a provider\npulls from, so a provider refuses one that is not a repository\npath and normalizes nothing.",
            "type": "string"
          }
        },
        "required": [
          "registry",
          "name"
        ]
      },
      "Peer": {
        "description": "The identity the other end's token established: its issuer and its\nsubject, as its [`Authenticator`](super::Authenticator) verified\nthem.\n\nThe one identity of every party: a daemon's account, a provider a\ndaemon is connected to, a daemon a provider serves. On the wire, as\nJSON, `{\"issuer\": …, \"subject\": …}`.",
        "type": "object",
        "properties": {
          "issuer": {
            "description": "The token's `iss`.",
            "type": "string"
          },
          "subject": {
            "description": "The token's `sub`.",
            "type": "string"
          }
        },
        "required": [
          "issuer",
          "subject"
        ]
      }
    }
  },
  "memory": 536870912,
  "disk": 1073741824,
  "chat": {
    "prompt_modalities": {
      "image": false,
      "audio": false,
      "file": false
    }
  },
  "structured_decisions": false
}
---
# Grok Bot agent (unofficial)

An agent that hands its messages to **your own Grok Bot**. This image
is not made, endorsed or supported by the makers of Grok Bot. You need
your own Grok Bot account, and its terms apply to you.

The agent is a thin wrapper. Grok Bot is reached from a second
container, the **`grok-bot-unofficial-tool`** tool, which this agent
declares as its one dependency and reaches over the tool's API.

- **One tool is one Grok Bot account.** Every agent made with the same
  `tool` and `account_name` shares one tool container; agents of another
  account have another. That matches the app, which signs in once.
- **Which Bot** the agent speaks to is the webhook set for it in the
  tool, with the tool's `set_webhook`. Until one is set, a run is
  refused and says so.
- **A run** posts its messages to the tool. It calls the webhook with the messages' text, and the events it answers with are
  the agent's run.
- **No reply out.** The webhook returns no answer. The run says in one
  line that the message was delivered, stays open for ten seconds, and
  ends; the Bot's answer appears in the Grok Bot app.
- **Text only.** A message carrying an image, audio or a file is
  refused, not trimmed.
- **A failure is known at once.** If the webhook cannot be called, the
  run is refused with why, and nothing is streamed.

## Arguments

```json
{
  "tool": { "digest": "sha256:…" },
  "account_name": "<a name for the account>",
  "bot_name": "<the Bot's name>",
  "provider": { "issuer": "…", "subject": "…" }
}
```

- **`tool`** is the `grok-bot-unofficial-tool` image, with its
  `references` where its bytes are to be fetched from a registry. It is
  an argument for testing.
- **`account_name`** is a name you choose for the Grok Bot account the
  Bot belongs to. It is a label and not a credential. Give every agent
  of one account the same name, and each account a different one.
- **`bot_name`** is the name of the agent's Bot. The agent sends it to
  the tool with every turn. The tool does nothing with it yet: which Bot
  a turn reaches is still the webhook.
- **`provider`** is the provider the tool's API is exposed on, at a
  public URL, by its identity as the daemon knows it. It must be
  connected and offer `expose`, or the agent is not registered. The
  daemon derives the last part of the URL, which
  `diverge run dependency-tools list` shows. Agents that name another
  provider have another tool.

No webhook is among the arguments, so nothing secret is in the agent's
template.

## What it asks of the daemon

One grant, declared at its registration: `api` over the dependency
tools attached to it, which is its tool and nothing else.

```json
{"dependency_tools": {"actions": ["api"], "within": "attached"}}
```

## Setting it up

1. Have both images where the provider can find them: this one and
   `grok-bot-unofficial-tool`.
2. In the Grok Bot app, ask your Bot to add a webhook trigger to a
   routine. The routine's instruction decides what the Bot does with
   what it is sent.
3. Open the routine's **Webhook** section and copy the address
   ("POST to") and the key.
4. Make an agent template of this image with the arguments above, and
   an agent of the template.
5. Set the agent's webhook, as the agent, with the tool's `set_webhook`
   (the tool's name carries the dependency's prefix, which `list-tools`
   shows):

   ```
   diverge run agents connect list-tools '{"agent":{"name":"<agent>"}}'
   diverge run agents connect call-tool --name <prefix>_set_webhook --arguments '{"url":"…","key":"…"}' '{"agent":{"name":"<agent>"}}'
   ```
6. Message the agent.
