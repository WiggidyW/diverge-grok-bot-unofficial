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
| the tool itself | what the tool did: posted a message, ended the run | no |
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

### From the tool itself

| `type` | when | members |
|---|---|---|
| `posted` | the webhook accepted one of the run's messages | `key`: the message's key, as the agent sent it; `text`: what was posted; `worker`: the id the webhook answered with |
| `sight` | the tool starts or stops seeing the app's traffic | `seeing`: true or false; `why`: where it is false |
| `ended` | last item, before the stream closes | `reason`: `quiet`, `limit`, or `lost` |

`posted` is sent for the run's first messages and for every message put
into the run afterwards. A message the webhook refuses is not an item:
it is the refusal of the request that carried it, as now.

### From the MCP proxy

| `type` | when | members |
|---|---|---|
| `tool_call` | a call reaches the Bot's MCP server | `call`: an id the tool makes; `name`; `arguments`: the tool's own arguments, unwrapped |
| `tool_result` | that call's result goes back to the Bot | `call`; `is_error`; `content`: the result as the agent's tool returned it |
| `tool_refused` | a call is refused before it reaches the agent | `name`; `why`: wrong `bot_name`, or no such tool |
| `resource_read` | the Bot reads one of the agent's resources | `uri` |

These are tied to the Bot, not to a worker: nothing in a call says
which of the Bot's workers made it.

### From the transcript stream

| `type` | when | members |
|---|---|---|
| `turn_started` | the Bot's chat goes active | none |
| `turn_ended` | the Bot's chat goes idle | `request`: the vendor's id for the turn; `outcome`: `success` in every turn seen so far |
| `activity` | the chat's current activity changes | `kind`: `thinking` or `tool`; `tool`: the tool's name where there is one; `label`: the short line the app shows, such as "is running the shell script" |
| `message` | the Bot writes a text message | `id`: the vendor's, such as `t1s3`; `request`; `text`; `written_at` |
| `approval` | the vendor asks the person to allow something | `id`; `surface`: such as `box_shell`; `summary`; `reason`; `caution`: such as `shares_data`; `status`: `pending` when first seen; `command`: what would run |
| `typed` | a person types to the Bot in the app during the run | `id`; `text`; `written_at` |
| `event` | the vendor records an event in the chat | `event`: the vendor's object whole, such as a routine created |
| `entry` | any other kind of chat entry | `kind`: the vendor's; `entry`: the vendor's object whole |

- **State is repeated on the wire.** The app is sent the Bot's whole
  state every few seconds while nothing changes. The tool sends an item
  only when the state differs from the last one sent.
- **`activity` covers the chat only.** A worker's own activity never
  reaches the stream.
- **`entry` is the catch-all.** The vendor has message types beyond
  text (a widget and a connector card have been seen in history). They
  are passed whole until each is worth an item of its own.

### From the routine listing

| `type` | when | members |
|---|---|---|
| `worker_started` | the listing first shows a worker as running | `worker`; `started_at` |
| `worker_ended` | the listing shows it finished | `worker`; `status`: `ok` in every run seen so far; `finished_at`; `outcome`: the vendor's `kind` and one-line `reason`, where given |

A worker is one routine run: the vendor starts one for each message
posted to the webhook. Its id is the one `posted` carries, so a
message, its worker and the worker's end are tied together exactly.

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
the quiet period has to be longer than that gap. `ended` then says
`quiet`. It says `limit` where a hard upper time was reached, and
`lost` where the tool stopped seeing the app's traffic and the limit
for that passed.

## How the agent would map them

A sketch only: the agent's side is its own design.

| item | Diverge chunk |
|---|---|
| `posted` | the message's user chunks |
| `message` | assistant text |
| `tool_call`, `tool_result` | assistant tool call, tool response |
| `typed` | user text, marked as typed in the app |
| `approval` | a notification carrying the item, not fatal |
| `activity`, `turn_started`, `turn_ended`, `worker_started`, `worker_ended`, `event`, `entry`, `sight`, `tool_refused`, `resource_read` | a notification carrying the item, not fatal |
| `ended` with `limit` or `lost` | a notification carrying the item; whether it is fatal is the agent's to decide |

## Open questions

1. **Which message belongs to which worker.** Two workers that end
   together are delivered in one turn, as two messages, with nothing
   saying which is whose. Is it enough to send the messages in order,
   or does each need its worker?
2. **Approval updates.** Only `pending` has been seen. What the stream
   carries when the person allows or denies is not yet observed.
3. **Failures.** No failed turn and no failed worker has been seen, so
   the values of `outcome` and `status` other than success are unknown.
4. **A worker's transcript.** The app may load one when a routine run
   is opened in its interface. If it does, a worker's messages and tool
   calls might be readable after all.
5. **`typed`.** Should a person typing in the app during a run be part
   of the run's stream at all?
6. **The background-work flag.** The chat's state carries a flag while
   workers are running. If it proves reliable it is a simpler signal
   than the routine listing.
