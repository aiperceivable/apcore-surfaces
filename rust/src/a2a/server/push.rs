//! A2A 1.0 push configuration and delivery.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use a2a_protocol::{
    DeleteTaskPushNotificationConfigRequest, GetTaskPushNotificationConfigRequest,
    ListTaskPushNotificationConfigsRequest, ListTaskPushNotificationConfigsResponse,
    TaskPushNotificationConfig,
};
use axum::http::header::{HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, Url};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Mutex, Semaphore};
use uuid::Uuid;

use super::handlers::{read_task, store_operation, AppState};
use super::wire::{RpcFailure, INVALID_PARAMS, PUSH_NOT_SUPPORTED};
use crate::a2a::storage::{CallContext, PushConfigStore, StoreError};
use crate::a2a::types::StreamEvent;

const NOTIFICATION_TOKEN: &str = "x-a2a-notification-token";
const MEDIA_TYPE: &str = "application/a2a+json";

/// Error configuring webhooks for an A2A server.
#[derive(Debug, thiserror::Error)]
pub enum PushNotificationPolicyError {
    #[error("Push notifications require an allowlist of exact HTTP(S) origins")]
    InvalidOrigins,
    #[error("Could not create the webhook HTTP client: {0}")]
    Client(#[from] reqwest::Error),
}

/// Operator policy enabling A2A 1.0 webhook delivery to exact trusted origins.
///
/// A deployment should trust the configured origins, including their DNS and
/// routing. Request data cannot widen this list or enable redirect following.
#[derive(Clone, Debug)]
pub struct PushNotificationPolicy {
    origins: HashSet<String>,
    client: Client,
}

impl PushNotificationPolicy {
    /// Allow these explicit HTTP or HTTPS origins, with an optional port.
    /// HTTPS is recommended for any remote receiver that handles secrets.
    pub fn new(
        origins: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, PushNotificationPolicyError> {
        let origins: HashSet<_> = origins
            .into_iter()
            .map(|origin| {
                let url = parse_url(origin.as_ref())
                    .filter(|url| url.path() == "/" && url.query().is_none());
                url.map(|url| url.origin().ascii_serialization())
                    .ok_or(PushNotificationPolicyError::InvalidOrigins)
            })
            .collect::<Result<_, _>>()?;
        if origins.is_empty() {
            return Err(PushNotificationPolicyError::InvalidOrigins);
        }
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self { origins, client })
    }

    fn allowed_url(&self, url: &str) -> Result<Url, RpcFailure> {
        parse_url(url)
            .filter(|url| self.origins.contains(&url.origin().ascii_serialization()))
            .ok_or_else(|| invalid("Webhook URL is outside the server's allowed origins"))
    }

    fn destination(&self, config: &TaskPushNotificationConfig) -> Result<Destination, RpcFailure> {
        let url = self.allowed_url(&config.url)?;
        let mut authorization = None;
        if let Some(auth) = &config.authentication {
            HeaderName::from_bytes(auth.scheme.as_bytes())
                .map_err(|_| invalid("Invalid webhook authentication scheme"))?;
            if let Some(credentials) = auth
                .credentials
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                authorization = Some(secret_header(&format!("{} {credentials}", auth.scheme))?);
            }
        }
        let token = config.token.as_deref().map(secret_header).transpose()?;
        Ok(Destination {
            url,
            authorization,
            token,
        })
    }
}

fn parse_url(value: &str) -> Option<Url> {
    if value.len() > 4096
        || value.contains(['\\', '#'])
        || value.bytes().any(|b| b <= b' ' || b == 0x7f)
    {
        return None;
    }
    let (_, address) = value.split_once("://")?;
    let authority = address.split(['/', '?']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

fn secret_header(value: &str) -> Result<HeaderValue, RpcFailure> {
    let mut header =
        HeaderValue::from_str(value).map_err(|_| invalid("Invalid webhook header value"))?;
    header.set_sensitive(true);
    Ok(header)
}

struct Destination {
    url: Url,
    authorization: Option<HeaderValue>,
    token: Option<HeaderValue>,
}

fn invalid(message: &str) -> RpcFailure {
    (INVALID_PARAMS, message.to_owned())
}

fn missing() -> RpcFailure {
    (
        -32001,
        "Task or push notification config not found".to_owned(),
    )
}

fn not_supported() -> RpcFailure {
    (
        PUSH_NOT_SUPPORTED,
        "Push notification is not supported".to_owned(),
    )
}

fn parse<T: DeserializeOwned>(params: &Value) -> Result<T, RpcFailure> {
    serde_json::from_value(params.clone())
        .map_err(|_| invalid("Invalid push notification parameters"))
}

fn serialize(value: impl Serialize) -> Result<Value, RpcFailure> {
    serde_json::to_value(value).map_err(|_| (-32603, "Internal server error".to_owned()))
}

pub(crate) struct PushNotifications {
    policy: PushNotificationPolicy,
    store: Arc<dyn PushConfigStore>,
    update_lock: Mutex<()>,
    available: Arc<Semaphore>,
}

#[derive(Clone, Deserialize, Serialize)]
struct RegisteredConfig {
    generation: Uuid,
    config: TaskPushNotificationConfig,
}

type Configs = BTreeMap<String, RegisteredConfig>;

fn store_key(task_id: &str) -> String {
    format!("a2a-v1:push-configs:{task_id}")
}

impl PushNotifications {
    pub(crate) fn new(policy: PushNotificationPolicy, store: Arc<dyn PushConfigStore>) -> Self {
        Self {
            policy,
            store,
            update_lock: Mutex::new(()),
            available: Arc::new(Semaphore::new(32)),
        }
    }

    pub(super) fn legacy_url(&self, url: &str) -> Result<Url, RpcFailure> {
        self.policy.allowed_url(url)
    }

    pub(super) fn client(&self) -> Client {
        self.policy.client.clone()
    }

    async fn configs(&self, task_id: &str, ctx: &CallContext) -> Result<Configs, StoreError> {
        decode_configs(self.store.get(&store_key(task_id), ctx).await?)
    }

    async fn change(
        &self,
        task_id: &str,
        id: &str,
        config: Option<&TaskPushNotificationConfig>,
        ctx: &CallContext,
    ) -> Result<bool, StoreError> {
        let _guard = self.update_lock.lock().await;
        let key = store_key(task_id);
        loop {
            let expected = self.store.get(&key, ctx).await?;
            let mut configs = decode_configs(expected.clone())?;
            if let Some(config) = config {
                if let Some(existing) = configs.get(id) {
                    return Ok(&existing.config == config);
                }
                configs.insert(
                    id.into(),
                    RegisteredConfig {
                        generation: Uuid::new_v4(),
                        config: config.clone(),
                    },
                );
            } else if configs.remove(id).is_none() {
                return Ok(true);
            }
            let replacement = if configs.is_empty() {
                None
            } else {
                Some(serde_json::to_value(configs).map_err(StoreError::backend)?)
            };
            if self
                .store
                .compare_exchange(&key, expected, replacement, ctx)
                .await?
            {
                return Ok(true);
            }
        }
    }

    async fn enqueue(
        self: &Arc<Self>,
        ctx: CallContext,
        record: RegisteredConfig,
        body: Arc<Value>,
    ) {
        let RegisteredConfig { generation, config } = record;
        let Ok(destination) = self.policy.destination(&config) else {
            return;
        };
        let Ok(permit) = self.available.clone().acquire_owned().await else {
            return;
        };
        let delivery = self.clone();
        tokio::spawn(async move {
            let _permit = permit;
            for retry in [0, 1, 2] {
                if retry != 0 {
                    tokio::time::sleep(Duration::from_secs(retry)).await;
                }
                // A successful deletion also stops retries queued before it.
                let configs = tokio::time::timeout(
                    Duration::from_secs(10),
                    delivery.configs(&config.task_id, &ctx),
                )
                .await;
                if !matches!(configs, Ok(Ok(configs)) if config.id.as_ref().and_then(|id| configs.get(id)).is_some_and(|current| current.generation == generation))
                {
                    return;
                }
                let mut request = delivery
                    .policy
                    .client
                    .post(destination.url.clone())
                    .header(CONTENT_TYPE, MEDIA_TYPE)
                    .json(body.as_ref());
                if let Some(value) = &destination.authorization {
                    request = request.header(AUTHORIZATION, value);
                }
                if let Some(value) = &destination.token {
                    request = request.header(NOTIFICATION_TOKEN, value);
                }
                match request.send().await {
                    Ok(response) if response.status().is_success() => return,
                    Ok(response)
                        if !(response.status().is_server_error()
                            || response.status().as_u16() == 429) =>
                    {
                        break
                    }
                    _ => {}
                }
            }
            tracing::warn!("A2A webhook delivery failed");
        });
    }
}

fn decode_configs(value: Option<Value>) -> Result<Configs, StoreError> {
    value
        .map(serde_json::from_value)
        .transpose()
        .map(|value| value.unwrap_or_default())
        .map_err(|_| StoreError::backend_msg("invalid A2A push config collection"))
}

fn assign_id(config: &mut TaskPushNotificationConfig) {
    if config.id.as_deref().is_none_or(str::is_empty) {
        config.id = Some(Uuid::new_v4().to_string());
    }
}

pub(crate) fn validate_inline(
    state: &AppState,
    config: &Option<TaskPushNotificationConfig>,
) -> Result<(), RpcFailure> {
    if let Some(config) = config {
        let push = state
            .push_notifications
            .as_ref()
            .ok_or_else(not_supported)?;
        if !config.task_id.is_empty() {
            return Err(invalid("Inline webhook taskId must be empty"));
        }
        push.policy.destination(config)?;
    }
    Ok(())
}

pub(crate) async fn store_inline(
    state: &AppState,
    ctx: &CallContext,
    task_id: &str,
    config: &mut TaskPushNotificationConfig,
) -> Result<(), RpcFailure> {
    let push = state
        .push_notifications
        .as_ref()
        .ok_or_else(not_supported)?;
    config.task_id = task_id.to_owned();
    assign_id(config);
    save_config(state, push, config, ctx).await
}

pub(crate) async fn rollback_inline(
    state: &AppState,
    ctx: &CallContext,
    config: &TaskPushNotificationConfig,
) {
    if let (Some(push), Some(id)) = (state.push_notifications.as_ref(), config.id.as_deref()) {
        let _ = store_operation(
            state,
            "roll back inline A2A push config",
            push.change(&config.task_id, id, None, ctx),
        )
        .await;
    }
}

async fn save_config(
    state: &AppState,
    push: &PushNotifications,
    config: &TaskPushNotificationConfig,
    ctx: &CallContext,
) -> Result<(), RpcFailure> {
    let id = config.id.as_deref().expect("registration assigns id");
    if store_operation(
        state,
        "create A2A push config",
        push.change(&config.task_id, id, Some(config), ctx),
    )
    .await?
    {
        Ok(())
    } else {
        Err(invalid("Push notification config ID already exists"))
    }
}

pub(crate) async fn handle_rpc(
    state: &AppState,
    ctx: &CallContext,
    method: &str,
    params: &Value,
) -> Result<Value, RpcFailure> {
    let push = state
        .push_notifications
        .as_ref()
        .ok_or_else(not_supported)?;
    let task_id = params
        .get("taskId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("Missing or invalid parameter: taskId"))?;
    read_task(state, task_id, ctx).await?.ok_or_else(missing)?;
    match method {
        "CreateTaskPushNotificationConfig" => {
            let mut config: TaskPushNotificationConfig = parse(params)?;
            push.policy.destination(&config)?;
            assign_id(&mut config);
            save_config(state, push, &config, ctx).await?;
            serialize(config)
        }
        "GetTaskPushNotificationConfig" => {
            let req: GetTaskPushNotificationConfigRequest = parse(params)?;
            if req.id.is_empty() {
                return Err(invalid("Missing or invalid parameter: id"));
            }
            let mut configs =
                store_operation(state, "read A2A push configs", push.configs(task_id, ctx)).await?;
            serialize(configs.remove(&req.id).ok_or_else(missing)?.config)
        }
        "ListTaskPushNotificationConfigs" => {
            let req: ListTaskPushNotificationConfigsRequest = parse(params)?;
            let page_size = match req.page_size {
                None | Some(0) => 50,
                Some(size) if size > 0 => (size as usize).min(100),
                _ => return Err(invalid("Invalid push config pageSize")),
            };
            let configs =
                store_operation(state, "list A2A push configs", push.configs(task_id, ctx)).await?;
            let start = match req.page_token.filter(|token| !token.is_empty()) {
                Some(token) => configs
                    .keys()
                    .position(|id| id == &token)
                    .map(|index| index + 1)
                    .ok_or_else(|| invalid("Invalid push config pageToken"))?,
                None => 0,
            };
            let more = start + page_size < configs.len();
            let configs: Vec<_> = configs
                .into_values()
                .skip(start)
                .take(page_size)
                .map(|record| record.config)
                .collect();
            let next_page_token = configs
                .last()
                .filter(|_| more)
                .and_then(|config| config.id.clone());
            serialize(ListTaskPushNotificationConfigsResponse {
                configs,
                next_page_token,
            })
        }
        "DeleteTaskPushNotificationConfig" => {
            let req: DeleteTaskPushNotificationConfigRequest = parse(params)?;
            if req.id.is_empty() {
                return Err(invalid("Missing or invalid parameter: id"));
            }
            store_operation(
                state,
                "delete A2A push config",
                push.change(task_id, &req.id, None, ctx),
            )
            .await?;
            Ok(json!({}))
        }
        _ => unreachable!("dispatch only calls this handler for push methods"),
    }
}

pub(crate) async fn notify(
    state: &AppState,
    ctx: &CallContext,
    task_id: &str,
    event: &StreamEvent,
) {
    let Some(push) = &state.push_notifications else {
        return;
    };
    if ctx.scoped_identity().is_some()
        && !matches!(read_task(state, task_id, ctx).await, Ok(Some(_)))
    {
        return;
    }
    let Ok(configs) = store_operation(
        state,
        "read A2A push configs for delivery",
        push.configs(task_id, ctx),
    )
    .await
    else {
        return;
    };
    if configs.is_empty() {
        return;
    }
    let Ok(body) = serialize(event) else { return };
    let body = Arc::new(body);
    for config in configs
        .into_values()
        .filter(|record| record.config.task_id == task_id)
    {
        push.enqueue(ctx.clone(), config, body.clone()).await;
    }
}
