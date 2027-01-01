# Can Managed review reuse the installed OpenCode subscription?

**Keep production disabled on OpenCode v2.6.7.** I could send one synthetic
review through the signed-in service while keeping credentials out of the
review process. I found no supported way to require that service to use
the subscription checked before sending code. This blocks [#94](https://github.com/jschraub/rednib/issues/94).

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

## Decision required

I recommend retaining the Managed guarantees. Require a supported service
operation that checks an opaque expected account and subscription-only
policy before dispatch, rejects mismatches, restricts destinations and
auxiliary calls, and reports cancellation or an unknown outcome. Verify
account switching and simultaneous renewal with disposable accounts before
allowing real reviews. This requires upstream support or a different
trusted provider integration.

The alternative is to explicitly trust the installed service with routing,
active account selection and billing. That changes the protection promised
to reviewers. Even with that decision, the fixed-prompt probe would still
need a production adapter, review and writer separation, cancellation and
recovery tests, and live acceptance under [#116](https://github.com/jschraub/rednib/issues/116).
The probe grants no production permissions.
