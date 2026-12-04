//! A2A version negotiation and wire projections at the transport boundary.

use a2a_protocol::{ListTasksRequest, TaskPushNotificationConfig, TaskState};
use axum::{
    extract::Query,
    http::{HeaderMap, Uri},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) const VERSION_HEADER: &str = "a2a-version";
pub(crate) const VERSION_NOT_SUPPORTED: i32 = -32009;
pub(crate) const INVALID_PARAMS: i32 = -32602;
pub(crate) const PUSH_NOT_SUPPORTED: i32 = -32003;
pub(crate) const UNSUPPORTED_OPERATION: i32 = -32004;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WireVersion {
    Legacy,
    V1,
}

impl WireVersion {
    pub(crate) fn negotiate(headers: &HeaderMap, uri: &Uri, default: Self) -> Result<Self, ()> {
        let mut versions = headers.get_all(VERSION_HEADER).iter();
        let header = versions
            .next()
            .map(|value| value.to_str().map(str::trim))
            .transpose()
            .map_err(|_| ())?;
        let Query(query) = Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| ())?;
        let mut query_versions = query
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(a2a_protocol::SVC_PARAM_VERSION))
            .map(|(_, value)| value.trim());
        let query_version = query_versions.next();
        if versions.next().is_some() || query_versions.next().is_some() {
            return Err(());
        }
        if let (Some(header), Some(query)) = (header, query_version) {
            if header != query {
                return Err(());
            }
        }
        match header.or(query_version) {
            None | Some("") => Ok(default),
            Some("0.3") => Ok(Self::Legacy),
            Some(a2a_protocol::VERSION) => Ok(Self::V1),
            _ => Err(()),
        }
    }

    pub(crate) fn project_card(self, mut card: Value) -> Value {
        match self {
            Self::V1 => {}
            Self::Legacy => {
                card["url"] = card["supportedInterfaces"][0]["url"].take();
                card["preferredTransport"] =
                    card["supportedInterfaces"][0]["protocolBinding"].take();
                card["protocolVersion"] = json!("0.3");
                card["supportsAuthenticatedExtendedCard"] =
                    card["capabilities"]["extendedAgentCard"].take();
                if let Some(capabilities) = card["capabilities"].as_object_mut() {
                    capabilities.remove("extendedAgentCard");
                }
                if let Some(schemes) = card["securitySchemes"].as_object_mut() {
                    for scheme in schemes.values_mut() {
                        if let Some(mut http) = scheme
                            .get("httpAuthSecurityScheme")
                            .and_then(Value::as_object)
                            .cloned()
                        {
                            http.insert("type".into(), json!("http"));
                            *scheme = Value::Object(http);
                        }
                    }
                }
                if let Some(fields) = card.as_object_mut() {
                    fields.remove("supportedInterfaces");
                    if let Some(Value::Array(requirements)) = fields.remove("securityRequirements")
                    {
                        fields.insert(
                            "security".into(),
                            Value::Array(
                                requirements
                                    .into_iter()
                                    .filter_map(|mut requirement| {
                                        requirement.as_object_mut()?.remove("schemes")
                                    })
                                    .collect(),
                            ),
                        );
                    }
                }
            }
        }
        card
    }
}

pub(crate) type RpcFailure = (i32, String);

fn params_error(message: &str) -> RpcFailure {
    (INVALID_PARAMS, message.to_owned())
}

fn request_params<T>(params: &Value) -> Result<T, RpcFailure>
where
    T: for<'de> Deserialize<'de> + Default,
{
    if params.is_null() {
        return Ok(T::default());
    }
    if !params.is_object() {
        return Err(params_error("Invalid parameters"));
    }
    serde_json::from_value(params.clone()).map_err(|_| params_error("Invalid parameters"))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SendOptions {
    #[serde(default)]
    pub(crate) return_immediately: bool,
    pub(crate) history_length: Option<usize>,
    #[serde(default)]
    pub(crate) task_push_notification_config: Option<TaskPushNotificationConfig>,
}

pub(crate) fn send_options(
    params: &Value,
    push_supported: bool,
) -> Result<SendOptions, RpcFailure> {
    let configuration = &params["configuration"];
    if !push_supported && !configuration["taskPushNotificationConfig"].is_null() {
        return Err((
            PUSH_NOT_SUPPORTED,
            "Push notification is not supported".to_string(),
        ));
    }
    request_params(configuration)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetOptions {
    history_length: Option<usize>,
}

pub(crate) fn get_history_length(params: &Value) -> Result<Option<usize>, RpcFailure> {
    request_params::<GetOptions>(params).map(|opts| opts.history_length)
}

pub(crate) fn project_history(task: &mut Value, limit: Option<usize>) {
    let Some(limit) = limit else { return };
    let Some(fields) = task.as_object_mut() else {
        return;
    };
    if limit == 0 {
        fields.remove("history");
    } else if let Some(history) = fields.get_mut("history").and_then(Value::as_array_mut) {
        history.drain(..history.len().saturating_sub(limit));
    }
}

pub(crate) struct ListOptions {
    context_id: Option<String>,
    status: Option<Value>,
    status_timestamp_after: Option<DateTime<Utc>>,
    page_size: Option<usize>,
    page_token: Option<String>,
    history_length: Option<usize>,
    include_artifacts: bool,
}

impl ListOptions {
    pub(crate) fn parse(params: &Value) -> Result<Self, RpcFailure> {
        let params = if params.is_null() {
            json!({})
        } else {
            params.clone()
        };
        let request: ListTasksRequest =
            serde_json::from_value(params).map_err(|_| params_error("Invalid parameters"))?;
        if request
            .page_size
            .is_some_and(|size| !(1..=100).contains(&size))
        {
            return Err(params_error("pageSize must be between 1 and 100"));
        }
        let history_length = request
            .history_length
            .map(usize::try_from)
            .transpose()
            .map_err(|_| params_error("historyLength must be non-negative"))?;
        let status = request
            .status
            .filter(|status| *status != TaskState::Unspecified)
            .map(|status| serde_json::to_value(status).map_err(|_| params_error("Invalid status")))
            .transpose()?;
        Ok(Self {
            context_id: request.context_id,
            status,
            status_timestamp_after: request.status_timestamp_after,
            page_size: request.page_size.map(|size| size as usize),
            page_token: request.page_token,
            history_length,
            include_artifacts: request.include_artifacts.unwrap_or_default(),
        })
    }

    pub(crate) fn project(self, tasks: Vec<Value>) -> Result<Value, RpcFailure> {
        let mut filtered: Vec<_> = tasks
            .into_iter()
            .filter_map(|task| {
                if self
                    .context_id
                    .as_ref()
                    .is_some_and(|context| task["contextId"].as_str() != Some(context))
                    || self
                        .status
                        .as_ref()
                        .is_some_and(|status| &task["status"]["state"] != status)
                {
                    return None;
                }
                let timestamp = task["status"]["timestamp"]
                    .as_str()
                    .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                    .map(|timestamp| timestamp.with_timezone(&Utc));
                if self
                    .status_timestamp_after
                    .is_some_and(|after| timestamp.is_none_or(|time| time < after))
                {
                    return None;
                }
                Some((timestamp, task))
            })
            .collect();
        filtered.sort_unstable_by(|(left_time, left), (right_time, right)| {
            right_time
                .cmp(left_time)
                .then_with(|| left["id"].as_str().cmp(&right["id"].as_str()))
        });

        let total_size = filtered.len();
        let page_size = self.page_size.unwrap_or(50);
        let start = match self.page_token.as_deref().filter(|token| !token.is_empty()) {
            Some(token) => filtered
                .iter()
                .position(|(_, task)| task["id"].as_str() == Some(token))
                .map(|cursor| cursor + 1)
                .ok_or_else(|| params_error("Invalid pageToken"))?,
            None => 0,
        };
        let end = (start + page_size).min(total_size);
        // The cursor is the final task ID on the returned page, which is
        // already visible to the caller. Resolve it only within the new,
        // authorized and filtered result set on each request.
        let next_page_token = if end < total_size {
            filtered[end - 1].1["id"].as_str().unwrap_or("")
        } else {
            ""
        };
        let next_page_token = next_page_token.to_owned();
        let tasks: Vec<_> = filtered
            .into_iter()
            .skip(start)
            .take(page_size)
            .map(|(_, mut task)| {
                project_history(&mut task, self.history_length);
                if let Some(fields) = task.as_object_mut() {
                    if self.include_artifacts {
                        fields.entry("artifacts").or_insert_with(|| json!([]));
                    } else {
                        fields.remove("artifacts");
                    }
                }
                task
            })
            .collect();
        Ok(json!({
            "tasks": tasks,
            "totalSize": total_size,
            "pageSize": page_size,
            "nextPageToken": next_page_token,
        }))
    }
}
