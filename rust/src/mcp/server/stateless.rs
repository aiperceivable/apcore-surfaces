//! MCP 2026-07-28 transport support. The SDK handles the Streamable HTTP
//! lifecycle and routing headers, and supplies the wire types used by stdio.

use std::{borrow::Cow, sync::Arc};

use axum::{
    extract::{Request, State},
    http::{header::HOST, uri::Authority},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rmcp::{
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ClientJsonRpcMessage,
        ClientRequest, DiscoverResult, ErrorData, GetMeta, Implementation, InitializeResultMethod,
        InputRequiredResult, ListResourceTemplatesResult, ListResourcesResult, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ReadResourceRequestParams, ReadResourceResponse,
        ReadResourceResult, RequestId, ResultType, ServerCapabilities, ServerConfig,
        ServerJsonRpcMessage, ServerResult,
    },
    service::{RequestContext, RoleServer},
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    },
    ServerHandler,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use tower::Service;

use super::transport::{stamp_stateless_protocol, McpHandler};
use crate::mcp::auth::middleware::AUTH_IDENTITY;
use crate::mcp::multi_round::{invalid_state, MODERN_MCP_REQUEST};

const VERSION: ProtocolVersion = ProtocolVersion::V_2026_07_28;

pub(super) async fn dispatch(
    State(handler): State<Arc<dyn McpHandler>>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let latest = headers
        .get_all("mcp-protocol-version")
        .iter()
        .any(|version| version.as_bytes() == VERSION.as_str().as_bytes());
    // This routing header also identifies a modern request with a missing
    // or unsupported version so the SDK can return a negotiation error.
    if !latest && !headers.contains_key("mcp-method") {
        return next.run(request).await;
    }

    let bridge = Bridge {
        handler,
        identity: AUTH_IDENTITY.try_with(Clone::clone).ok().flatten(),
    };
    let authority = headers
        .get(HOST)
        .and_then(|host| host.to_str().ok())
        .and_then(|host| host.parse::<Authority>().ok())
        .or_else(|| request.uri().authority().cloned());
    // The SDK independently validates the authority against its Host policy.
    // Allow browser requests only from the same validated authority.
    let origins = authority.into_iter().flat_map(|authority| {
        let host = authority.host();
        // Portless SDK entries match all ports. Include the exact port even
        // when the authority omits its scheme's default port.
        let port = authority.port_u16();
        [
            format!("http://{host}:{}", port.unwrap_or(80)),
            format!("https://{host}:{}", port.unwrap_or(443)),
        ]
    });
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .enforce_origin_validation()
        .with_allowed_origins(origins)
        .with_stateless_protocol_metadata_required(true);
    let mut service = StreamableHttpService::new(
        move || Ok(bridge.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    match service.call(request).await {
        Ok(response) => response.into_response(),
        Err(error) => match error {},
    }
}

#[derive(Clone)]
struct Bridge {
    handler: Arc<dyn McpHandler>,
    identity: Option<apcore::Identity>,
}

impl Bridge {
    async fn invoke<T: DeserializeOwned>(
        &self,
        method: &str,
        request: impl Serialize,
        context: RequestContext<RoleServer>,
    ) -> Result<T, ErrorData> {
        let mut params = serde_json::to_value(request)
            .map_err(|_| ErrorData::internal_error("Could not decode request parameters", None))?;
        if params.is_null() {
            params = json!({});
        }
        params["_meta"] = serde_json::to_value(&context.meta)
            .map_err(|_| ErrorData::internal_error("Could not decode request metadata", None))?;
        let mut message =
            json!({"jsonrpc":"2.0", "id":context.id, "method":method, "params":params});
        stamp_stateless_protocol(&mut message, VERSION.as_str());
        let mut response = AUTH_IDENTITY
            .scope(
                self.identity.clone(),
                MODERN_MCP_REQUEST.scope(true, self.handler.handle_message(message)),
            )
            .await
            .ok_or_else(|| {
                ErrorData::internal_error("No response from the APCore handler", None)
            })?;
        if let Some(error) = response.get_mut("error") {
            return Err(serde_json::from_value(error.take())
                .unwrap_or_else(|_| ErrorData::internal_error("APCore request failed", None)));
        }
        decode(response["result"].take())
    }
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, ErrorData> {
    serde_json::from_value(value)
        .map_err(|_| ErrorData::internal_error("Invalid APCore response", None))
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        server_info(self.handler.as_ref())
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[VERSION])
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.invoke("tools/list", request, context).await
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        reject_unsupported_resume(
            self.handler.as_ref(),
            request.input_responses.is_some() || request.request_state.is_some(),
        )?;
        let response: Value = self.invoke("tools/call", request, context).await?;
        if response["resultType"] == "input_required" {
            return decode::<InputRequiredResult>(response).map(Into::into);
        }
        let mut result: CallToolResult = decode(response)?;
        result.result_type = Some(ResultType::COMPLETE);
        Ok(result.into())
    }

    async fn list_resources(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        self.invoke("resources/list", request, context).await
    }

    async fn list_resource_templates(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        self.invoke("resources/templates/list", request, context)
            .await
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        reject_unsupported_resume(
            self.handler.as_ref(),
            request.input_responses.is_some() || request.request_state.is_some(),
        )?;
        let response: Value = self.invoke("resources/read", request, context).await?;
        if response["resultType"] == "input_required" {
            return decode::<InputRequiredResult>(response).map(Into::into);
        }
        let mut result: ReadResourceResult = decode(response)?;
        result.result_type = Some(ResultType::COMPLETE);
        Ok(result.into())
    }
}

fn server_info(handler: &dyn McpHandler) -> ServerConfig {
    let mut capabilities = ServerCapabilities::builder()
        .enable_tools()
        .enable_resources()
        .build();
    let server_info = handler
        .initialization_options()
        .map(|options| {
            if let Some(extensions) = options.capabilities.extensions {
                capabilities.extensions = serde_json::from_value(extensions).ok();
            }
            Implementation::new(options.server_name, options.server_version)
        })
        .unwrap_or_else(|| Implementation::new("apcore-mcp", env!("CARGO_PKG_VERSION")));
    ServerConfig::new(capabilities).with_server_info(server_info)
}

fn reject_unsupported_resume(handler: &dyn McpHandler, replay: bool) -> Result<(), ErrorData> {
    if replay && !handler.supports_multi_round() {
        return Err(invalid_state());
    }
    Ok(())
}

#[derive(Default, PartialEq)]
pub(super) enum StdioMode {
    #[default]
    Probing,
    Legacy,
    Stateless,
}

pub(super) enum StdioRequest {
    Legacy,
    Reply(Value),
    Dispatch { complete: bool },
    Ignore,
}

impl StdioMode {
    pub(super) fn route(&mut self, message: &mut Value, handler: &dyn McpHandler) -> StdioRequest {
        let method = message["method"].as_str();
        let discover = method == Some("server/discover");
        let inline_version = message["params"]["_meta"]
            .get("io.modelcontextprotocol/protocolVersion")
            .is_some();
        if *self == Self::Legacy || (*self == Self::Probing && !discover && !inline_version) {
            if method.is_some_and(|method| method != "ping") {
                *self = Self::Legacy;
            }
            return StdioRequest::Legacy;
        }

        let request = match serde_json::from_value::<ClientJsonRpcMessage>(message.clone()) {
            Ok(ClientJsonRpcMessage::Request(request)) => request,
            Ok(ClientJsonRpcMessage::Notification(_))
                if method == Some("notifications/cancelled") =>
            {
                return StdioRequest::Dispatch { complete: false };
            }
            _ => {
                let Some(id) = message.get("id") else {
                    return StdioRequest::Ignore;
                };
                let id = serde_json::from_value::<RequestId>(id.clone()).ok();
                return stdio_reply(ServerJsonRpcMessage::error(
                    ErrorData::invalid_params("Invalid stateless request", None),
                    id,
                ));
            }
        };
        let rpc_error =
            |error| stdio_reply(ServerJsonRpcMessage::error(error, Some(request.id.clone())));
        let meta = request.request.get_meta();
        let missing = meta.missing_required_keys(&VERSION);
        if !missing.is_empty() {
            return rpc_error(ErrorData::invalid_params(
                format!(
                    "Missing or malformed request metadata: {}",
                    missing.join(", ")
                ),
                None,
            ));
        }
        if discover {
            let result = DiscoverResult::from_server_info(vec![VERSION], server_info(handler));
            return stdio_reply(ServerJsonRpcMessage::response(
                ServerResult::DiscoverResult(result),
                request.id,
            ));
        }
        if let Some(version) = meta
            .protocol_version()
            .filter(|version| version != &VERSION)
        {
            return rpc_error(ErrorData::unsupported_protocol_version(version, &[VERSION]));
        }
        *self = Self::Stateless;
        if matches!(request.request, ClientRequest::InitializeRequest(_)) {
            return rpc_error(ErrorData::method_not_found::<InitializeResultMethod>());
        }
        let complete = matches!(method, Some("tools/call" | "resources/read"));
        let params = &message["params"];
        let replay =
            complete && (!params["requestState"].is_null() || !params["inputResponses"].is_null());
        if let Err(error) = reject_unsupported_resume(handler, replay) {
            return rpc_error(error);
        }
        stamp_stateless_protocol(message, VERSION.as_str());
        StdioRequest::Dispatch { complete }
    }
}

fn stdio_reply(response: ServerJsonRpcMessage) -> StdioRequest {
    StdioRequest::Reply(serde_json::to_value(response).expect("MCP reply is serializable"))
}
