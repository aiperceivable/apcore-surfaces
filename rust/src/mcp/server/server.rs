//! MCPServer — the main MCP server struct.
//!
//! Combines the factory, router, transport, and listener into a single
//! server lifecycle.

use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::mcp::multi_round::{
    has_continuation, invalid_state, is_modern_request, MultiRoundRuntime, Preflight,
};
use crate::mcp::server::types::{
    CallToolResult, InitializationOptions, ReadResourceContents, Resource, ResourceTemplate, Tool,
};

// ---------------------------------------------------------------------------
// TransportKind
// ---------------------------------------------------------------------------

/// The transport protocol used by the MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    /// Standard I/O transport (stdin/stdout).
    Stdio,
    /// Streamable HTTP transport.
    StreamableHttp,
    /// Server-Sent Events transport.
    Sse,
}

/// Error returned when parsing an invalid transport string.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown transport: \"{0}\"")]
pub struct ParseTransportError(String);

impl FromStr for TransportKind {
    type Err = ParseTransportError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "stdio" => Ok(Self::Stdio),
            "streamable-http" => Ok(Self::StreamableHttp),
            "sse" => Ok(Self::Sse),
            _ => Err(ParseTransportError(s.to_string())),
        }
    }
}

impl fmt::Display for TransportKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdio => write!(f, "stdio"),
            Self::StreamableHttp => write!(f, "streamable-http"),
            Self::Sse => write!(f, "sse"),
        }
    }
}

impl TransportKind {
    /// Return the address string for this transport.
    ///
    /// * `Stdio` always returns `"stdio"` (host/port are ignored).
    /// * `StreamableHttp` and `Sse` return `"http://{host}:{port}"`.
    pub fn address(&self, host: &str, port: u16) -> String {
        match self {
            Self::Stdio => "stdio".to_string(),
            Self::StreamableHttp | Self::Sse => format!("http://{}:{}", host, port),
        }
    }
}

// ---------------------------------------------------------------------------
// MCPServerConfig
// ---------------------------------------------------------------------------

/// Configuration for constructing an [`MCPServer`].
///
/// Defaults match the Python `MCPServer.__init__` defaults.
#[derive(Clone)]
pub struct MCPServerConfig {
    /// Transport protocol.
    pub transport: TransportKind,
    /// Bind host for network transports.
    pub host: String,
    /// Bind port for network transports.
    pub port: u16,
    /// Server name advertised in MCP init.
    pub name: String,
    /// Server version string.
    pub version: Option<String>,
    /// Whether to validate tool inputs against their JSON schema.
    pub validate_inputs: bool,
    /// Optional tags to filter which modules are exposed as tools.
    pub tags: Option<Vec<String>>,
    /// Optional prefix to filter which modules are exposed as tools.
    pub prefix: Option<String>,
    /// Whether authentication is required for HTTP transports.
    pub require_auth: bool,
    /// Paths exempt from authentication.
    pub exempt_paths: Option<HashSet<String>>,
    // ---- [M-1] Config-surface alignment with the builder -------------------
    /// Enable pipeline trace mode (responses include strategy/duration/steps).
    pub trace: bool,
    /// Pipeline execution strategy preset (e.g. "standard", "internal").
    pub strategy: Option<String>,
    /// Enable the browser-based Tool Explorer UI (HTTP transports).
    pub explorer: bool,
    /// URL prefix for the explorer.
    pub explorer_prefix: String,
    /// Page title shown in the explorer browser tab and heading.
    pub explorer_title: String,
    /// Optional project name shown in the explorer footer (branding).
    pub explorer_project_name: Option<String>,
    /// Optional project URL linked in the explorer footer (branding).
    pub explorer_project_url: Option<String>,
    /// Allow tool execution from the explorer UI.
    pub allow_execute: bool,
    /// Optional custom output formatter closure (shareable/cloneable variant).
    pub output_formatter: Option<crate::mcp::server::router::SharedOutputFormatter>,
    // NOTE: authenticator and metrics_collector are trait-object fields.
    // They will be added when their trait definitions are available.
    // pub authenticator: Option<Arc<dyn Authenticator>>,
    // pub metrics_collector: Option<Arc<dyn MetricsExporter>>,
}

impl fmt::Debug for MCPServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MCPServerConfig")
            .field("transport", &self.transport)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("name", &self.name)
            .field("version", &self.version)
            .field("validate_inputs", &self.validate_inputs)
            .field("tags", &self.tags)
            .field("prefix", &self.prefix)
            .field("require_auth", &self.require_auth)
            .field("exempt_paths", &self.exempt_paths)
            .field("trace", &self.trace)
            .field("strategy", &self.strategy)
            .field("explorer", &self.explorer)
            .field("explorer_prefix", &self.explorer_prefix)
            .field("explorer_title", &self.explorer_title)
            .field("explorer_project_name", &self.explorer_project_name)
            .field("explorer_project_url", &self.explorer_project_url)
            .field("allow_execute", &self.allow_execute)
            .field(
                "output_formatter",
                &self.output_formatter.as_ref().map(|_| "<closure>"),
            )
            .finish()
    }
}

impl Default for MCPServerConfig {
    fn default() -> Self {
        Self {
            transport: TransportKind::Stdio,
            host: "127.0.0.1".to_string(),
            port: 8000,
            name: "apcore-mcp".to_string(),
            version: None,
            validate_inputs: false,
            tags: None,
            prefix: None,
            require_auth: true,
            exempt_paths: None,
            trace: false,
            strategy: None,
            explorer: false,
            explorer_prefix: "/explorer".to_string(),
            explorer_title: "MCP Tool Explorer".to_string(),
            explorer_project_name: None,
            explorer_project_url: None,
            allow_execute: false,
            output_formatter: None,
        }
    }
}

// ---------------------------------------------------------------------------
// FactoryError
// ---------------------------------------------------------------------------

/// Error type for factory/handler operations.
#[derive(Debug, thiserror::Error)]
pub enum FactoryError {
    #[error("Resource not found: {0}")]
    ResourceNotFound(String),
    #[error("Unsupported URI scheme: {0}")]
    UnsupportedScheme(String),
    /// A user module's id collides with the reserved `__apcore_` namespace
    /// owned by the AsyncTaskBridge meta-tools. This is a fatal startup
    /// configuration error — Python and TypeScript both raise/throw on
    /// this case and crash the server. [A-D-010]
    #[error(
        "Reserved module id: '{0}' (the '__apcore_' prefix is owned by the async task bridge)"
    )]
    ReservedPrefix(String),
    /// The MCP server name supplied to
    /// [`MCPServerFactory::create_server`](super::factory::MCPServerFactory::create_server)
    /// failed validation. The protocol spec requires the name to be a
    /// non-empty string of at most 255 characters. The payload is the
    /// length of the offending name (0 for empty). [D10-002]
    #[error("Invalid server name: length {0} (must be non-empty and at most 255 characters)")]
    InvalidName(usize),
    #[error("{0}")]
    Other(String),
}

// ---------------------------------------------------------------------------
// CallToolHandler
// ---------------------------------------------------------------------------

/// Type alias for the async call_tool handler.
pub type CallToolHandler = Arc<
    dyn Fn(String, Value, Option<Value>) -> Pin<Box<dyn Future<Output = CallToolResult> + Send>>
        + Send
        + Sync,
>;

/// Future returned by a [`ReadResourceHandler`] invocation.
pub type ReadResourceFuture =
    Pin<Box<dyn Future<Output = Result<Vec<ReadResourceContents>, FactoryError>> + Send>>;

/// Type alias for the read_resource handler.
///
/// Async (aiperceivable/apcore-mcp#15(a)): reading a `system.*` resource
/// dispatches through `ExecutionRouter::handle_call`, which is itself async
/// — the same ACL / approval / redaction path a `tools/call` takes. The
/// `docs://` resources this handler also serves need no `await` internally,
/// but the signature is shared, so their implementation just wraps a ready
/// value in `Box::pin(async move { .. })`.
pub type ReadResourceHandler = Arc<dyn Fn(String) -> ReadResourceFuture + Send + Sync>;

// ---------------------------------------------------------------------------
// RegistryOrExecutor
// ---------------------------------------------------------------------------

/// Input to [`MCPServer`]: either a registry or an executor.
///
/// Holds the concrete apcore types. `apcore::Executor`, `apcore::Registry`,
/// and `apcore::Module` are all `pub` in the `apcore` crate (and used
/// directly by the parent `apcore_mcp` module), so the server can depend on
/// them without an `Any` indirection.
#[derive(Clone)]
pub enum RegistryOrExecutor {
    /// A standalone apcore [`Registry`](apcore::registry::registry::Registry).
    Registry(Arc<apcore::registry::registry::Registry>),
    /// A standalone apcore [`Executor`](apcore::executor::Executor), which
    /// owns its own registry.
    Executor(Arc<apcore::executor::Executor>),
}

impl fmt::Debug for RegistryOrExecutor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Registry(_) => f.write_str("RegistryOrExecutor::Registry(..)"),
            Self::Executor(_) => f.write_str("RegistryOrExecutor::Executor(..)"),
        }
    }
}

// ---------------------------------------------------------------------------
// MCPServer
// ---------------------------------------------------------------------------

/// The MCP server. Created by [`MCPServerFactory`](super::factory::MCPServerFactory).
pub struct MCPServer {
    config: MCPServerConfig,

    /// Optional registry-or-executor input. Retained so callers that
    /// construct via [`MCPServer::with_registry_or_executor`] can introspect
    /// the backend; handler wiring is performed by
    /// [`MCPServerFactory`](super::factory::MCPServerFactory).
    registry_or_executor: Option<RegistryOrExecutor>,

    // --- Handler storage ---
    /// Handler for `list_tools` requests.
    pub(crate) list_tools_handler: Option<Arc<dyn Fn() -> Vec<Tool> + Send + Sync>>,
    /// Handler for `call_tool` requests.
    pub(crate) call_tool_handler: Option<CallToolHandler>,
    /// Whether the registered tool handlers include a working approval preview.
    pub(crate) approval_preview: bool,
    /// Handler for `list_resources` requests.
    pub(crate) list_resources_handler: Option<Arc<dyn Fn() -> Vec<Resource> + Send + Sync>>,
    /// Handler for `read_resource` requests.
    pub(crate) read_resource_handler: Option<ReadResourceHandler>,
    pub(crate) resource_access: Option<Arc<dyn Fn(&str) -> bool + Send + Sync>>,
    multi_round: Option<Arc<MultiRoundRuntime>>,
    /// Handler for `resources/templates/list` requests (aiperceivable/
    /// apcore-mcp#15(a)) — parameterized resources such as
    /// `apcore://system.health.module/{module_id}` that a static
    /// [`Resource`] cannot describe.
    pub(crate) list_resource_templates_handler:
        Option<Arc<dyn Fn() -> Vec<ResourceTemplate> + Send + Sync>>,
    /// Registry of live sessions, shared with the [`ExecutionRouter`] that
    /// backs `call_tool_handler`. Populated by
    /// [`MCPServerFactory::register_handlers`]; handed to [`ServerHandler`] so
    /// the transport can register each connection and the router can resolve
    /// it again when a tool call needs to elicit.
    ///
    /// [`ExecutionRouter`]: crate::mcp::server::router::ExecutionRouter
    /// [`MCPServerFactory::register_handlers`]: crate::mcp::server::factory::MCPServerFactory::register_handlers
    pub(crate) session_registry: Option<Arc<crate::mcp::server::session::SessionRegistry>>,

    // --- Lifecycle state ---
    /// Handle for the spawned server task.
    join_handle: Option<JoinHandle<Result<(), Box<dyn std::error::Error + Send + Sync>>>>,
    /// Sender side of the shutdown watch channel.
    shutdown_tx: Option<watch::Sender<bool>>,
}

impl MCPServer {
    /// Install a preflight for MCP 2026-07-28 tool calls and resource reads.
    pub fn set_multi_round(&mut self, config: crate::mcp::MultiRound) {
        self.multi_round = Some(Arc::new(MultiRoundRuntime::new(config)));
    }

    /// Create a new MCP server from a configuration.
    pub fn new(config: MCPServerConfig) -> Self {
        Self {
            config,
            registry_or_executor: None,
            list_tools_handler: None,
            call_tool_handler: None,
            approval_preview: false,
            list_resources_handler: None,
            read_resource_handler: None,
            resource_access: None,
            multi_round: None,
            list_resource_templates_handler: None,
            session_registry: None,
            join_handle: None,
            shutdown_tx: None,
        }
    }

    /// Create a new MCP server from a [`RegistryOrExecutor`] and configuration.
    pub fn with_registry_or_executor(
        registry_or_executor: RegistryOrExecutor,
        config: MCPServerConfig,
    ) -> Self {
        Self {
            config,
            registry_or_executor: Some(registry_or_executor),
            list_tools_handler: None,
            call_tool_handler: None,
            approval_preview: false,
            list_resources_handler: None,
            read_resource_handler: None,
            resource_access: None,
            multi_round: None,
            list_resource_templates_handler: None,
            session_registry: None,
            join_handle: None,
            shutdown_tx: None,
        }
    }

    /// Create a new MCP server with individual parameters (legacy API).
    ///
    /// Prefer [`MCPServer::new`] with [`MCPServerConfig`] for new code.
    pub fn with_params(name: &str, transport: &str, host: &str, port: u16) -> Self {
        let transport_kind = transport
            .parse::<TransportKind>()
            .unwrap_or(TransportKind::Stdio);
        let config = MCPServerConfig {
            name: name.to_string(),
            transport: transport_kind,
            host: host.to_string(),
            port,
            ..Default::default()
        };
        Self::new(config)
    }

    /// Returns the server name.
    pub fn name(&self) -> &str {
        &self.config.name
    }

    /// Returns the transport kind.
    pub fn transport(&self) -> TransportKind {
        self.config.transport
    }

    /// Returns a reference to the server configuration.
    pub fn config(&self) -> &MCPServerConfig {
        &self.config
    }

    /// Returns true if tool handlers have been registered.
    pub fn has_tool_handlers(&self) -> bool {
        self.list_tools_handler.is_some() && self.call_tool_handler.is_some()
    }

    /// Returns true if resource handlers have been registered.
    pub fn has_resource_handlers(&self) -> bool {
        self.list_resources_handler.is_some() && self.read_resource_handler.is_some()
    }

    /// Invoke the list_tools handler if registered.
    pub fn list_tools(&self) -> Option<Vec<Tool>> {
        self.list_tools_handler.as_ref().map(|h| h())
    }

    /// Invoke the call_tool handler if registered.
    pub fn call_tool(
        &self,
        name: String,
        arguments: Value,
        extra: Option<Value>,
    ) -> Option<Pin<Box<dyn Future<Output = CallToolResult> + Send>>> {
        self.call_tool_handler
            .as_ref()
            .map(|h| h(name, arguments, extra))
    }

    /// Invoke the list_resources handler if registered.
    pub fn list_resources(&self) -> Option<Vec<Resource>> {
        self.list_resources_handler.as_ref().map(|h| h())
    }

    /// Invoke the read_resource handler if registered. Returns the future to
    /// `.await` — reading a `system.*` resource dispatches through
    /// `ExecutionRouter::handle_call` (aiperceivable/apcore-mcp#15(a)).
    pub fn read_resource(&self, uri: String) -> Option<ReadResourceFuture> {
        self.read_resource_handler.as_ref().map(|h| h(uri))
    }

    /// Invoke the list_resource_templates handler if registered.
    pub fn list_resource_templates(&self) -> Option<Vec<ResourceTemplate>> {
        self.list_resource_templates_handler.as_ref().map(|h| h())
    }

    /// Returns true if the server task is currently running.
    pub fn is_running(&self) -> bool {
        self.join_handle.is_some()
    }

    /// Returns a reference to the registry-or-executor, if one was provided.
    pub fn registry_or_executor(&self) -> Option<&RegistryOrExecutor> {
        self.registry_or_executor.as_ref()
    }

    /// Start the server (spawns the transport loop).
    ///
    /// This is idempotent: calling `start()` on an already-running server is
    /// a no-op and returns `Ok(())`.
    ///
    /// When tool handlers have been registered (via
    /// [`MCPServerFactory::register_handlers`](super::factory::MCPServerFactory::register_handlers))
    /// the spawned task drives the configured transport
    /// ([`TransportManager`](super::transport::TransportManager)) — stdio,
    /// streamable-HTTP, or SSE — racing the transport future against the
    /// shutdown channel. When no handlers are registered the task simply
    /// awaits shutdown (used by lifecycle tests that exercise start/stop
    /// without a real transport).
    pub async fn start(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Idempotent: already started.
        if self.join_handle.is_some() {
            return Ok(());
        }

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        self.shutdown_tx = Some(shutdown_tx);

        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();

        // Build a transport handler from the registered tool handlers, if any.
        let init_options = super::factory::MCPServerFactory::new().build_init_options(
            self,
            &self.config.name,
            crate::mcp::VERSION,
            None,
        );
        let handler: Option<Arc<dyn crate::mcp::server::transport::McpHandler>> =
            ServerHandler::from_server(self, init_options)
                .map(|h| Arc::new(h) as Arc<dyn crate::mcp::server::transport::McpHandler>);

        let transport = self.config.transport;
        let host = self.config.host.clone();
        let port = self.config.port;

        let handle: JoinHandle<Result<(), Box<dyn std::error::Error + Send + Sync>>> =
            tokio::spawn(async move {
                // Signal that the task has started.
                let _ = started_tx.send(());

                match handler {
                    Some(handler) => {
                        use crate::mcp::server::transport::TransportManager;
                        let tm = Arc::new(TransportManager::new(None));
                        // Race the transport future against the shutdown signal
                        // so `stop()` cleanly tears the server down.
                        tokio::select! {
                            res = Self::run_transport(&tm, handler, transport, &host, port) => {
                                res.map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
                                    Box::new(e)
                                })
                            }
                            _ = shutdown_rx.changed() => Ok(()),
                        }
                    }
                    None => {
                        // No handlers registered — just await shutdown.
                        let _ = shutdown_rx.changed().await;
                        Ok(())
                    }
                }
            });

        self.join_handle = Some(handle);

        // Wait for the spawned task to signal it has started (with timeout).
        tokio::time::timeout(std::time::Duration::from_secs(10), started_rx)
            .await
            .map_err(|_| "server start timed out")?
            .map_err(|_| "server start channel dropped")?;

        Ok(())
    }

    /// Drive the configured transport with the given MCP handler. Mirrors the
    /// transport selection in
    /// [`APCoreMCP::serve_with_options`](crate::mcp::apcore_mcp::APCoreMCP::serve_with_options).
    async fn run_transport(
        tm: &Arc<crate::mcp::server::transport::TransportManager>,
        handler: Arc<dyn crate::mcp::server::transport::McpHandler>,
        transport: TransportKind,
        host: &str,
        port: u16,
    ) -> Result<(), crate::mcp::server::transport::TransportError> {
        match transport {
            TransportKind::Stdio => tm.run_stdio(&*handler).await,
            TransportKind::StreamableHttp => {
                tm.run_streamable_http(handler, host, port, None).await
            }
            #[allow(deprecated)]
            TransportKind::Sse => tm.run_sse(handler, host, port, None).await,
        }
    }

    /// Wait for the server to shut down.
    ///
    /// If the server has not been started, this returns immediately.
    pub async fn wait(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(handle) = self.join_handle.take() {
            handle
                .await
                .map_err(|e| -> Box<dyn std::error::Error> { Box::new(e) })?
                .map_err(|e| -> Box<dyn std::error::Error> { e })?;
        }
        Ok(())
    }

    /// Gracefully stop the server.
    ///
    /// If the server has not been started, this is a no-op.
    pub async fn stop(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(tx) = &self.shutdown_tx {
            let _ = tx.send(true);
        }
        // Wait for the spawned task to finish.
        if let Some(handle) = self.join_handle.take() {
            handle
                .await
                .map_err(|e| -> Box<dyn std::error::Error> { Box::new(e) })?
                .map_err(|e| -> Box<dyn std::error::Error> { e })?;
        }
        self.shutdown_tx = None;
        Ok(())
    }

    /// The address the server is listening on.
    ///
    /// Delegates to [`TransportKind::address`].
    pub fn address(&self) -> String {
        self.config
            .transport
            .address(&self.config.host, self.config.port)
    }
}

// ---------------------------------------------------------------------------
// McpHandler implementation — bridges MCPServer handlers to the transport layer
// ---------------------------------------------------------------------------

/// Wraps the MCPServer's tool handlers so the transport layer can dispatch
/// JSON-RPC messages through them.
pub struct ServerHandler {
    list_tools: Arc<dyn Fn() -> Vec<Tool> + Send + Sync>,
    call_tool: CallToolHandler,
    list_resources: Option<Arc<dyn Fn() -> Vec<Resource> + Send + Sync>>,
    read_resource: Option<ReadResourceHandler>,
    resource_access: Option<Arc<dyn Fn(&str) -> bool + Send + Sync>>,
    multi_round: Option<Arc<MultiRoundRuntime>>,
    list_resource_templates: Option<Arc<dyn Fn() -> Vec<ResourceTemplate> + Send + Sync>>,
    init_options: InitializationOptions,
    /// Optional cancel handler invoked on `notifications/cancelled` with
    /// the session id (or request id, serialised). Used to forward
    /// cancellation to the [`AsyncTaskBridge`].
    #[allow(clippy::type_complexity)]
    cancel_handler: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    /// Live sessions, shared with the router behind `call_tool`. Surfaced to
    /// the transport via [`McpHandler::session_registry`].
    ///
    /// [`McpHandler::session_registry`]: crate::mcp::server::transport::McpHandler::session_registry
    session_registry: Option<Arc<crate::mcp::server::session::SessionRegistry>>,
}

impl ServerHandler {
    /// Build a [`ServerHandler`] from an [`MCPServer`] that has handlers registered.
    ///
    /// Returns `None` if the server has no tool handlers.
    pub fn from_server(server: &MCPServer, init_options: InitializationOptions) -> Option<Self> {
        let list_tools = server.list_tools_handler.clone()?;
        let call_tool = server.call_tool_handler.clone()?;
        Some(Self {
            list_tools,
            call_tool,
            list_resources: server.list_resources_handler.clone(),
            read_resource: server.read_resource_handler.clone(),
            resource_access: server.resource_access.clone(),
            multi_round: server.multi_round.clone(),
            list_resource_templates: server.list_resource_templates_handler.clone(),
            init_options,
            cancel_handler: None,
            session_registry: server.session_registry.clone(),
        })
    }

    /// Install a cancellation handler invoked on `notifications/cancelled`.
    ///
    /// The handler receives the stringified `requestId` from the MCP
    /// cancellation notification (falling back to the `id` field if
    /// absent). Typically forwards to
    /// [`AsyncTaskBridge::cancel_session_tasks`].
    pub fn with_cancel_handler(mut self, handler: Arc<dyn Fn(&str) + Send + Sync>) -> Self {
        self.cancel_handler = Some(handler);
        self
    }
}

/// Internal result type to distinguish success from JSON-RPC errors.
enum RpcResult {
    Success(Value),
    Error { code: i32, message: String },
    Notification, // no response needed
}

impl ServerHandler {
    fn rpc_error(code: i32, message: impl Into<String>) -> RpcResult {
        RpcResult::Error {
            code,
            message: message.into(),
        }
    }

    async fn preflight(
        &self,
        method: &'static str,
        name: &str,
        arguments: &Value,
        params: &Value,
        extra: Option<&Value>,
    ) -> Result<Preflight, rmcp::ErrorData> {
        let resuming = has_continuation(params);
        if let Some(runtime) = self
            .multi_round
            .as_ref()
            .filter(|runtime| runtime.handles(method, name))
        {
            let available = match method {
                "tools/call" => {
                    !name.starts_with(crate::mcp::APCORE_META_TOOL_PREFIX)
                        && (self.list_tools)().iter().any(|tool| tool.name == name)
                }
                "resources/read" => self.resource_access.as_ref().map_or_else(
                    || {
                        self.list_resources
                            .as_ref()
                            .is_some_and(|list| list().iter().any(|resource| resource.uri == name))
                    },
                    |can_read| can_read(name),
                ),
                _ => false,
            };
            if available {
                if !is_modern_request() {
                    return Err(rmcp::ErrorData::invalid_params(
                        "This MCP target requires protocol 2026-07-28 for multi-round input",
                        None,
                    ));
                }
                return runtime
                    .run(method, name.to_owned(), arguments.clone(), params, extra)
                    .await;
            }
        }
        if resuming {
            Err(invalid_state())
        } else {
            Ok(Preflight::Proceed(None))
        }
    }

    fn preflight_error(id: Option<Value>, error: rmcp::ErrorData) -> Option<Value> {
        id.map(|id| serde_json::json!({"jsonrpc": "2.0", "id": id, "error": error}))
    }

    fn has_embedded_approval(name: &str, arguments: &Value) -> bool {
        arguments.get("_approval_token").is_some()
            || (name == crate::mcp::server::async_task_bridge::META_TOOL_SUBMIT
                && arguments
                    .get("arguments")
                    .and_then(|value| value.get("_approval_token"))
                    .is_some())
    }

    /// Record the client's advertised capabilities against the session the
    /// `initialize` request arrived on.
    ///
    fn valid_request_id(value: &Value) -> bool {
        value.is_string() || value.is_i64() || value.is_u64()
    }

    fn request_error(message: &Value) -> Option<(i32, &'static str)> {
        if !message.is_object()
            || message["jsonrpc"] != "2.0"
            || message
                .get("id")
                .is_some_and(|id| !Self::valid_request_id(id))
        {
            return Some((-32600, "Invalid Request: invalid JSON-RPC envelope"));
        }
        if message
            .get("params")
            .is_some_and(|params| !params.is_object())
        {
            return Some((-32602, "Invalid params: expected an object"));
        }
        None
    }

    fn tool_call_extra(params: &Value) -> Option<Value> {
        let mut extra = params.get("_meta")?.clone();
        if let Some(metadata) = extra.as_object_mut() {
            metadata.remove("identity");
            // A wire call contributes a hint only at params._meta.apcore.version.
            // The router also accepts separate SDK extra shapes from in-process callers.
            let version = metadata
                .get_mut("apcore")
                .and_then(Value::as_object_mut)
                .and_then(|apcore| apcore.remove("version"));
            metadata.remove("version_hint");
            metadata.remove("versionHint");
            if let Some(apcore) = metadata
                .get_mut("_meta")
                .and_then(|wrapped| wrapped.get_mut("apcore"))
                .and_then(Value::as_object_mut)
            {
                apcore.remove("version");
            }
            if let Some(version) = version {
                let valid = version.as_str().is_some_and(|hint| {
                    hint.len() <= 64
                        && hint.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || b".-+_~^>=<* ".contains(&byte)
                        })
                });
                if valid {
                    metadata.insert("version_hint".into(), version);
                } else {
                    tracing::debug!("Ignoring invalid APCore wire version hint");
                }
            }
        }
        Some(extra)
    }

    fn negotiated_protocol(message: &Value) -> &'static str {
        match message["params"]["protocolVersion"].as_str() {
            Some("2024-11-05") => "2024-11-05",
            Some("2025-03-26") => "2025-03-26",
            _ => "2025-06-18",
        }
    }

    fn supports_structured_results(&self, message: &Value) -> bool {
        if matches!(
            message["params"]["_meta"]["mcpProtocolVersion"].as_str(),
            Some("2025-06-18" | "2026-07-28")
        ) {
            return true;
        }
        message["params"]["_meta"]["sessionId"]
            .as_str()
            .and_then(|id| self.session_registry.as_ref()?.get(id))
            .is_some_and(|session| session.supports_structured_results())
    }

    /// MCP declares client capabilities exactly once, in `initialize`, and a
    /// server must not send `elicitation/create` to a client that never
    /// advertised `elicitation`. The declaration is therefore remembered per
    /// connection, keyed by the session id the transport stamped onto the
    /// message. A session that is never told stays at "unsupported", which is
    /// the safe direction: an approval that cannot be prompted for is denied
    /// rather than left hanging on an answer that will not come.
    ///
    /// Silently a no-op when any link is missing — no registry (a handler
    /// without a server-to-client half), no session id (a transport that does
    /// not stamp one), or no live session under that id.
    fn record_client_capabilities(&self, message: &Value) {
        let Some(registry) = self.session_registry.as_ref() else {
            return;
        };
        let Some(params) = message.get("params") else {
            return;
        };
        let Some(session_id) = params
            .get("_meta")
            .and_then(|meta| meta.get("sessionId"))
            .and_then(|v| v.as_str())
        else {
            return;
        };
        let Some(session) = registry.get(session_id) else {
            return;
        };
        session.set_structured_results(Self::negotiated_protocol(message) == "2025-06-18");
        session.set_client_capabilities(
            params
                .get("capabilities")
                .cloned()
                .unwrap_or_else(|| Value::Object(Default::default())),
        );
    }
}

#[async_trait::async_trait]
impl crate::mcp::server::transport::McpHandler for ServerHandler {
    fn initialization_options(&self) -> Option<InitializationOptions> {
        Some(self.init_options.clone())
    }

    fn session_registry(&self) -> Option<Arc<crate::mcp::server::session::SessionRegistry>> {
        self.session_registry.clone()
    }

    fn supports_multi_round(&self) -> bool {
        self.multi_round.is_some()
    }

    async fn handle_message(&self, message: Value) -> Option<Value> {
        let id = message.get("id").cloned();
        if let Some((code, error)) = Self::request_error(&message) {
            if id.is_none() && message["jsonrpc"] == "2.0" && message["method"].is_string() {
                return None;
            }
            let response_id = id.filter(Self::valid_request_id).unwrap_or(Value::Null);
            return Self::wrap_response(Some(response_id), Self::rpc_error(code, error));
        }

        // Extract method — missing or non-string is an invalid request.
        let method =
            match message.get("method").and_then(|v| v.as_str()) {
                Some(m) => m.to_string(),
                None => {
                    // Request (has id) without method → -32600 Invalid Request.
                    // No id + no method → malformed notification, drop silently.
                    return id.map(|id| serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32600, "message": "Invalid Request: missing 'method'" }
                }));
                }
            };

        let result = match method.as_str() {
            "initialize" => {
                self.record_client_capabilities(&message);
                let mut capabilities = serde_json::json!({
                    "tools": { "listChanged": true },
                    "resources": { "listChanged": false }
                });
                // Advertise the enabled discovery extensions. Their presence
                // has no effect on a client's access to resources or tools.
                if let Some(ref extensions) = self.init_options.capabilities.extensions {
                    capabilities["extensions"] = extensions.clone();
                }
                RpcResult::Success(serde_json::json!({
                "capabilities": capabilities,
                "serverInfo": {
                    "name": self.init_options.server_name,
                    "version": self.init_options.server_version
                },
                "protocolVersion": Self::negotiated_protocol(&message)
                }))
            }
            "tools/list" => {
                let tools = (self.list_tools)();
                let structured = self.supports_structured_results(&message);
                let tools_json: Vec<Value> = tools
                    .iter()
                    .map(|tool| {
                        let mut value = serde_json::to_value(tool).unwrap_or_default();
                        if !structured {
                            if let Some(object) = value.as_object_mut() {
                                object.remove("outputSchema");
                            }
                        }
                        value
                    })
                    .collect();
                RpcResult::Success(serde_json::json!({ "tools": tools_json }))
            }
            "tools/call" => {
                let params = match message.get("params") {
                    Some(p) => p,
                    None => {
                        return Self::wrap_response(
                            id,
                            ServerHandler::rpc_error(-32602, "Invalid params: missing 'params'"),
                        );
                    }
                };
                let name = match params.get("name").and_then(|v| v.as_str()) {
                    Some(n) => n.to_string(),
                    None => {
                        return Self::wrap_response(
                            id,
                            ServerHandler::rpc_error(
                                -32602,
                                "Invalid params: missing 'name' in params",
                            ),
                        );
                    }
                };
                let mut arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or(Value::Object(Default::default()));
                if Self::has_embedded_approval(&name, &arguments) {
                    return Self::wrap_response(
                        id,
                        Self::rpc_error(-32602, "Approval credentials belong in request metadata"),
                    );
                }
                let extra = Self::tool_call_extra(params);
                match self
                    .preflight("tools/call", &name, &arguments, params, extra.as_ref())
                    .await
                {
                    Ok(Preflight::Proceed(replacement)) => {
                        if let Some(replacement) = replacement {
                            arguments = replacement;
                        }
                    }
                    Ok(Preflight::InputRequired(result)) => {
                        return Self::wrap_response(id, RpcResult::Success(result));
                    }
                    Err(error) => return Self::preflight_error(id, error),
                }
                if Self::has_embedded_approval(&name, &arguments) {
                    return Self::wrap_response(
                        id,
                        Self::rpc_error(-32602, "Approval credentials belong in request metadata"),
                    );
                }
                let mut call_result = (self.call_tool)(name, arguments, extra).await;
                if !self.supports_structured_results(&message) {
                    call_result.structured_content = None;
                    call_result.resource_links.clear();
                }
                RpcResult::Success(call_result.to_wire())
            }
            "resources/list" => {
                if let Some(ref handler) = self.list_resources {
                    let resources = handler();
                    let resources_json: Vec<Value> = resources
                        .iter()
                        .map(|r| {
                            serde_json::json!({
                                "uri": r.uri,
                                "name": r.name,
                                "mimeType": r.mime_type
                            })
                        })
                        .collect();
                    RpcResult::Success(serde_json::json!({ "resources": resources_json }))
                } else {
                    RpcResult::Success(serde_json::json!({ "resources": [] }))
                }
            }
            "resources/read" => {
                let params = match message.get("params") {
                    Some(p) => p,
                    None => {
                        return Self::wrap_response(
                            id,
                            ServerHandler::rpc_error(-32602, "Invalid params: missing 'params'"),
                        );
                    }
                };
                let uri = match params.get("uri").and_then(|v| v.as_str()) {
                    Some(u) => u.to_string(),
                    None => {
                        return Self::wrap_response(
                            id,
                            ServerHandler::rpc_error(
                                -32602,
                                "Invalid params: missing 'uri' in params",
                            ),
                        );
                    }
                };
                let extra = Self::tool_call_extra(params);
                match self
                    .preflight(
                        "resources/read",
                        &uri,
                        &serde_json::json!({}),
                        params,
                        extra.as_ref(),
                    )
                    .await
                {
                    Ok(Preflight::Proceed(_)) => {}
                    Ok(Preflight::InputRequired(result)) => {
                        return Self::wrap_response(id, RpcResult::Success(result));
                    }
                    Err(error) => return Self::preflight_error(id, error),
                }
                if let Some(ref handler) = self.read_resource {
                    match handler(uri.clone()).await {
                        Ok(contents) => {
                            let contents_json: Vec<Value> = contents.iter().map(|content| {
                                if is_modern_request() && content.artifact_uri.is_none() {
                                    serde_json::json!({"uri": uri, "text": content.content, "mimeType": content.mime_type})
                                } else {
                                    content.to_wire()
                                }
                            }).collect();
                            RpcResult::Success(serde_json::json!({ "contents": contents_json }))
                        }
                        Err(e) => ServerHandler::rpc_error(-32602, e.to_string()),
                    }
                } else {
                    ServerHandler::rpc_error(-32601, "resources not supported")
                }
            }
            "resources/templates/list" => {
                if let Some(ref handler) = self.list_resource_templates {
                    let templates = handler();
                    let templates_json: Vec<Value> = templates
                        .iter()
                        .map(|t| {
                            serde_json::json!({
                                "uriTemplate": t.uri_template,
                                "name": t.name,
                                "mimeType": t.mime_type
                            })
                        })
                        .collect();
                    RpcResult::Success(serde_json::json!({ "resourceTemplates": templates_json }))
                } else {
                    RpcResult::Success(serde_json::json!({ "resourceTemplates": [] }))
                }
            }
            "notifications/initialized" => RpcResult::Notification,
            "notifications/cancelled" => {
                // Forward the cancellation to the async-task bridge if a
                // handler is installed. MCP cancellation notifications
                // carry the in-flight `requestId` in `params.requestId`
                // (MCP spec 2025-03-26). We stringify it so the handler
                // can treat it as an opaque session/task key.
                //
                // This key is caller-supplied, so it is only safe because
                // session keys are not: the SSE transport overwrites
                // `params._meta.sessionId` with its own 122-bit random uuid
                // before dispatch (`transport::stamp_session_id`), so a
                // caller cannot name another connection's session here.
                if let Some(h) = &self.cancel_handler {
                    let key = message
                        .get("params")
                        .and_then(|p| p.get("requestId"))
                        .map(|v| match v {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        })
                        .or_else(|| message.get("id").map(|v| v.to_string()))
                        .unwrap_or_default();
                    h(&key);
                }
                RpcResult::Notification
            }
            _ => ServerHandler::rpc_error(-32601, format!("unknown method: {method}")),
        };

        Self::wrap_response(id, result)
    }
}

impl ServerHandler {
    /// Wrap an `RpcResult` into a JSON-RPC 2.0 response envelope.
    fn wrap_response(id: Option<Value>, result: RpcResult) -> Option<Value> {
        match result {
            RpcResult::Notification => None,
            RpcResult::Success(val) => {
                id.map(|id| serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": val }))
            }
            RpcResult::Error { code, message } => id.map(|id| {
                serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": code, "message": message }
                })
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
