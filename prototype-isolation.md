# Disposable Linux isolation probe (#23)

Can OpenCode finish a review without host networking, a mounted checkout or a real provider credential? Run `python3 -B prototype-isolation.py` on CachyOS with Bubblewrap, Git and OpenCode installed. Use a short temporary directory path for Unix sockets. No installation, provider account or live inference is required.

Two reviewers and one writer run concurrently in separate Bubblewrap namespaces with private temporary homes. Each sees read-only `/usr`, a synthetic script, a private loopback relay and one broker socket. The host owns the disposable Git repository and simulates provider responses. The relay accepts a fixed completion path. The broker only serves a fixture model and never forwards network traffic. The dummy key has no privileges.

On Linux 7.3.9, Bubblewrap 0.13.1 and OpenCode 2.6.7, each reviewer made three completion requests. Only `review_read` was advertised. The second request contained the pinned `lib.rs` despite a newer commit. The third included the denial for `.env`. The writer made one request with no tools and the broker independently denied source access. All three saw only loopback, failed to reach a host loopback listener and could not see the checkout or inherited environment sentinel. Explicit titles produced no extra completion requests at this endpoint.

This establishes a viable local transport for the fixture. The broker accepts synthetic requests from any process inside its sandbox. It does not authenticate caller intent, enforce a real provider protocol or prove that every hidden inference path is blocked. The writer can still write temporary files. The probe does not establish production isolation.

## Authentication and retry experiment

The preflight check supplies an expired status to the harness and skips launch. It does not detect actual subscription expiry. In three additional isolated reviews, the simulated provider sends partial text and a read request, then rejects the second completion. Only the rate-limit fixture serves a successful retry. The harness checks for the earlier text in OpenCode's JSON output and observes calls at the broker.

| Second response | OpenCode 2.6.7 behavior |
| --- | --- |
| 401 authentication rejection | Error without retry |
| 429 `insufficient_quota` | Error without retry |
| 429 `rate_limit_exceeded` | Retry event, successful repeat request and final structured result in one execution |

Both 429 fixtures specify `Retry-After: 1`. An earlier experiment blocked the retry and surfaced a misleading 403. Letting OpenCode handle the transient response recovered the review with zero process restarts. RedNib's `max_retries` applies only to additional whole executions. Request counts here describe the fixture, not a production limit. No subscription sign-in, token renewal or live provider was tested.

## Interrupted reviews and cleanup

The simulated provider sends partial text, asks for a pinned read, then returns a rate limit with `Retry-After: 20`. The harness receives the text and the OpenCode retry event through a pipe. It opens Linux PID file descriptors for the observed process tree before sending a signal.

| Condition | Observed result in one full run |
| --- | --- |
| Cancel with SIGTERM to Bubblewrap | All six observed processes exited within 18.5 ms |
| Kill the disposable supervisor with SIGKILL | All seven observed processes exited within 19.0 ms with `--die-with-parent` |

Both pipes closed and neither review made another completion request. These single samples measure signal to observed exit, not UI acknowledgement or a latency percentile. The outer test harness retained the text and removed the host fixtures. This does not test recovery from a crash of the entire application, orphaned host resources, SQLite durability or cleanup of real credentials.

## Response validation

The fixture accepts one finding on line 1 of the pinned `lib.rs`. Check each response independently. Never concatenate an interrupted response with its replacement.

| Provider output | OpenCode exit | Harness result |
| --- | ---: | --- |
| Malformed JSON in a complete stream | 0 | Retained readable text, no anchored finding |
| Valid JSON targeting line 99 of a one-line file | 0 | Rejected anchor |
| Truncated stream followed by a refused retry | 1 | Retained partial text, no anchored finding |
| Truncated stream followed by a complete replacement | 0 | Accepted exactly one replacement finding |

Both truncated streams triggered a retry within OpenCode. Test full schema validation, multiple findings, deduplication and both revision sides in production.

Before enabling Managed execution, verify provider routing and auxiliary requests, credential refresh and concurrent expiry, durable crash recovery, inherited settings and native skills. Test failure before content release when required controls are missing. Repeat independently for each runtime and platform. macOS remains untested.
