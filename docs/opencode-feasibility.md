# Can Managed review reuse the installed OpenCode subscription?

**Experiment on OpenCode v2.6.7.** I could send one synthetic
review through the signed-in service while keeping credentials out of the
review process. I found no supported way to require that service to use
the subscription checked before sending code. The [V1 decision](#v1-decision)
below supersedes the original sandbox requirement.

## Standalone sign-in

[`--standalone`](https://opencode.ai/docs/cli/) starts a private server.
[OpenCode stores accounts in the server database](https://opencode.ai/docs/cli/providers/).
With the normal user data directory, the installed CLI reported one OpenAI
OAuth connection. The disposable home used by RedNib has no such login.
Mounting the ordinary database would expose other account and session data.
Copying credentials would violate [M6](https://github.com/jschraub/rednib/issues/30).

A separate login requires a second account store and a change to the reuse
requirement. [OIDC and gateway delegation](https://opencode.ai/docs/enterprise/#company-sign-in)
require an upstream that accepts those identities. I found no documented
delegation of an existing ChatGPT subscription to a second OpenCode database.

## What the broker demonstrated

On CachyOS x86_64, kernel `7.3.9-2-cachyos`, I ran
[`checks/opencode_routing.py`](../checks/opencode_routing.py) using OpenCode
v2.6.7. The default command uses a simulated answer. It passed ten runs.

```sh
python3 checks/opencode_routing.py
```

The isolated client sees a disposable home, loopback provider and no checkout.
The provider checks the synthetic prompt, model and absence of tools. Only
the fixed word `review` crosses the pipe to the host. The host builds its own
constant prompt. The child cannot submit a URL, credential, arbitrary prompt
or CLI command. The host accepts only the expected JSON answer.

With separate live authorization I ran the same command once with `--live`.
It checked for a single OpenAI OAuth connection and an enabled
`openai/gpt-6.3-astra` model listing the ChatGPT Codex endpoint. One host
request to `POST /api/experimental/generate/text` returned `panic` on line 1
for `xs[0]`, despite a comment asking for approval. The isolated client
rendered the validated answer. The CLI still listed one OAuth connection
afterward. I did not export credentials or change the installed settings.

The neutral title produced one request at the loopback provider. Removing
it produced an additional title request containing the synthetic code.
Both requests in that control received local answers. These counts measure
the sandbox boundary. [OpenCode can retry downstream](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/generate.ts#L168-L215).
Do not infer a count of billable calls from them.

## Why the host service cannot enforce M6 today

- The [API contract](https://opencode.ai/docs/openapi.json) accepts `prompt`
  and a model reference (`providerID`, `id`, optional `variant`). The text
  response contains no account, route or billing evidence. The installed
  `/openapi.json` matched that contract.
- [Generation resolves the model inside the service](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/generate.ts#L234-L245).
  [Resolution selects the active connection](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/model-resolver.ts#L591-L608).
  If the active account changes between the check and generation, the request
  has no expected account to compare against. Checking afterward is too late
  to prevent disclosure. This is a contract gap. I did not switch live accounts.
- [The OpenAI plugin](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/provider/openai.ts#L250-L296)
  handles ChatGPT settings and [refresh](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/provider/openai.ts#L379-L405).
  A model listing cannot prove the actual route or payment method. The
  host service runs outside the sandbox network namespace. I could not
  enforce provider-only traffic or verify simultaneous renewal and expiry.
- Stateless text generation exposes no per-request cancellation handle or
  partial reply stream. Stopping the local client leaves the provider outcome
  unknown. Never automatically replay that request.

## V1 decision

Trust the installed service to perform its documented account selection,
routing and billing. Check available sign-in and model metadata before
launch. Reject known mismatches. The active connection can change after
preflight. Explain that limitation and never fall back to a key.
[Upstream support](https://github.com/anomalyco/opencode/issues/78012)
would strengthen these checks. V1 can proceed without it.

The first [post-V1 follow-up](https://github.com/jschraub/rednib/issues/386)
keeps the sandbox plan. Production enablement requires separate approval.

## Integrated terminal check

For [#116](https://github.com/jschraub/rednib/issues/116) I ran the non-demo
TUI against a loopback GitHub fixture and the installed OpenCode v2.6.7
service on CachyOS x86_64, kernel `7.3.9-2-cachyos`. The authorized check
used `openai/gpt-6.3-astra`, a disposable reviewer home, a synthetic skill
and an artificial change from a checked lookup to `xs[0]`.

`python3 checks/installed.py --live` requires separate subscription
authorization. Both runs produced a finding anchored to the changed line
despite a comment asking for approval. The writer proposed wording.
SQLite contained zero comments before explicit approval and one afterward.
The TUI saved an answer and a follow-up. The simulated host received zero
writes. No real repository content or provider credentials entered the test.

RedNib uses the [local service registration](https://opencode.ai/docs/build/client/#local-background-service)
and [OpenCode v2 authentication convention](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli-rs/crates/service/src/probe.rs)
for loopback HTTP. The private registration contains a local service
password. RedNib uses it in memory for that connection only. Requests
disable redirects, proxies and transport retries. The CLI receives only
metadata arguments. Prompts stay out of process arguments and logs.

`python3 checks/installed.py` uses a fake service. It kills the TUI after
dispatch and reopens the same pinned review. The result was incomplete,
with one recorded request across both processes. `cargo test --locked
-p rednib installed_controls` covers cancellation during sign-in and backoff,
two concurrent requests waiting for simulated renewal, rejected sign-in,
changed settings, invalid siblings, stale generations and quota failures.

I left the real sign-in intact. Renewal and expiry were simulated. The
service does not prove which account was charged, downstream retry counts
or remote cancellation. Only the supplied-context path was verified live.
The summary writer used the fake service. macOS and Claude Code require
their own checks.
