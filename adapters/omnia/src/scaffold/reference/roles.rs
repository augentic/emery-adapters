//! Host roles the slice and its design reach.

use std::collections::BTreeSet;

use emery_sdk::target::Slice;

use super::{cited, own_words, section, spell};

// What the slice's text and the design's `## APIs and integrations` name
// the program reaching, read by the words of their text.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Consume,
    Publish,
    Upstream,
    Identity,
    State,
    Blob,
    Document,
    Table,
    Broadcast,
    Monitor,
    Schedule,
    Delay,
}

const ROLE_WORDS: &[(Role, &[&str])] = &[
    (
        Role::Consume,
        &[
            "consume",
            "consumed",
            "consumer",
            "consumers",
            "consumes",
            "subscribe",
            "subscribed",
            "subscribes",
            "subscription",
        ],
    ),
    (
        Role::Publish,
        &[
            "broker",
            "emit",
            "emits",
            "emitted",
            "eventhub",
            "kafka",
            "nats",
            "outbound",
            "produce",
            "produced",
            "producer",
            "produces",
            "publish",
            "published",
            "publisher",
            "publishes",
            "pubsub",
            "queue",
            "rabbitmq",
            "sns",
            "sqs",
            "topic",
            "topics",
        ],
    ),
    // `api`, `http`, and `rest` name the inbound surface as often as an
    // upstream, a `url` names a store's connection as often, and a `fetch`
    // a store's read, so none of them selects the role.
    (Role::Upstream, &["endpoint", "endpoints", "graphql", "upstream"]),
    (
        Role::Identity,
        &[
            "bearer",
            "credential",
            "credentials",
            "identity",
            "keyvault",
            "oauth",
            "secret",
            "secrets",
            "token",
            "tokens",
            "vault",
        ],
    ),
    (Role::State, &["cache", "cached", "caches", "caching", "memcached", "redis", "ttl"]),
    (Role::Blob, &["blob", "blobs", "bucket", "buckets", "gcs", "s3"]),
    (
        Role::Document,
        &[
            "collection",
            "collections",
            "cosmos",
            "document",
            "documents",
            "dynamodb",
            "firestore",
            "mongo",
            "mongodb",
        ],
    ),
    (
        Role::Table,
        &[
            "database",
            "databases",
            "mssql",
            "mysql",
            "oracle",
            "postgres",
            "postgresql",
            "relational",
            "sql",
            "sqlite",
        ],
    ),
    (Role::Broadcast, &["socket", "sockets", "websocket", "websockets", "ws"]),
    (
        Role::Monitor,
        &[
            "apm",
            "counter",
            "counters",
            "datadog",
            "elastic",
            "metric",
            "metrics",
            "monitor",
            "monitoring",
            "newrelic",
            "prometheus",
            "span",
            "spans",
            "telemetry",
        ],
    ),
    (
        Role::Schedule,
        &[
            "cron",
            "interval",
            "intervals",
            "periodic",
            "periodically",
            "refresh",
            "refreshed",
            "refreshes",
            "reload",
            "reloaded",
            "reloads",
            "schedule",
            "scheduled",
        ],
    ),
    (
        Role::Delay,
        &["attempts", "backoff", "delay", "delays", "retried", "retries", "retry", "sleep"],
    ),
];

// Paragraphs citing another slice's ids alone are excluded; paragraphs
// citing one of this slice's ids or citing none speak to this slice.
pub fn roles(slice: &Slice) -> BTreeSet<Role> {
    let ids: Vec<&str> =
        slice.requirements.iter().map(|requirement| requirement.id.as_str()).collect();
    let mut spelled = own_words(slice);
    if let Some((_, section)) = section(&slice.design, "APIs and integrations") {
        for paragraph in section.split("\n\n") {
            let cited = cited(paragraph);
            if cited.is_empty() || cited.iter().any(|id| ids.contains(&id.as_str())) {
                spell(paragraph, &mut spelled);
            }
        }
    }
    ROLE_WORDS
        .iter()
        .filter(|(_, words)| words.iter().any(|word| spelled.contains(*word)))
        .map(|(role, _)| *role)
        .collect()
}
