# Run items

What the tool's run stream sends back to the agent, item by item.

This is a proposal for review. Nothing here is built. Today the run
stream carries Diverge's own chunks and a fixed "delivered" line; this
replaces that with a stream of Grok Bot's own events, as the tool sees
them, and leaves the conversion to Diverge's chunks to the agent.

## The idea

- **The tool reports what happened, in Grok Bot's terms.** One item per
  thing seen. Nothing is merged, summarised or dropped to fit Diverge's
  format.
- **The agent converts.** It maps each item to Diverge's run chunks. An
  item with no natural chunk becomes a notification that carries the
  item whole, so no information is lost on the way.
- **An item is sent the moment it is known.** A posted message when the
  webhook accepts it; a tool call when it arrives and again when its
  result goes out; everything else as it comes off the app's traffic.

## Where items come from

| source | what it is | needs the app open |
|---|---|---|
| the tool itself | what the tool did: posted a message, met an error | no |
| the MCP proxy | the Bot's calls to the agent's tools, through the Bot's MCP server | no |
| the transcript stream | the app's live stream of every Bot's chat: messages, state, notices | yes |
| the routine listing | the app's request for a routine's runs, made after a change notice | yes |

The last two are read from the Grok Bot app's own traffic. With the app
closed or signed out, only the first two kinds of item are sent.

## The shape

The stream is server-sent events. Each event's data is one item: a JSON
object with a `type`, and the members that type has. Every item also
carries `at`, the time the tool learned of it, in milliseconds.

## The items

Thirteen types, in one table.

| `type` | source | when | members |
|---|---|---|---|
| `posted` | the tool | the webhook accepted one of the run's messages | `key`: the message's key, as the agent sent it; `text`: what was posted; `worker`: the id the webhook answered with |
| `message` | transcript stream | the Bot writes a text message | `id`: the vendor's, such as `t1s3`; `request`: the vendor's id for the turn; `text`; `written_at` |
| `activity` | transcript stream | the chat's current activity changes | `kind`: `thinking` or `tool`; `tool`: the tool's name where there is one; `label`: the short line the app shows, such as "is running the shell script" |
| `approval` | transcript stream | the vendor asks the person to allow something | `id`; `surface`: such as `box_shell`; `summary`; `reason`; `caution`: such as `shares_data`; `status`: `pending` when first seen; `command`: what would run |
| `typed` | transcript stream | a person types to the Bot in the app during the run | `id`; `text`; `written_at` |
| `event` | transcript stream | the vendor records an event in the chat | `event`: the vendor's object whole, such as a routine created |
| `other` | transcript stream | any other kind of chat entry | `kind`: the vendor's; `entry`: the vendor's object whole |
| `tool_call` | MCP proxy | a call reaches the Bot's MCP server | `call`: an id the tool makes; `name`; `arguments`: the tool's own arguments, unwrapped |
| `tool_result` | MCP proxy | that call's result goes back to the Bot | `call`; `is_error`; `content`: the result as the agent's tool returned it |
| `tool_refused` | MCP proxy | a call is refused before it reaches the agent | `name`; `why`: wrong `bot_name`, or no such tool |
| `resource_read` | MCP proxy | the Bot asks to read one of the agent's resources | `read`: an id the tool makes; `uri` |
| `resource_result` | MCP proxy | that read's answer goes back to the Bot | `read`; `is_error`; `contents`: the resource's contents as the agent returned them, whole |
| `error` | the tool | something goes wrong while the run is streaming | `kind`; `message` |

Notes on them:

- **`posted`** is sent for the run's first messages and for every
  message put into the run afterwards. A message the webhook refuses is
  not an item: it is the refusal of the request that carried it, as
  now.
- **The five MCP items are tied to the Bot, not to a worker.** Nothing
  in a call says which of the Bot's workers made it.
- **A resource read is a pair, as a tool call is.** `resource_read`
  says what was asked for, and `resource_result` carries the body. The
  agent can map the pair to a tool call and its response.
- **`error`** is sent for what goes wrong after the run opened: the
  app's traffic can no longer be seen, a frame could not be read, the
  run's time limit was reached. The stream may go on after one, or
  close. What goes wrong before the run opens is the request's own
  refusal, as now.
- **`activity` covers the chat only.** A worker's own activity never
  reaches the stream. The app is sent the Bot's whole state every few
  seconds while nothing changes; the tool sends an item only when the
  activity differs from the last one sent.
- **`other` is the catch-all.** The vendor has message types beyond
  text (a widget and a connector card have been seen in history). They
  are passed whole until each is worth an item of its own.

## What the tool watches and does not send

The tool follows two more things, to know when the run is over. Neither
is an item:

- **The chat going active and idle**, from the transcript stream.
- **Each worker starting and ending**, from the routine listing. A
  worker is one routine run: the vendor starts one for each message
  posted to the webhook, under the id `posted` carries.

## What is not an item

- **The Bot's built-in tool calls** (shell, files, browsing). They are
  not in the app's traffic at all.
- **A worker's messages and activity.** Only its start, its end and its
  one-line outcome are seen.
- **The key of anything.** No item carries a Bot's key, a webhook's key
  or the sign-in token. An `approval`'s `command` is passed with any
  bearer token in it blanked.

## When the stream ends

The run is over when all of these hold, and have held for a quiet
period:

- every worker the run started has ended;
- the chat is idle;
- no item has been sent.

A worker's delivery turn starts a few seconds after the worker ends, so
the quiet period has to be longer than that gap. The stream then
closes, with no last item. Where a hard upper time is reached first, an
`error` says so and the stream closes.

## How the agent would map them

A sketch only: the agent's side is its own design.

| item | Diverge chunk |
|---|---|
| `posted` | the message's user chunks |
| `message` | assistant text |
| `tool_call`, `tool_result` | assistant tool call, tool response |
| `resource_read`, `resource_result` | assistant tool call, tool response |
| `typed` | user text, marked as typed in the app |
| `approval` | a notification carrying the item, not fatal |
| `activity`, `event`, `other`, `tool_refused` | a notification carrying the item, not fatal |
| `error` | a notification carrying the item; whether it is fatal is the agent's to decide |

## Open questions

1. **Which message belongs to which worker.** Two workers that end
   together are delivered in one turn, as two messages, with nothing
   saying which is whose. Is it enough to send the messages in order,
   or does each need its worker?
2. **Approval updates.** Only `pending` has been seen. What the stream
   carries when the person allows or denies is not yet observed.
3. **Failures.** No failed turn and no failed worker has been seen, so
   how either looks is unknown, and neither has an item yet.
4. **A worker's transcript.** The app may load one when a routine run
   is opened in its interface. If it does, a worker's messages and tool
   calls might be readable after all.
5. **`typed`.** Should a person typing in the app during a run be part
   of the run's stream at all?
6. **The background-work flag.** The chat's state carries a flag while
   workers are running. If it proves reliable it is a simpler signal
   than the routine listing.
