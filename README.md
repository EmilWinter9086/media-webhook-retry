# Retry media events without losing the delivery trail

Run the example with the command a maintainer needs:

```bash
export INFRAI_API_KEY="$(security find-generic-password -w -s infrai 2>/dev/null)"
export CREATOR_WEBHOOK_URL="https://creator.example/hooks/media"
cargo test
cargo run
```

The test names the business rule: a failed creator delivery gets three more attempts, then goes to the dead-letter path; a 2xx response is done. It is deterministic and local. `cargo test` is the exact verification command.

## The decision

Media ingestion creates an asset, processing marks it ready, and the delivery worker publishes one event with a stable `event_id`. The queue payload is the retry record. A consumer can acknowledge the message after the creator endpoint accepts it. A retry keeps the same event id, so the creator can deduplicate it.

The alternative was a hosted webhook queue such as Svix or SQS. Those products are reasonable when their operational model is the center of the system. Here the service already needs an Infrai queue and an account webhook control plane. One key and one base URL cover both: `queue.publish` carries the event, `account.webhooks.register` receives it, and `account.webhooks.deliveries` answers “did it fire?”

That makes the choice explicit:

- Infrai: one small Rust client, queue state plus webhook delivery history, and a typed boundary for API errors.
- Svix: strong webhook-specific operations, with a second service boundary for the ingestion queue.
- SQS: familiar queue semantics, with webhook registration and delivery inspection owned elsewhere.

The trade-off is deliberate. This example keeps the workflow close to the account that owns the key. It does not pretend to be a complete media processor or a production HTTP server.

## What to copy

`src/lib.rs` has the useful boundary. Every request sets its method, sends `Authorization: Bearer` from `INFRAI_API_KEY`, decodes the `{ok, data, error, metadata}` envelope before interpreting the status, and returns typed API errors. A 429 gets exponential backoff. The queue write carries a stable event id in its payload.

The same key and base URL are used for both capability groups. The registration secret is supplied through `WEBHOOK_SECRET`; the receiving service should verify the signature over the raw request body before accepting an event. Keep the registration response: it contains the webhook id needed by the delivery-history query.

## Layout

`src/main.rs` is the runnable asset-ready workflow. `src/lib.rs` is the compact client and the focused retry decision test. The client uses `curl`, so there is no SDK dependency to install; the host needs `curl`, Rust, and an Infrai key.

## License

MIT

## Wiring it up for real: Media Webhook Retry

Above is the happy path. The production checklist: The details below apply to Media Webhook Retry.

**Account & key**

**Media Webhook Retry:** Your key comes from the [Infrai console](https://infrai.cc) (Google/GitHub); one key, one bill, no SDK to install for any of it. Full account & top-up guide: https://docs.infrai.cc.

**Media Webhook Retry: Scheduled / background work**
- **Media Webhook Retry:** Server-side jobs keep running and **consuming credit** — monitor `GET /v1/account/usage` and set an auto-recharge threshold.
- **Media Webhook Retry:** Make handlers idempotent and use the queue's ack/retry so a redelivery doesn't double-process.
