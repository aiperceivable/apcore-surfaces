//! A2A version negotiation and wire projections at the transport boundary.

use axum::http::HeaderMap;
use chrono::{DateTime, FixedOffset};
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
    pub(crate) fn negotiate(headers: &HeaderMap, default: Self) -> Result<Self, ()> {
        let versions = headers.get_all(VERSION_HEADER);
        let mut versions = versions.iter();
        match (versions.next(), versions.next()) {
            (None, _) => Ok(default),
            (Some(value), None) => match value.to_str().map(str::trim) {
                Ok("") => Ok(default),
                Ok("0.3") => Ok(Self::Legacy),
                Ok("1.0") => Ok(Self::V1),
                _ => Err(()),
            },
            (Some(_), Some(_)) => Err(()),
        }
    }

    pub(crate) fn project_card(self, mut card: Value) -> Value {
        match self {
            Self::V1 => {
                card["capabilities"]["streaming"] = json!(false);
                card["capabilities"]["pushNotifications"] = json!(false);
            }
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
}

pub(crate) fn send_options(params: &Value) -> Result<SendOptions, RpcFailure> {
    let configuration = &params["configuration"];
    let options = request_params(configuration)?;
    if !configuration["taskPushNotificationConfig"].is_null() {
        return Err((
            PUSH_NOT_SUPPORTED,
            "Push notification is not supported".to_string(),
        ));
    }
    Ok(options)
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

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListOptions {
    context_id: Option<String>,
    status: Option<String>,
    status_timestamp_after: Option<DateTime<FixedOffset>>,
    page_size: Option<usize>,
    page_token: Option<String>,
    history_length: Option<usize>,
    #[serde(default)]
    include_artifacts: bool,
}

impl ListOptions {
    pub(crate) fn parse(params: &Value) -> Result<Self, RpcFailure> {
        let mut options: Self = request_params(params)?;
        if matches!(options.status.as_deref(), Some("TASK_STATE_UNSPECIFIED")) {
            options.status = None;
        }
        if let Some(status) = options.status.as_deref() {
            if !matches!(
                status,
                "TASK_STATE_SUBMITTED"
                    | "TASK_STATE_WORKING"
                    | "TASK_STATE_COMPLETED"
                    | "TASK_STATE_FAILED"
                    | "TASK_STATE_CANCELED"
                    | "TASK_STATE_INPUT_REQUIRED"
                    | "TASK_STATE_REJECTED"
                    | "TASK_STATE_AUTH_REQUIRED"
            ) {
                return Err(params_error("Invalid status"));
            }
        }
        if let Some(size) = options.page_size {
            if !(1..=100).contains(&size) {
                return Err(params_error("pageSize must be between 1 and 100"));
            }
        }
        Ok(options)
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
                        .is_some_and(|status| task["status"]["state"].as_str() != Some(status))
                {
                    return None;
                }
                let timestamp = task["status"]["timestamp"]
                    .as_str()
                    .and_then(|value| DateTime::parse_from_rfc3339(value).ok());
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
