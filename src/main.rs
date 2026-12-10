use media_webhook_retry::{delivery_decision, verify_webhook_signature, DeliveryDecision, Infrai};
use std::env;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = Infrai::from_env()?;
    let queue = env::var("MEDIA_QUEUE").unwrap_or_else(|_| "media-delivery".into());
    let callback = env::var("CREATOR_WEBHOOK_URL").unwrap_or_else(|_| "https://example.invalid/creator-events".into());
    let secret = env::var("WEBHOOK_SECRET").unwrap_or_else(|_| "local-demo-secret".into());
    api.queue_create(&queue)?;
    let registration = api.webhook_register(&callback, "image.job.completed", &secret)?;
    let payload = r#"{"event_id":"asset-42-ready","asset_id":"asset-42","creator_id":"creator-7","kind":"image.job.completed"}"#;
    api.queue_publish(&queue, payload)?;
    if let Ok(signature) = env::var("WEBHOOK_SIGNATURE") {
        if !verify_webhook_signature(payload, &secret, &signature)? { return Err("webhook signature rejected".into()); }
        println!("webhook signature verified");
    }
    println!("queued asset-42; webhook registration envelope: {}", registration);
    match delivery_decision(1, 503) {
        DeliveryDecision::Retry { next_attempt } => println!("delivery is retryable; next attempt {}", next_attempt),
        DeliveryDecision::Delivered => println!("delivery accepted"),
        DeliveryDecision::DeadLetter => println!("delivery moved to the dead-letter path"),
    }
    println!("consume with: POST /v1/queue/consume, then query deliveries with the webhook id");
    Ok(())
}
