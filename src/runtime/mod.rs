pub mod actions;
pub mod bindings;
pub mod breakpoints;
pub mod core;
pub mod event;
pub mod focus;
mod help;
pub mod identity;
pub mod ids;
pub mod layers;
mod logging;
pub mod mouse;
pub mod normalize;
pub mod os_work;
pub mod props;
pub mod renderer;
pub mod resolved;
pub mod runner;
pub mod salsa_driver;
pub mod state;
pub mod surfaces;
pub mod widget_adapter;

pub use actions::{
    ActionCall, ActionContinuation, ActionExecutionContext, ActionOutcome, ActionRegistry,
    ActionTarget, EventBinding, PendingTimer,
};
pub use bindings::{BindingSet, ValueBinding};
pub use breakpoints::{Breakpoint, BreakpointSet};
pub use core::RuntimeCore;
pub use event::{
    EventPhase, EventRoute, EventRouter, InternalEvent, KeyPhase, MouseEventKind, NamedEvent,
    RawEvent, RuntimeEvent,
};
pub use focus::{
    FocusGroup, FocusLifecycleEvent, FocusLifecycleKind, FocusManager, FocusNode, FocusRequest,
    FocusTransition, FocusTree, TrapActivation,
};
pub use identity::{
    IdentitySite, IdentitySiteKind, OccurrenceHandle, SchemaIdentityIndex, prepare_schema_identity,
};
pub use ids::{IdIndex, NodeId, NodeMeta};
pub use layers::{Layer, LayerId, LayerStack, SurfaceOrder};
pub use mouse::{MouseArea, MouseHit, MouseRouteState};
pub use normalize::{
    NoTemplateExpansion, TemplateExpansionHook, normalize_structural_schema,
    normalize_structural_schema_with_hook,
};
pub use props::RuntimePropOverlayStore;
pub use renderer::{render_runtime_to_buffer, render_schema_layers_to_buffer};
pub use resolved::{
    ResolvedPlacementKind, ResolvedSchemaNode, ResolvedSchemaRoot, ResolvedSchemaTree,
};
pub use runner::{run_runtime_terminal, run_runtime_with_terminal};
pub use salsa_driver::{SalsaRuntimeEvent, SalsaRuntimeHost};
pub use state::{RuntimePath, RuntimeSpace, RuntimeState};
pub use surfaces::{ActiveSurface, SurfaceRuntime};
pub use widget_adapter::{
    AdapterKey, AdapterKeyEvent, AdapterModifiers, AdapterOutcome, RuntimeWidgetAdapter,
};
