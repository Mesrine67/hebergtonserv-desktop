# Panel HTTP — #152

Centralized construction of the HTTPS-only, no-proxy, no-redirect, DNS-pinned client for JSON/text operations. A process-wide semaphore allows at most 16 concurrent operations, including DNS and response body reads, with a five-second queue timeout. A queued mutation is never automatically retried. The limit is a conservative initial bound, not a measured performance target. Requests still get fresh DNS validation; no pooling across changed DNS snapshots or credentials. Thumbnail transport, per-panel fairness, Retry-After/backoff, client reuse with explicit DNS expiry, metrics and broader module decomposition remain to be implemented/benchmarked.

## HTTP 429

JSON and text requests record a cooldown keyed by the validated HTTPS origin. Retry-After accepts seconds or an HTTP date; missing or invalid values default to 5 seconds and delays are bounded to 1–300 seconds. New operations fail immediately during the cooldown, with a remaining-delay message; the semaphore is not held while waiting for a cooldown. Existing in-flight operations are not replayed or cancelled. No automatic retry of any operation, no token in the cache or error messages. The map keeps at most 128 active origins, with a conservative global cooldown on overflow. Requests still receive fresh DNS validation. Limits are initial policy choices, not benchmark results. Per-origin concurrency, client reuse, thumbnail transport and network fixtures remain follow-up work.

## Batch resource deduplication

A resource batch rejects duplicate result keys and invalid identifiers, fetches each distinct server identifier once per batch in groups of four, and returns one result per input key in the original order. Individual authorization/rate-limit/network failures and failed tasks retain their own result, rather than silently dropping a card. Three synthetic tests cover plan validation and reconstruction. This does not coalesce independent IPC calls or cache across credentials/accounts, and does not change DNS validation or retry any mutation. Cross-batch single-flight and per-origin concurrency remain separate work.
