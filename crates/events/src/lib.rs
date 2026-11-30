// SPDX-License-Identifier: Apache-2.0

//! Domain events: a transactional outbox written in the same transaction as the state change,
//! delivery to in-process subscribers, the CloudStack `event` and `alert` tables, and external
//! sinks (Kafka, RabbitMQ, webhooks).
