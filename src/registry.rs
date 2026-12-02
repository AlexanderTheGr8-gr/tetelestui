//! Dynamic schema-element registry and persistent native-state storage.
//!
//! Registrations are authoritative for canonical schema elements and their
//! explicit-origin aliases. The legacy renderer remains a compatibility path
//! for historical names until the project-wide Phase 18 cleanup.

use std::{
    any::Any,
    collections::{BTreeMap, HashMap},
    fmt,
    marker::PhantomData,
    sync::Arc,
};

use anyhow::{Context, Result, anyhow, bail};
use rat_cursor::HasScreenCursor;
use ratatui::{Frame, buffer::Buffer, crossterm::event::Event as CrosstermEvent, layout::Rect};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    builders::{
        advanced_table, barchart, calendar, canvas, chart, clear, fill, gauge, line, list, logo,
        mascot, paragraph, rat_widget_button, rat_widget_calendar, rat_widget_checkbox,
        rat_widget_choice, rat_widget_clipper, rat_widget_combobox, rat_widget_date_input,
        rat_widget_dialog_frame, rat_widget_file_dialog, rat_widget_form, rat_widget_hover,
        rat_widget_line_number, rat_widget_list, rat_widget_menu, rat_widget_msgdialog,
        rat_widget_number_input, rat_widget_paired, rat_widget_paragraph, rat_widget_popup,
        rat_widget_radio, rat_widget_shadow, rat_widget_slider, rat_widget_splitter,
        rat_widget_statusline, rat_widget_statusline_stacked, rat_widget_tabbed, rat_widget_table,
        rat_widget_text_input, rat_widget_text_input_mask, rat_widget_textarea, rat_widget_toolbar,
        rat_widget_view, scrollbar, span, sparkline, structural, table, tabs,
    },
    schema::SchemaNode,
};

/// Result of one registered upstream event handler.
///
/// Named-event translation is intentionally not forced into this phase. The
/// event callback already preserves the important rat-event distinction:
/// Continue = unconsumed, Unchanged = consumed/no repaint, Changed = consumed
/// and repaint-worthy. Phase 8 attaches the open-ended NamedEvent pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SchemaElementEventOutcome {
    Continue,
    Unchanged,
    Changed,
}

impl SchemaElementEventOutcome {
    pub fn consumed(self) -> bool {
        !matches!(self, Self::Continue)
    }

    pub fn changed(self) -> bool {
        matches!(self, Self::Changed)
    }
}

impl From<rat_widget::event::Outcome> for SchemaElementEventOutcome {
    fn from(value: rat_widget::event::Outcome) -> Self {
        match value {
            rat_widget::event::Outcome::Continue => Self::Continue,
            rat_widget::event::Outcome::Unchanged => Self::Unchanged,
            rat_widget::event::Outcome::Changed => Self::Changed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SchemaElementNamedEvent {
    pub name: String,
    pub payload: Value,
}

impl SchemaElementNamedEvent {
    pub fn new(name: impl Into<String>, payload: Value) -> Self {
        Self {
            name: name.into(),
            payload,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SchemaElementEventResult {
    pub outcome: SchemaElementEventOutcome,
    pub named: Vec<SchemaElementNamedEvent>,
    /// Optional value produced by an upstream outcome and written through the
    /// ordinary Tetelestui binding path. This is useful for result-producing
    /// widgets such as FileDialog without introducing widget-specific runtime storage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind_value: Option<Value>,
}

impl SchemaElementEventResult {
    pub fn plain(outcome: SchemaElementEventOutcome) -> Self {
        Self {
            outcome,
            named: Vec::new(),
            bind_value: None,
        }
    }
}

/// Runtime-visible capability summary used for diagnostics/introspection.
/// Callback presence is still the actual runtime capability.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SchemaElementCapabilities {
    pub stateful: bool,
    pub render: bool,
    pub state_patch: bool,
    pub state_projection: bool,
    pub bind_value: bool,
    pub focus_projection: bool,
    pub focus_navigation: bool,
    pub screen_cursor: bool,
    pub event_handler: bool,
    pub children_layout: bool,
    pub children_after_render: bool,
    pub active_children: bool,
    pub surfaces: bool,
    pub special_children_render: bool,
    pub relocation: bool,
}

type StateFactory = Arc<dyn Fn(&Value) -> Result<Box<dyn Any>> + Send + Sync>;
type RenderCallback =
    Arc<dyn Fn(Rect, &mut Buffer, &Value, Option<&mut dyn Any>) -> Result<()> + Send + Sync>;
type StatePatchCallback = Arc<dyn Fn(&mut dyn Any, &Value) -> Result<()> + Send + Sync>;
type StateProjectionCallback = Arc<dyn Fn(&dyn Any) -> Result<Value> + Send + Sync>;
type ReadValueCallback = Arc<dyn Fn(&dyn Any) -> Result<Value> + Send + Sync>;
type WriteValueCallback = Arc<dyn Fn(&mut dyn Any, &Value) -> Result<bool> + Send + Sync>;
type SetFocusCallback = Arc<dyn Fn(&mut dyn Any, bool) -> Result<()> + Send + Sync>;
type ScreenCursorCallback = Arc<dyn Fn(&dyn Any) -> Result<Option<(u16, u16)>> + Send + Sync>;
type EventCallback = Arc<
    dyn Fn(&mut dyn Any, bool, &CrosstermEvent) -> Result<SchemaElementEventResult> + Send + Sync,
>;
type ChildrenLayoutCallback = Arc<
    dyn Fn(Rect, &mut Buffer, &Value, &[Value], Option<&mut dyn Any>) -> Result<Vec<Rect>>
        + Send
        + Sync,
>;
type ChildrenAfterRenderCallback =
    Arc<dyn Fn(Rect, &mut Buffer, &Value, Option<&mut dyn Any>) -> Result<()> + Send + Sync>;
type ActiveChildrenCallback = Arc<dyn Fn(&dyn Any, usize) -> Result<Vec<usize>> + Send + Sync>;
type SurfaceActiveCallback = Arc<dyn Fn(&dyn Any) -> Result<bool> + Send + Sync>;
// Called after rendering the surface, when upstream geometry is up to date.
type SurfaceHitAreaCallback = Arc<dyn Fn(&dyn Any) -> Result<Option<Rect>> + Send + Sync>;
type SurfaceRenderCallback =
    Arc<dyn Fn(Rect, &mut Buffer, &Value, &mut dyn Any) -> Result<()> + Send + Sync>;
trait SurfaceEventHandler: Send + Sync {
    fn call(
        &self,
        state: &mut dyn Any,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<SchemaElementEventResult>;
}

struct TypedSurfaceEventHandler<S, E> {
    callback: E,
    canonical: String,
    _state: PhantomData<fn(&mut S)>,
}

impl<S: 'static, E> SurfaceEventHandler for TypedSurfaceEventHandler<S, E>
where
    E: for<'event> Fn(&mut S, bool, &'event CrosstermEvent) -> Result<SchemaElementEventResult>
        + Send
        + Sync
        + 'static,
{
    fn call(
        &self,
        state: &mut dyn Any,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<SchemaElementEventResult> {
        (self.callback)(
            downcast_state_mut::<S>(state, &self.canonical)?,
            focused,
            event,
        )
    }
}

type SurfaceEventCallback = Arc<dyn SurfaceEventHandler>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelocationContext {
    pub shift: (i16, i16),
    pub clip: Rect,
    pub visible: bool,
}

impl RelocationContext {
    pub fn visible(shift: (i16, i16), clip: Rect) -> Self {
        Self {
            shift,
            clip,
            visible: true,
        }
    }
    pub fn hidden() -> Self {
        Self {
            shift: (0, 0),
            clip: Rect::default(),
            visible: false,
        }
    }
}

pub trait SchemaChildrenRenderer {
    fn render_child(&mut self, area: Rect, buf: &mut Buffer, child: &Value) -> Result<()>;
    fn relocate_child(&mut self, child: &Value, relocation: RelocationContext) -> Result<()>;
    fn validate_relocated_surfaces(&mut self, child: &Value) -> Result<()>;
}

type SpecialChildrenRenderCallback = Arc<
    dyn Fn(
            Rect,
            &mut Buffer,
            &Value,
            &[Value],
            &mut dyn Any,
            &mut dyn SchemaChildrenRenderer,
        ) -> Result<()>
        + Send
        + Sync,
>;
type RelocationCallback = Arc<dyn Fn(&mut dyn Any, RelocationContext) -> Result<()> + Send + Sync>;

#[derive(Clone)]
pub struct SurfaceRegistration {
    name: String,
    active: SurfaceActiveCallback,
    render: SurfaceRenderCallback,
    hit_area: Option<SurfaceHitAreaCallback>,
    event: Option<SurfaceEventCallback>,
    capture: bool,
    relocated: bool,
}

impl fmt::Debug for SurfaceRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SurfaceRegistration")
            .field("name", &self.name)
            .field("capture", &self.capture)
            .field("relocated", &self.relocated)
            .finish()
    }
}

impl SurfaceRegistration {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn capture(&self) -> bool {
        self.capture
    }
    pub fn relocated(&self) -> bool {
        self.relocated
    }
}

/// One registered schema-element type.
///
/// This record is deliberately capability-based. Stateless leaves, stateful
/// interactive widgets, structural elements and plugin widgets can all
/// share the same registry without implementing meaningless trait methods.
#[derive(Clone)]
pub struct SchemaElementRegistration {
    canonical_name: String,
    aliases: Vec<String>,
    focusable_default: bool,
    focus_navigation: bool,
    state_factory: Option<StateFactory>,
    render: Option<RenderCallback>,
    apply_state_patch: Option<StatePatchCallback>,
    project_state: Option<StateProjectionCallback>,
    read_value: Option<ReadValueCallback>,
    write_value: Option<WriteValueCallback>,
    set_focus: Option<SetFocusCallback>,
    screen_cursor: Option<ScreenCursorCallback>,
    handle_event: Option<EventCallback>,
    children_layout: Option<ChildrenLayoutCallback>,
    children_after_render: Option<ChildrenAfterRenderCallback>,
    active_children: Option<ActiveChildrenCallback>,
    special_children_render: Option<SpecialChildrenRenderCallback>,
    relocate_state: Option<RelocationCallback>,
    surfaces: BTreeMap<String, SurfaceRegistration>,
}

impl fmt::Debug for SchemaElementRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SchemaElementRegistration")
            .field("canonical_name", &self.canonical_name)
            .field("aliases", &self.aliases)
            .field("focusable_default", &self.focusable_default)
            .field("capabilities", &self.capabilities())
            .finish()
    }
}

impl SchemaElementRegistration {
    pub fn stateless(
        canonical_name: impl Into<String>,
        render: impl Fn(Rect, &mut Buffer, &Value) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        let render = Arc::new(render);
        Self {
            canonical_name: canonical_name.into(),
            aliases: Vec::new(),
            focusable_default: false,
            focus_navigation: false,
            state_factory: None,
            render: Some(Arc::new(move |area, buf, node, _state| {
                render(area, buf, node)
            })),
            apply_state_patch: None,
            project_state: None,
            read_value: None,
            write_value: None,
            set_focus: None,
            screen_cursor: None,
            handle_event: None,
            children_layout: None,
            children_after_render: None,
            active_children: None,
            special_children_render: None,
            relocate_state: None,
            surfaces: BTreeMap::new(),
        }
    }

    pub fn container(
        canonical_name: impl Into<String>,
        children_layout: impl Fn(Rect, &mut Buffer, &Value, &[Value]) -> Result<Vec<Rect>>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            canonical_name: canonical_name.into(),
            aliases: Vec::new(),
            focusable_default: false,
            focus_navigation: false,
            state_factory: None,
            render: None,
            apply_state_patch: None,
            project_state: None,
            read_value: None,
            write_value: None,
            set_focus: None,
            screen_cursor: None,
            handle_event: None,
            children_layout: Some(Arc::new(move |area, buf, node, children, _state| {
                children_layout(area, buf, node, children)
            })),
            children_after_render: None,
            active_children: None,
            special_children_render: None,
            relocate_state: None,
            surfaces: BTreeMap::new(),
        }
    }

    pub fn stateful<S: 'static>(
        canonical_name: impl Into<String>,
        state_factory: impl Fn(&Value) -> Result<S> + Send + Sync + 'static,
        render: impl Fn(Rect, &mut Buffer, &Value, &mut S) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        let canonical_name = canonical_name.into();
        let state_type_name = std::any::type_name::<S>();
        let render = Arc::new(render);

        Self {
            canonical_name: canonical_name.clone(),
            aliases: Vec::new(),
            focusable_default: false,
            focus_navigation: false,
            state_factory: Some(Arc::new(move |node| {
                Ok(Box::new(state_factory(node)?) as Box<dyn Any>)
            })),
            render: Some(Arc::new(move |area, buf, node, state| {
                let state = state.ok_or_else(|| {
                    anyhow!("stateful schema element `{canonical_name}` has no native state")
                })?;
                let state = state.downcast_mut::<S>().ok_or_else(|| {
                    anyhow!(
                        "native state type mismatch for `{canonical_name}`; expected `{state_type_name}`"
                    )
                })?;
                render(area, buf, node, state)
            })),
            apply_state_patch: None,
            project_state: None,
            read_value: None,
            write_value: None,
            set_focus: None,
            screen_cursor: None,
            handle_event: None,
            children_layout: None,
            children_after_render: None,
            active_children: None,
            special_children_render: None,
            relocate_state: None,
            surfaces: BTreeMap::new(),
        }
    }

    pub fn aliases(mut self, aliases: &[&str]) -> Self {
        self.aliases = aliases.iter().map(|v| (*v).to_string()).collect();
        self
    }

    pub fn focusable_default(mut self, focusable: bool) -> Self {
        self.focusable_default = focusable;
        self
    }

    /// Let this widget handle Tab/Shift+Tab in its own internal focus graph.
    /// Normal global capture and focus-group navigation remain unchanged.
    pub fn focus_navigation(mut self, owns_navigation: bool) -> Self {
        self.focus_navigation = owns_navigation;
        self
    }

    pub fn state_patch<S: 'static>(
        mut self,
        callback: impl Fn(&mut S, &Value) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.apply_state_patch = Some(Arc::new(move |state, patch| {
            let state = downcast_state_mut::<S>(state, &canonical)?;
            callback(state, patch)
        }));
        self
    }

    pub fn state_projection<S: 'static>(
        mut self,
        callback: impl Fn(&S) -> Result<Value> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.project_state = Some(Arc::new(move |state| {
            let state = downcast_state_ref::<S>(state, &canonical)?;
            callback(state)
        }));
        self
    }

    pub fn value_adapter<S: 'static>(
        mut self,
        read: impl Fn(&S) -> Result<Value> + Send + Sync + 'static,
        write: impl Fn(&mut S, &Value) -> Result<bool> + Send + Sync + 'static,
    ) -> Self {
        let read_name = self.canonical_name.clone();
        self.read_value = Some(Arc::new(move |state| {
            read(downcast_state_ref::<S>(state, &read_name)?)
        }));

        let write_name = self.canonical_name.clone();
        self.write_value = Some(Arc::new(move |state, value| {
            write(downcast_state_mut::<S>(state, &write_name)?, value)
        }));
        self
    }

    pub fn focus_projection<S: 'static>(
        mut self,
        callback: impl Fn(&mut S, bool) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.set_focus = Some(Arc::new(move |state, focused| {
            callback(downcast_state_mut::<S>(state, &canonical)?, focused)
        }));
        self
    }

    pub fn screen_cursor<S: 'static>(
        mut self,
        callback: impl Fn(&S) -> Option<(u16, u16)> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.screen_cursor = Some(Arc::new(move |state| {
            Ok(callback(downcast_state_ref::<S>(state, &canonical)?))
        }));
        self
    }

    pub fn event_handler<S: 'static>(
        self,
        callback: impl Fn(&mut S, bool, &CrosstermEvent) -> Result<SchemaElementEventOutcome>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.event_handler_result(move |state, focused, event| {
            Ok(SchemaElementEventResult::plain(callback(
                state, focused, event,
            )?))
        })
    }

    pub fn event_handler_result<S: 'static>(
        mut self,
        callback: impl Fn(&mut S, bool, &CrosstermEvent) -> Result<SchemaElementEventResult>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.handle_event = Some(Arc::new(move |state, focused, event| {
            callback(downcast_state_mut::<S>(state, &canonical)?, focused, event)
        }));
        self
    }

    pub fn stateful_children_layout<S: 'static>(
        mut self,
        callback: impl Fn(Rect, &mut Buffer, &Value, &[Value], &mut S) -> Result<Vec<Rect>>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.children_layout = Some(Arc::new(move |area, buf, node, children, state| {
            let state = state
                .ok_or_else(|| anyhow!("stateful container `{canonical}` has no native state"))?;
            callback(
                area,
                buf,
                node,
                children,
                downcast_state_mut::<S>(state, &canonical)?,
            )
        }));
        self
    }

    pub fn children_after_render<S: 'static>(
        mut self,
        callback: impl Fn(Rect, &mut Buffer, &Value, &mut S) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.children_after_render = Some(Arc::new(move |area, buf, node, state| {
            let state = state
                .ok_or_else(|| anyhow!("stateful container `{canonical}` has no native state"))?;
            callback(area, buf, node, downcast_state_mut::<S>(state, &canonical)?)
        }));
        self
    }

    pub fn special_children_renderer<S: 'static>(
        mut self,
        callback: impl Fn(
            Rect,
            &mut Buffer,
            &Value,
            &[Value],
            &mut S,
            &mut dyn SchemaChildrenRenderer,
        ) -> Result<()>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.special_children_render = Some(Arc::new(
            move |area, buf, node, children, state, renderer| {
                callback(
                    area,
                    buf,
                    node,
                    children,
                    downcast_state_mut::<S>(state, &canonical)?,
                    renderer,
                )
            },
        ));
        self
    }

    pub fn relocatable<S: rat_widget::reloc::RelocatableState + 'static>(mut self) -> Self {
        let canonical = self.canonical_name.clone();
        self.relocate_state = Some(Arc::new(move |state, relocation| {
            let state = downcast_state_mut::<S>(state, &canonical)?;
            if relocation.visible {
                state.relocate(relocation.shift, relocation.clip);
                state.relocate_popup(relocation.shift, relocation.clip);
            } else {
                state.relocate_hidden();
                state.relocate_popup_hidden();
            }
            Ok(())
        }));
        self
    }

    pub fn active_children<S: 'static>(
        mut self,
        callback: impl Fn(&S, usize) -> Result<Vec<usize>> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        self.active_children = Some(Arc::new(move |state, count| {
            callback(downcast_state_ref::<S>(state, &canonical)?, count)
        }));
        self
    }

    pub fn surface<S: 'static, E>(
        mut self,
        name: impl Into<String>,
        active: impl Fn(&S) -> bool + Send + Sync + 'static,
        render: impl Fn(Rect, &mut Buffer, &Value, &mut S) -> Result<()> + Send + Sync + 'static,
        event: Option<E>,
        capture: bool,
        relocated: bool,
    ) -> Self
    where
        E: for<'event> Fn(&mut S, bool, &'event CrosstermEvent) -> Result<SchemaElementEventResult>
            + Send
            + Sync
            + 'static,
    {
        let name = name.into();
        let canonical = self.canonical_name.clone();
        let active_name = canonical.clone();
        let render_name = canonical.clone();
        let event_name = canonical.clone();
        self.surfaces.insert(
            name.clone(),
            SurfaceRegistration {
                name,
                active: Arc::new(move |state| {
                    Ok(active(downcast_state_ref::<S>(state, &active_name)?))
                }),
                render: Arc::new(move |area, buf, node, state| {
                    render(
                        area,
                        buf,
                        node,
                        downcast_state_mut::<S>(state, &render_name)?,
                    )
                }),
                hit_area: None,
                event: event.map(|callback| {
                    Arc::new(TypedSurfaceEventHandler::<S, E> {
                        callback,
                        canonical: event_name,
                        _state: PhantomData,
                    }) as SurfaceEventCallback
                }),
                capture,
                relocated,
            },
        );
        self
    }

    /// Expose the physical region actually painted by an upstream surface.
    /// Plugins can provide this without requiring hardcoded widget type checks.
    pub fn surface_hit_area<S: 'static>(
        mut self,
        name: &str,
        area: impl Fn(&S) -> Option<Rect> + Send + Sync + 'static,
    ) -> Self {
        let canonical = self.canonical_name.clone();
        let surface = self
            .surfaces
            .get_mut(name)
            .expect("surface_hit_area requires an existing surface registration");
        surface.hit_area = Some(Arc::new(move |state| {
            Ok(area(downcast_state_ref::<S>(state, &canonical)?))
        }));
        self
    }

    pub fn surfaces_ref(&self) -> &BTreeMap<String, SurfaceRegistration> {
        &self.surfaces
    }

    pub fn canonical_name(&self) -> &str {
        &self.canonical_name
    }

    pub fn aliases_ref(&self) -> &[String] {
        &self.aliases
    }

    pub fn focusable_default_value(&self) -> bool {
        self.focusable_default
    }

    pub fn capabilities(&self) -> SchemaElementCapabilities {
        SchemaElementCapabilities {
            stateful: self.state_factory.is_some(),
            render: self.render.is_some(),
            state_patch: self.apply_state_patch.is_some(),
            state_projection: self.project_state.is_some(),
            bind_value: self.read_value.is_some() && self.write_value.is_some(),
            focus_projection: self.set_focus.is_some(),
            focus_navigation: self.focus_navigation,
            screen_cursor: self.screen_cursor.is_some(),
            event_handler: self.handle_event.is_some(),
            children_layout: self.children_layout.is_some(),
            children_after_render: self.children_after_render.is_some(),
            active_children: self.active_children.is_some(),
            surfaces: !self.surfaces.is_empty(),
            special_children_render: self.special_children_render.is_some(),
            relocation: self.relocate_state.is_some(),
        }
    }
}

fn downcast_state_ref<'a, S: 'static>(state: &'a dyn Any, canonical: &str) -> Result<&'a S> {
    state.downcast_ref::<S>().ok_or_else(|| {
        anyhow!(
            "native state type mismatch for `{canonical}`; expected `{}`",
            std::any::type_name::<S>()
        )
    })
}

fn downcast_state_mut<'a, S: 'static>(
    state: &'a mut dyn Any,
    canonical: &str,
) -> Result<&'a mut S> {
    state.downcast_mut::<S>().ok_or_else(|| {
        anyhow!(
            "native state type mismatch for `{canonical}`; expected `{}`",
            std::any::type_name::<S>()
        )
    })
}

struct NativeStateEntry {
    canonical_type: String,
    state: Box<dyn Any>,
}

/// Persistent concrete upstream state keyed by logical schema-element ID.
#[derive(Default)]
pub struct NativeStateStore {
    states: HashMap<String, NativeStateEntry>,
}

impl fmt::Debug for NativeStateStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut entries = self
            .states
            .iter()
            .map(|(id, entry)| (id.as_str(), entry.canonical_type.as_str()))
            .collect::<Vec<_>>();
        entries.sort_unstable();
        f.debug_struct("NativeStateStore")
            .field("len", &entries.len())
            .field("entries", &entries)
            .finish()
    }
}

impl NativeStateStore {
    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.states.contains_key(id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.states.remove(id).is_some()
    }

    pub fn clear(&mut self) {
        self.states.clear();
    }

    pub fn type_name(&self, id: &str) -> Option<&str> {
        self.states
            .get(id)
            .map(|entry| entry.canonical_type.as_str())
    }

    pub fn describe(&self) -> Value {
        Value::Object(
            self.states
                .iter()
                .map(|(id, entry)| (id.clone(), Value::String(entry.canonical_type.clone())))
                .collect(),
        )
    }

    pub fn state_any(&self, id: &str) -> Option<&dyn Any> {
        Some(self.states.get(id)?.state.as_ref())
    }

    pub fn state_any_mut(&mut self, id: &str) -> Option<&mut dyn Any> {
        Some(self.states.get_mut(id)?.state.as_mut())
    }

    pub fn get<S: 'static>(&self, id: &str) -> Option<&S> {
        self.states.get(id)?.state.downcast_ref::<S>()
    }

    pub fn get_mut<S: 'static>(&mut self, id: &str) -> Option<&mut S> {
        self.states.get_mut(id)?.state.downcast_mut::<S>()
    }

    pub(crate) fn take_entry(&mut self, id: &str) -> Option<(String, Box<dyn Any>)> {
        let entry = self.states.remove(id)?;
        Some((entry.canonical_type, entry.state))
    }

    pub(crate) fn restore_entry(&mut self, id: &str, canonical_type: String, state: Box<dyn Any>) {
        self.states.insert(
            id.to_string(),
            NativeStateEntry {
                canonical_type,
                state,
            },
        );
    }

    fn ensure<'a>(
        &'a mut self,
        id: &str,
        registration: &SchemaElementRegistration,
        node: &Value,
    ) -> Result<Option<&'a mut dyn Any>> {
        let Some(factory) = registration.state_factory.as_ref() else {
            return Ok(None);
        };

        if let Some(entry) = self.states.get(id) {
            if entry.canonical_type != registration.canonical_name {
                bail!(
                    "native state ID `{id}` already belongs to `{}` and cannot be reused as `{}`",
                    entry.canonical_type,
                    registration.canonical_name
                );
            }
        }

        if !self.states.contains_key(id) {
            self.states.insert(
                id.to_string(),
                NativeStateEntry {
                    canonical_type: registration.canonical_name.clone(),
                    state: factory(node).with_context(|| {
                        format!(
                            "while creating persistent native state for `{id}` ({})",
                            registration.canonical_name
                        )
                    })?,
                },
            );
        }

        Ok(self
            .states
            .get_mut(id)
            .map(|entry| entry.state.as_mut() as &mut dyn Any))
    }
}

/// Dynamic registry. Core built-ins register explicitly; plugins may use the
/// unprefixed short names that Tetelestui deliberately leaves free.
#[derive(Clone, Default)]
pub struct SchemaElementRegistry {
    registrations: BTreeMap<String, SchemaElementRegistration>,
    lookup: HashMap<String, String>,
}

impl fmt::Debug for SchemaElementRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SchemaElementRegistry")
            .field("registrations", &self.registrations)
            .finish()
    }
}

impl SchemaElementRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current migrated core set. Remaining built-ins migrate into this registry in
    /// their scheduled phases; until then the legacy renderer is fallback only.
    pub fn core() -> Self {
        let mut registry = Self::new();
        register_core(&mut registry)
            .expect("Phase-2 built-in schema-element registrations must be valid");
        registry
    }

    pub fn register(&mut self, registration: SchemaElementRegistration) -> Result<()> {
        let canonical = registration.canonical_name.clone();
        let canonical_key = normalize_type(&canonical);
        if canonical_key.is_empty() {
            bail!("schema-element canonical name cannot be empty");
        }

        let mut keys = Vec::with_capacity(registration.aliases.len() + 1);
        keys.push((canonical_key, canonical.clone()));
        for alias in &registration.aliases {
            let key = normalize_type(alias);
            if key.is_empty() {
                bail!("schema-element alias cannot be empty for `{canonical}`");
            }
            keys.push((key, alias.clone()));
        }

        for (key, display) in &keys {
            if let Some(existing) = self.lookup.get(key) {
                if existing != &canonical {
                    bail!(
                        "schema-element name/alias `{display}` conflicts with registered `{existing}`"
                    );
                }
            }
        }

        if self.registrations.contains_key(&canonical) {
            bail!(
                "schema-element `{canonical}` is already registered; use `replace` for an intentional override"
            );
        }

        for (key, _) in keys {
            self.lookup.insert(key, canonical.clone());
        }
        self.registrations.insert(canonical, registration);
        Ok(())
    }

    /// Intentionally replace one existing canonical registration.
    ///
    /// Unlike `register`, this makes override intent explicit. Aliases owned by
    /// another canonical registration are still rejected.
    pub fn replace(&mut self, registration: SchemaElementRegistration) -> Result<()> {
        let canonical = registration.canonical_name.clone();
        let Some(old) = self.registrations.remove(&canonical) else {
            bail!("cannot replace unregistered schema-element `{canonical}`");
        };
        self.lookup
            .retain(|_, v| v.as_str() != old.canonical_name());

        if let Err(err) = self.register(registration) {
            // Restore the prior registration if the replacement is invalid.
            self.register(old)
                .expect("previous registration must remain valid");
            return Err(err);
        }
        Ok(())
    }

    pub fn register_stateless(
        &mut self,
        canonical_name: impl Into<String>,
        aliases: &[&str],
        focusable_default: bool,
        render: impl Fn(Rect, &mut Buffer, &Value) -> Result<()> + Send + Sync + 'static,
    ) -> Result<()> {
        self.register(
            SchemaElementRegistration::stateless(canonical_name, render)
                .aliases(aliases)
                .focusable_default(focusable_default),
        )
    }

    pub fn register_container(
        &mut self,
        canonical_name: impl Into<String>,
        aliases: &[&str],
        children_layout: impl Fn(Rect, &mut Buffer, &Value, &[Value]) -> Result<Vec<Rect>>
        + Send
        + Sync
        + 'static,
    ) -> Result<()> {
        self.register(
            SchemaElementRegistration::container(canonical_name, children_layout).aliases(aliases),
        )
    }

    pub fn has_special_children_renderer(&self, type_name: &str) -> bool {
        self.resolve(type_name)
            .is_some_and(|registration| registration.special_children_render.is_some())
    }

    pub fn render_special_children(
        &self,
        type_name: &str,
        area: Rect,
        buf: &mut Buffer,
        node: &Value,
        children: &[Value],
        state: &mut dyn Any,
        renderer: &mut dyn SchemaChildrenRenderer,
    ) -> Result<bool> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(callback) = registration.special_children_render.as_ref() else {
            return Ok(false);
        };
        callback(area, buf, node, children, state, renderer)?;
        Ok(true)
    }

    pub fn relocate_state(
        &self,
        type_name: &str,
        state: &mut dyn Any,
        relocation: RelocationContext,
    ) -> Result<bool> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(callback) = registration.relocate_state.as_ref() else {
            return Ok(false);
        };
        callback(state, relocation)?;
        Ok(true)
    }

    pub fn validate_relocated_surfaces_for_state(
        &self,
        type_name: &str,
        state: &dyn Any,
    ) -> Result<()> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        for (name, surface) in &registration.surfaces {
            if (surface.active)(state)? && !surface.relocated {
                bail!(
                    "active surface `{}.{name}` does not declare relocation support",
                    registration.canonical_name()
                );
            }
        }
        Ok(())
    }

    pub fn has_children_layout(&self, type_name: &str) -> bool {
        self.resolve(type_name)
            .is_some_and(|registration| registration.children_layout.is_some())
    }

    pub fn layout_children(
        &self,
        type_name: &str,
        area: Rect,
        buf: &mut Buffer,
        node: &Value,
        children: &[Value],
    ) -> Result<Option<Vec<Rect>>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        registration
            .children_layout
            .as_ref()
            .map(|callback| callback(area, buf, node, children, None))
            .transpose()
    }

    pub fn layout_children_with_states(
        &self,
        type_name: &str,
        area: Rect,
        buf: &mut Buffer,
        node: &Value,
        children: &[Value],
        states: &mut NativeStateStore,
    ) -> Result<Option<Vec<Rect>>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(callback) = registration.children_layout.as_ref() else {
            return Ok(None);
        };
        let mut state = match node_runtime_id(node) {
            Some(id) => states.ensure(id, registration, node)?,
            None if registration.state_factory.is_some() => bail!(
                "stateful container `{}` requires stable `id`",
                registration.canonical_name()
            ),
            None => None,
        };
        callback(area, buf, node, children, state.as_deref_mut()).map(Some)
    }

    pub fn render_children_after_with_states(
        &self,
        type_name: &str,
        area: Rect,
        buf: &mut Buffer,
        node: &Value,
        states: &mut NativeStateStore,
    ) -> Result<bool> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(callback) = registration.children_after_render.as_ref() else {
            return Ok(false);
        };
        let mut state = match node_runtime_id(node) {
            Some(id) => states.ensure(id, registration, node)?,
            None if registration.state_factory.is_some() => bail!(
                "stateful container `{}` requires stable `id`",
                registration.canonical_name()
            ),
            None => None,
        };
        callback(area, buf, node, state.as_deref_mut())?;
        Ok(true)
    }

    pub fn ensure_native_state(
        &self,
        type_name: &str,
        id: &str,
        node: &Value,
        states: &mut NativeStateStore,
    ) -> Result<bool> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        if registration.state_factory.is_none() {
            return Ok(false);
        }
        states.ensure(id, registration, node)?;
        Ok(true)
    }

    pub fn active_child_indices(
        &self,
        type_name: &str,
        id: &str,
        child_count: usize,
        states: &NativeStateStore,
    ) -> Result<Option<Vec<usize>>> {
        let Some(registration) = self.resolve(type_name) else {
            return Ok(None);
        };
        let Some(callback) = registration.active_children.as_ref() else {
            return Ok(None);
        };
        let Some(state) = states.state_any(id) else {
            return Ok(None);
        };
        callback(state, child_count).map(Some)
    }

    pub fn resolve(&self, type_name: &str) -> Option<&SchemaElementRegistration> {
        let canonical = self.lookup.get(&normalize_type(type_name))?;
        self.registrations.get(canonical)
    }

    pub fn has_registered_type(&self, type_name: &str) -> bool {
        self.resolve(type_name).is_some()
    }

    pub fn is_bindable(&self, type_name: &str) -> bool {
        self.resolve(type_name)
            .is_some_and(|registration| registration.capabilities().bind_value)
    }

    pub fn canonical_name(&self, type_name: &str) -> Option<&str> {
        self.resolve(type_name)
            .map(SchemaElementRegistration::canonical_name)
    }

    pub fn registrations(&self) -> impl Iterator<Item = &SchemaElementRegistration> {
        self.registrations.values()
    }

    pub fn describe(&self) -> Value {
        Value::Array(
            self.registrations()
                .map(|registration| {
                    json!({
                        "name": registration.canonical_name(),
                        "aliases": registration.aliases_ref(),
                        "focusable_default": registration.focusable_default_value(),
                        "capabilities": registration.capabilities(),
                    })
                })
                .collect(),
        )
    }

    /// Standalone/legacy Frame convenience. A temporary state store is used;
    /// persistent runtime rendering uses `render_value_to_buffer_with_states`.
    pub fn render(&self, frame: &mut Frame<'_>, area: Rect, node: &SchemaNode) -> Result<()> {
        let value = serde_json::to_value(node).context("failed to serialize SchemaNode")?;
        self.render_value(frame, area, &value)
    }

    pub fn render_to_buffer(&self, area: Rect, buf: &mut Buffer, node: &SchemaNode) -> Result<()> {
        let value = serde_json::to_value(node).context("failed to serialize SchemaNode")?;
        self.render_value_to_buffer(area, buf, &value)
    }

    pub fn render_value(&self, frame: &mut Frame<'_>, area: Rect, node: &Value) -> Result<()> {
        let mut states = NativeStateStore::default();
        self.render_value_to_buffer_with_states(area, frame.buffer_mut(), node, &mut states)
    }

    pub fn render_value_to_buffer(&self, area: Rect, buf: &mut Buffer, node: &Value) -> Result<()> {
        let mut states = NativeStateStore::default();
        self.render_value_to_buffer_with_states(area, buf, node, &mut states)
    }

    /// Render one dynamically registered element with persistent native state.
    pub fn render_value_to_buffer_with_states(
        &self,
        area: Rect,
        buf: &mut Buffer,
        node: &Value,
        states: &mut NativeStateStore,
    ) -> Result<()> {
        let type_name = node_type(node)?;
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let render = registration.render.as_ref().ok_or_else(|| {
            anyhow!(
                "schema element `{}` has no main renderer",
                registration.canonical_name
            )
        })?;

        let mut state = if registration.state_factory.is_some() {
            let id = node_runtime_id(node).ok_or_else(|| {
                anyhow!(
                    "stateful schema element `{}` requires a stable string `id`",
                    registration.canonical_name
                )
            })?;
            states.ensure(id, registration, node)?
        } else {
            None
        };

        render(area, buf, node, state.as_deref_mut()).with_context(|| {
            format!(
                "while rendering dynamically registered `{}` into {area:?}",
                registration.canonical_name
            )
        })
    }

    pub fn apply_state_patch(
        &self,
        type_name: &str,
        state: &mut dyn Any,
        patch: &Value,
    ) -> Result<bool> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(callback) = registration.apply_state_patch.as_ref() else {
            return Ok(false);
        };
        callback(state, patch)?;
        Ok(true)
    }

    pub fn project_state(&self, type_name: &str, state: &dyn Any) -> Result<Option<Value>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        registration
            .project_state
            .as_ref()
            .map(|callback| callback(state))
            .transpose()
    }

    pub fn read_value(&self, type_name: &str, state: &dyn Any) -> Result<Option<Value>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        registration
            .read_value
            .as_ref()
            .map(|callback| callback(state))
            .transpose()
    }

    pub fn write_value(
        &self,
        type_name: &str,
        state: &mut dyn Any,
        value: &Value,
    ) -> Result<Option<bool>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        registration
            .write_value
            .as_ref()
            .map(|callback| callback(state, value))
            .transpose()
    }

    pub fn set_focus(&self, type_name: &str, state: &mut dyn Any, focused: bool) -> Result<bool> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(callback) = registration.set_focus.as_ref() else {
            return Ok(false);
        };
        callback(state, focused)?;
        Ok(true)
    }

    pub fn screen_cursor(&self, type_name: &str, state: &dyn Any) -> Result<Option<(u16, u16)>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        registration
            .screen_cursor
            .as_ref()
            .map(|callback| callback(state))
            .transpose()
            .map(Option::flatten)
    }

    pub fn handle_event(
        &self,
        type_name: &str,
        state: &mut dyn Any,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<Option<SchemaElementEventOutcome>> {
        Ok(self
            .handle_event_result(type_name, state, focused, event)?
            .map(|result| result.outcome))
    }

    pub fn handle_event_result(
        &self,
        type_name: &str,
        state: &mut dyn Any,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<Option<SchemaElementEventResult>> {
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        registration
            .handle_event
            .as_ref()
            .map(|callback| callback(state, focused, event))
            .transpose()
    }

    pub fn surface_registration(
        &self,
        type_name: &str,
        name: &str,
    ) -> Option<&SurfaceRegistration> {
        self.resolve(type_name)?.surfaces.get(name)
    }

    pub fn surface_active(
        &self,
        type_name: &str,
        name: &str,
        state: &dyn Any,
    ) -> Result<Option<bool>> {
        let Some(surface) = self.surface_registration(type_name, name) else {
            return Ok(None);
        };
        Ok(Some((surface.active)(state)?))
    }

    /// Registered post-render hit rectangle, if the surface exposes one.
    pub fn surface_hit_area(
        &self,
        type_name: &str,
        name: &str,
        state: &dyn Any,
    ) -> Result<Option<Rect>> {
        let Some(surface) = self.surface_registration(type_name, name) else {
            return Ok(None);
        };
        surface
            .hit_area
            .as_ref()
            .map(|callback| callback(state))
            .transpose()
            .map(Option::flatten)
    }

    pub fn render_surface(
        &self,
        type_name: &str,
        name: &str,
        area: Rect,
        buf: &mut Buffer,
        node: &Value,
        state: &mut dyn Any,
    ) -> Result<bool> {
        let Some(surface) = self.surface_registration(type_name, name) else {
            return Ok(false);
        };
        (surface.render)(area, buf, node, state)?;
        Ok(true)
    }

    pub fn handle_surface_event(
        &self,
        type_name: &str,
        name: &str,
        state: &mut dyn Any,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<Option<SchemaElementEventResult>> {
        let Some(surface) = self.surface_registration(type_name, name) else {
            return Ok(None);
        };
        surface
            .event
            .as_ref()
            .map(|cb| cb.call(state, focused, event))
            .transpose()
    }

    /// Ensure a stateful node's native state and expose it to runtime code.
    pub fn native_state_for_node<'a>(
        &self,
        node: &Value,
        states: &'a mut NativeStateStore,
    ) -> Result<Option<&'a mut dyn Any>> {
        let type_name = node_type(node)?;
        let registration = self
            .resolve(type_name)
            .ok_or_else(|| anyhow!("schema type `{type_name}` is not dynamically registered"))?;
        let Some(id) = node_runtime_id(node) else {
            if registration.state_factory.is_some() {
                bail!(
                    "stateful schema element `{}` requires a stable string `id`",
                    registration.canonical_name
                );
            }
            return Ok(None);
        };
        states.ensure(id, registration, node)
    }
}

fn choice_surface_event(
    state: &mut rat_widget_choice::RatWidgetChoiceState,
    focused: bool,
    event: &CrosstermEvent,
) -> Result<SchemaElementEventResult> {
    let outcome = rat_widget::choice::handle_events(state, focused, event);
    let outcome: rat_widget::event::Outcome = outcome.into();
    Ok(SchemaElementEventResult::plain(outcome.into()))
}

fn combobox_surface_event(
    state: &mut rat_widget_combobox::RatWidgetComboboxState,
    focused: bool,
    event: &CrosstermEvent,
) -> Result<SchemaElementEventResult> {
    let outcome = rat_widget::combobox::handle_events(state, focused, event);
    let outcome: rat_widget::event::Outcome = outcome.into();
    Ok(SchemaElementEventResult::plain(outcome.into()))
}

fn popup_menu_surface_event(
    state: &mut rat_widget_menu::RatWidgetPopupMenuState,
    focused: bool,
    event: &CrosstermEvent,
) -> Result<SchemaElementEventResult> {
    let outcome = rat_widget_menu::handle_rat_widget_popup_menu_event(state, focused, event);
    let (generic, named) = rat_widget_menu::menu_outcome_parts(outcome);
    Ok(SchemaElementEventResult {
        outcome: generic.into(),
        named: named
            .into_iter()
            .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
            .collect(),
        bind_value: None,
    })
}

fn menubar_surface_event(
    state: &mut rat_widget_menu::RatWidgetMenubarState,
    focused: bool,
    event: &CrosstermEvent,
) -> Result<SchemaElementEventResult> {
    let outcome = rat_widget_menu::handle_rat_widget_menubar_event(state, focused, event);
    let (generic, named) = rat_widget_menu::menu_outcome_parts(outcome);
    Ok(SchemaElementEventResult {
        outcome: generic.into(),
        named: named
            .into_iter()
            .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
            .collect(),
        bind_value: None,
    })
}

fn toolbar_surface_event(
    state: &mut rat_widget_toolbar::RatWidgetToolbarState,
    focused: bool,
    event: &CrosstermEvent,
) -> Result<SchemaElementEventResult> {
    let outcome = rat_widget_toolbar::handle_rat_widget_toolbar_event(state, focused, event);
    let (generic, named) = rat_widget_toolbar::toolbar_outcome_parts(outcome);
    Ok(SchemaElementEventResult {
        outcome: generic.into(),
        named: named
            .into_iter()
            .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
            .collect(),
        bind_value: None,
    })
}

fn register_core(registry: &mut SchemaElementRegistry) -> Result<()> {
    // Ratatui leaves. These registrations deliberately expose only the
    // canonical `RatatuiXxx` name plus the explicit-origin `rXxx` alias.
    // Unprefixed names remain available to user/plugin registrations.
    registry.register_stateless(
        "RatatuiBarChart",
        &["rBarChart"],
        false,
        barchart::render_schema_barchart_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiMonthly",
        &["rMonthly"],
        false,
        calendar::render_schema_monthly_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiCanvas",
        &["rCanvas"],
        false,
        canvas::render_schema_canvas_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiChart",
        &["rChart"],
        false,
        chart::render_schema_chart_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiClear",
        &["rClear"],
        false,
        clear::render_schema_clear_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiGauge",
        &["rGauge"],
        false,
        gauge::render_schema_gauge_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiLineGauge",
        &["rLineGauge"],
        false,
        gauge::render_schema_line_gauge_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiLine",
        &["rLine"],
        false,
        line::render_schema_line_to_buffer,
    )?;
    registry.register_stateless("RatatuiList", &["rList"], false, |area, buf, node| {
        if let Some(state_value) = node.get("state") {
            let mut state = list::schema_list_state_from_value(state_value)?;
            list::render_schema_list_stateful_to_buffer(area, buf, node, &mut state)
        } else {
            list::render_schema_list_to_buffer(area, buf, node)
        }
    })?;
    registry.register_stateless(
        "RatatuiLogo",
        &["rLogo"],
        false,
        logo::render_schema_logo_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiMascot",
        &["rMascot"],
        false,
        mascot::render_schema_mascot_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiParagraph",
        &["rParagraph"],
        false,
        paragraph::render_schema_paragraph_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiScrollbar",
        &["rScrollbar"],
        false,
        |area, buf, node| {
            let mut state = scrollbar::scrollbar_state_from_schema(node)?;
            scrollbar::render_schema_scrollbar_to_buffer(area, buf, node, &mut state)
        },
    )?;
    registry.register_stateless(
        "RatatuiSparkline",
        &["rSparkline"],
        false,
        sparkline::render_schema_sparkline_to_buffer,
    )?;
    registry.register_stateless(
        "RatatuiSpan",
        &["rSpan"],
        false,
        span::render_schema_span_to_buffer,
    )?;
    registry.register_stateless("RatatuiTable", &["rTable"], false, |area, buf, node| {
        if let Some(state_value) = node.get("state") {
            let mut state = table::schema_table_state_from_value(state_value)?;
            let widget = table::schema_table_from_value(node)?;
            ratatui::widgets::StatefulWidget::render(widget, area, buf, &mut state);
            Ok(())
        } else {
            table::render_schema_table_to_buffer(area, buf, node)
        }
    })?;
    registry.register_stateless(
        "RatatuiTabs",
        &["rTabs"],
        false,
        tabs::render_schema_tabs_to_buffer,
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_table::RatWidgetTableState>(
            "RatWidgetTable",
            rat_widget_table::rat_widget_table_state_from_value,
            rat_widget_table::render_schema_rat_widget_table_to_buffer,
        )
        .aliases(&["rwTable"])
        .focusable_default(true)
        .relocatable::<rat_widget_table::RatWidgetTableState>()
        .state_patch(rat_widget_table::apply_rat_widget_table_state_from_value)
        .state_projection(|state: &rat_widget_table::RatWidgetTableState| {
            Ok(rat_widget_table::rat_widget_table_state_to_json(state))
        })
        .value_adapter(
            |state: &rat_widget_table::RatWidgetTableState| {
                Ok(rat_widget_table::table_selected_rows_to_json(state))
            },
            rat_widget_table::set_rat_widget_table_selected_rows_from_json,
        )
        .focus_projection(
            |state: &mut rat_widget_table::RatWidgetTableState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .screen_cursor(|state: &rat_widget_table::RatWidgetTableState| {
            HasScreenCursor::screen_cursor(state)
        })
        .event_handler(
            |state: &mut rat_widget_table::RatWidgetTableState, focused, event| {
                Ok(rat_widget_table::handle_rat_widget_table_event(state, focused, event).into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<advanced_table::AdvancedTableState>(
            "TetelestuiAdvancedTable",
            advanced_table::advanced_table_state_from_value,
            advanced_table::render_advanced_table_to_buffer,
        )
        .aliases(&["yAdvancedTable"])
        .focusable_default(true)
        .state_projection(|state: &advanced_table::AdvancedTableState| {
            Ok(advanced_table::project_advanced_table_state(state))
        })
        .value_adapter(
            |state: &advanced_table::AdvancedTableState| Ok(state.selected_value()),
            |state: &mut advanced_table::AdvancedTableState, value| state.set_selected_value(value),
        )
        .focus_projection(|state: &mut advanced_table::AdvancedTableState, focused| {
            state.table.focus.set(focused);
            Ok(())
        })
        .screen_cursor(|state: &advanced_table::AdvancedTableState| {
            if state.screen_cursor_enabled() {
                HasScreenCursor::screen_cursor(&state.table)
            } else {
                None
            }
        })
        .event_handler(
            |state: &mut advanced_table::AdvancedTableState, focused, event| {
                Ok(advanced_table::handle_advanced_table_event(state, focused, event).into())
            },
        ),
    )?;

    registry.register_stateless(
        "RatatuiFill",
        &["rFill"],
        false,
        fill::render_schema_fill_to_buffer,
    )?;

    registry.register_container(
        "RatatuiLayout",
        &["rLayout"],
        structural::ratatui_layout_child_areas,
    )?;
    registry.register_container("RatatuiBlock", &["rBlock"], structural::block_child_areas)?;
    registry.register_container(
        "TetelestuiOverlay",
        &["yOverlay"],
        structural::overlay_child_areas,
    )?;
    registry.register_container(
        "TetelestuiMargin",
        &["yMargin"],
        structural::margin_child_areas,
    )?;
    registry.register_container(
        "TetelestuiAbsolute",
        &["yAbsolute"],
        structural::absolute_child_areas,
    )?;
    registry.register_stateless("TetelestuiRef", &["yRef"], false, |_area, _buf, _node| {
        bail!("TetelestuiRef must be structurally resolved before rendering")
    })?;
    registry.register_stateless(
        "TetelestuiSurfaceRef",
        &["ySurfaceRef"],
        false,
        |_area, _buf, _node| Ok(()),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget::checkbox::CheckboxState>(
            "RatWidgetCheckbox",
            rat_widget_checkbox::rat_widget_checkbox_state_from_value,
            rat_widget_checkbox::render_schema_rat_widget_checkbox_to_buffer,
        )
        .aliases(&["rwCheckbox"])
        .focusable_default(true)
        .relocatable::<rat_widget::checkbox::CheckboxState>()
        .state_patch(rat_widget_checkbox::apply_checkbox_state_from_value)
        .state_projection(|state: &rat_widget::checkbox::CheckboxState| {
            Ok(json!({"value": state.value()}))
        })
        .value_adapter(
            |state: &rat_widget::checkbox::CheckboxState| {
                Ok(rat_widget_checkbox::checkbox_value_to_json(state))
            },
            |state: &mut rat_widget::checkbox::CheckboxState, value| {
                rat_widget_checkbox::set_checkbox_value_from_json(state, value)
            },
        )
        .focus_projection(|state: &mut rat_widget::checkbox::CheckboxState, focused| {
            state.focus.set(focused);
            Ok(())
        })
        .event_handler(
            |state: &mut rat_widget::checkbox::CheckboxState, focused, event| {
                // Tetelestui owns the hit-test/focus transaction, rather than
                // running rat-focus::Focus::handle globally. Project the hit
                // into the upstream mouse-focus flag before its native handler.
                if let CrosstermEvent::Mouse(mouse) = event {
                    let area = rat_widget::focus::HasFocus::area(state);
                    state
                        .focus
                        .set_mouse_focus(area.contains((mouse.column, mouse.row).into()));
                }
                let outcome = rat_widget::checkbox::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_text_input::RatWidgetTextInputState>(
            "RatWidgetTextInput",
            rat_widget_text_input::rat_widget_text_input_state_from_value,
            rat_widget_text_input::render_schema_rat_widget_text_input_to_buffer,
        )
        .aliases(&["rwTextInput"])
        .focusable_default(true)
        .relocatable::<rat_widget_text_input::RatWidgetTextInputState>()
        .state_patch(rat_widget_text_input::apply_text_input_state_from_value)
        .state_projection(|state: &rat_widget_text_input::RatWidgetTextInputState| {
            Ok(json!({
                "value": rat_widget_text_input::text_input_value_to_json(state),
            }))
        })
        .value_adapter(
            |state: &rat_widget_text_input::RatWidgetTextInputState| {
                Ok(rat_widget_text_input::text_input_value_to_json(state))
            },
            |state: &mut rat_widget_text_input::RatWidgetTextInputState, value| {
                let before = rat_widget_text_input::text_input_value_to_json(state);
                rat_widget_text_input::set_text_input_value_from_json(state, value)?;
                Ok(before != rat_widget_text_input::text_input_value_to_json(state))
            },
        )
        .focus_projection(
            |state: &mut rat_widget_text_input::RatWidgetTextInputState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .screen_cursor(|state: &rat_widget_text_input::RatWidgetTextInputState| {
            HasScreenCursor::screen_cursor(state)
        })
        .event_handler(
            |state: &mut rat_widget_text_input::RatWidgetTextInputState, focused, event| {
                let outcome = rat_widget::text_input::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    // Phase 10: popup-bearing widgets use one persistent state for main + surface.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_choice::RatWidgetChoiceState>(
            "RatWidgetChoice",
            rat_widget_choice::rat_widget_choice_state_from_value,
            rat_widget_choice::render_schema_rat_widget_choice_main_to_buffer,
        )
        .aliases(&["rwChoice"])
        .focusable_default(true)
        .relocatable::<rat_widget_choice::RatWidgetChoiceState>()
        .state_projection(|state: &rat_widget_choice::RatWidgetChoiceState| {
            Ok(json!({
                "value": rat_widget_choice::choice_value_to_json(state),
                "popup_active": state.is_popup_active(),
            }))
        })
        .value_adapter(
            |state: &rat_widget_choice::RatWidgetChoiceState| {
                Ok(rat_widget_choice::choice_value_to_json(state))
            },
            |state: &mut rat_widget_choice::RatWidgetChoiceState, value| {
                rat_widget_choice::set_choice_value_from_json(state, value)
            },
        )
        .focus_projection(
            |state: &mut rat_widget_choice::RatWidgetChoiceState, focused| {
                // The popup shares its owner's logical focus identity. Close it
                // only when that owner actually loses focus, not when a focus
                // transition is vetoed or input stays within the popup.
                if !focused {
                    state.set_popup_active(false);
                }
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler(
            |state: &mut rat_widget_choice::RatWidgetChoiceState, focused, event| {
                let outcome = rat_widget::choice::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        )
        .surface(
            "popup",
            rat_widget_choice::choice_popup_active,
            rat_widget_choice::render_schema_rat_widget_choice_popup_to_buffer,
            Some(choice_surface_event),
            true,
            true,
        )
        .surface_hit_area::<rat_widget_choice::RatWidgetChoiceState>("popup", |state| {
            Some(state.popup.area)
        }),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_combobox::RatWidgetComboboxState>(
            "RatWidgetCombobox",
            rat_widget_combobox::rat_widget_combobox_state_from_value,
            rat_widget_combobox::render_schema_rat_widget_combobox_main_to_buffer,
        )
        .aliases(&["rwCombobox"])
        .focusable_default(true)
        .relocatable::<rat_widget_combobox::RatWidgetComboboxState>()
        .state_projection(|state: &rat_widget_combobox::RatWidgetComboboxState| {
            Ok(json!({
                "value": rat_widget_combobox::combobox_value_to_json(state),
                "popup_active": state.is_popup_active(),
            }))
        })
        .value_adapter(
            |state: &rat_widget_combobox::RatWidgetComboboxState| {
                Ok(rat_widget_combobox::combobox_value_to_json(state))
            },
            |state: &mut rat_widget_combobox::RatWidgetComboboxState, value| {
                rat_widget_combobox::set_combobox_value_from_json(state, value)
            },
        )
        .focus_projection(
            |state: &mut rat_widget_combobox::RatWidgetComboboxState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler(
            |state: &mut rat_widget_combobox::RatWidgetComboboxState, focused, event| {
                let outcome = rat_widget::combobox::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        )
        .surface(
            "popup",
            rat_widget_combobox::combobox_popup_active,
            rat_widget_combobox::render_schema_rat_widget_combobox_popup_to_buffer,
            Some(combobox_surface_event),
            true,
            true,
        )
        .surface_hit_area::<rat_widget_combobox::RatWidgetComboboxState>("popup", |state| {
            Some(state.choice.popup.area)
        }),
    )?;

    // Phase 14: faithful upstream menu/toolbar registrations. Navigation,
    // selection and popup mechanics stay in rat-menu/rat-widget; Tetelestui
    // translates only their outcomes and routes popup surfaces generically.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_menu::RatWidgetMenuLineState>(
            "RatWidgetMenuLine",
            rat_widget_menu::rat_widget_menu_state_from_value,
            rat_widget_menu::render_schema_rat_widget_menu_to_buffer,
        )
        .aliases(&["rwMenuLine"])
        .focusable_default(true)
        .relocatable::<rat_widget_menu::RatWidgetMenuLineState>()
        .state_projection(|state: &rat_widget_menu::RatWidgetMenuLineState| {
            Ok(json!({"selected": state.selected()}))
        })
        .focus_projection(
            |state: &mut rat_widget_menu::RatWidgetMenuLineState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler_result(
            |state: &mut rat_widget_menu::RatWidgetMenuLineState, focused, event| {
                let outcome =
                    rat_widget_menu::handle_rat_widget_menu_line_event(state, focused, event);
                let (generic, named) = rat_widget_menu::menu_outcome_parts(outcome);
                Ok(SchemaElementEventResult {
                    outcome: generic.into(),
                    named: named
                        .into_iter()
                        .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
                        .collect(),
                    bind_value: None,
                })
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_menu::RatWidgetPopupMenuState>(
            "RatWidgetPopupMenu",
            rat_widget_menu::rat_widget_popup_menu_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwPopupMenu"])
        .focusable_default(true)
        .relocatable::<rat_widget_menu::RatWidgetPopupMenuState>()
        .state_projection(|state: &rat_widget_menu::RatWidgetPopupMenuState| {
            Ok(json!({"selected": state.selected(), "active": state.is_active()}))
        })
        .focus_projection(
            |state: &mut rat_widget_menu::RatWidgetPopupMenuState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler_result(
            |state: &mut rat_widget_menu::RatWidgetPopupMenuState, focused, event| {
                let outcome =
                    rat_widget_menu::handle_rat_widget_popup_menu_event(state, focused, event);
                let (generic, named) = rat_widget_menu::menu_outcome_parts(outcome);
                Ok(SchemaElementEventResult {
                    outcome: generic.into(),
                    named: named
                        .into_iter()
                        .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
                        .collect(),
                    bind_value: None,
                })
            },
        )
        .surface(
            "popup",
            rat_widget_menu::popup_menu_active,
            rat_widget_menu::render_schema_rat_widget_popup_menu_surface_to_buffer,
            Some(popup_menu_surface_event),
            true,
            true,
        )
        .surface_hit_area::<rat_widget_menu::RatWidgetPopupMenuState>("popup", |state| {
            Some(state.popup.area)
        }),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_menu::RatWidgetMenubarState>(
            "RatWidgetMenubar",
            rat_widget_menu::rat_widget_menubar_state_from_value,
            rat_widget_menu::render_schema_rat_widget_menubar_main_to_buffer,
        )
        .aliases(&["rwMenubar"])
        .focusable_default(true)
        .relocatable::<rat_widget_menu::RatWidgetMenubarState>()
        .state_projection(|state: &rat_widget_menu::RatWidgetMenubarState| {
            let (menu, selected) = state.selected();
            Ok(json!({"menu": menu, "selected": selected, "popup_active": state.popup_active()}))
        })
        .focus_projection(
            |state: &mut rat_widget_menu::RatWidgetMenubarState, focused| {
                state.bar.focus.set(focused);
                Ok(())
            },
        )
        .event_handler_result(
            |state: &mut rat_widget_menu::RatWidgetMenubarState, focused, event| {
                let outcome =
                    rat_widget_menu::handle_rat_widget_menubar_event(state, focused, event);
                let (generic, named) = rat_widget_menu::menu_outcome_parts(outcome);
                Ok(SchemaElementEventResult {
                    outcome: generic.into(),
                    named: named
                        .into_iter()
                        .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
                        .collect(),
                    bind_value: None,
                })
            },
        )
        .surface(
            "popup",
            rat_widget_menu::menubar_popup_active,
            rat_widget_menu::render_schema_rat_widget_menubar_popup_to_buffer,
            Some(menubar_surface_event),
            true,
            true,
        )
        .surface_hit_area::<rat_widget_menu::RatWidgetMenubarState>("popup", |state| {
            Some(state.popup.popup.area)
        }),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_toolbar::RatWidgetToolbarState>(
            "RatWidgetToolbar",
            rat_widget_toolbar::rat_widget_toolbar_state_from_value,
            rat_widget_toolbar::render_schema_rat_widget_toolbar_main_to_buffer,
        )
        .aliases(&["rwToolbar"])
        .focusable_default(true)
        .relocatable::<rat_widget_toolbar::RatWidgetToolbarState>()
        .state_projection(|state: &rat_widget_toolbar::RatWidgetToolbarState| {
            Ok(rat_widget_toolbar::rat_widget_toolbar_projection(state))
        })
        .focus_projection(
            |state: &mut rat_widget_toolbar::RatWidgetToolbarState, focused| {
                state.container.set(focused);
                Ok(())
            },
        )
        .event_handler_result(
            |state: &mut rat_widget_toolbar::RatWidgetToolbarState, focused, event| {
                let outcome =
                    rat_widget_toolbar::handle_rat_widget_toolbar_event(state, focused, event);
                let (generic, named) = rat_widget_toolbar::toolbar_outcome_parts(outcome);
                Ok(SchemaElementEventResult {
                    outcome: generic.into(),
                    named: named
                        .into_iter()
                        .map(|(name, payload)| SchemaElementNamedEvent::new(name, payload))
                        .collect(),
                    bind_value: None,
                })
            },
        )
        .surface(
            "collapsed_popup",
            rat_widget_toolbar::toolbar_collapsed_popup_active,
            rat_widget_toolbar::render_schema_rat_widget_toolbar_collapsed_popup_to_buffer,
            Some(toolbar_surface_event),
            true,
            true,
        )
        .surface_hit_area::<rat_widget_toolbar::RatWidgetToolbarState>(
            "collapsed_popup",
            |state| Some(state.collapsed.popup.area),
        ),
    )?;

    // Phase 9: simple upstream rat-widget migrations. Every registration below
    // owns one persistent native state and delegates raw Crossterm events to
    // rat-widget. RuntimeCore performs the common projection/bind round-trip.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget::button::ButtonState>(
            "RatWidgetButton",
            rat_widget_button::rat_widget_button_state_from_value,
            rat_widget_button::render_schema_rat_widget_button_to_buffer,
        )
        .aliases(&["rwButton"])
        .focusable_default(true)
        .relocatable::<rat_widget::button::ButtonState>()
        .focus_projection(|state: &mut rat_widget::button::ButtonState, focused| {
            state.focus.set(focused);
            Ok(())
        })
        .event_handler_result(
            |state: &mut rat_widget::button::ButtonState, focused, event| {
                let outcome = rat_widget::button::handle_events(state, focused, event);
                let submit = matches!(outcome, rat_widget::event::ButtonOutcome::Pressed);
                let generic: rat_widget::event::Outcome = outcome.into();
                Ok(SchemaElementEventResult {
                    outcome: generic.into(),
                    named: if submit {
                        vec![SchemaElementNamedEvent::new("submit", Value::Null)]
                    } else {
                        Vec::new()
                    },
                    bind_value: None,
                })
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_slider::RatWidgetSliderState>(
            "RatWidgetSlider",
            rat_widget_slider::rat_widget_slider_state_from_value,
            rat_widget_slider::render_schema_rat_widget_slider_to_buffer,
        )
        .aliases(&["rwSlider"])
        .focusable_default(true)
        .state_patch(rat_widget_slider::apply_rat_widget_slider_state_from_value)
        .state_projection(|state: &rat_widget_slider::RatWidgetSliderState| {
            Ok(rat_widget_slider::rat_widget_slider_state_to_json(state))
        })
        .value_adapter(
            |state: &rat_widget_slider::RatWidgetSliderState| {
                Ok(rat_widget_slider::rat_widget_slider_value_to_json(state))
            },
            rat_widget_slider::set_rat_widget_slider_value_from_json,
        )
        .focus_projection(
            |state: &mut rat_widget_slider::RatWidgetSliderState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler(
            |state: &mut rat_widget_slider::RatWidgetSliderState, focused, event| {
                // Uniform controls: Up increases, Down decreases.  Use the
                // upstream horizontal increment/decrement path; do not
                // reimplement stepping, clamping or native state mutation.
                let remapped = match event {
                    CrosstermEvent::Key(key)
                        if key.code == ratatui::crossterm::event::KeyCode::Up =>
                    {
                        let mut key = *key;
                        key.code = ratatui::crossterm::event::KeyCode::Right;
                        Some(CrosstermEvent::Key(key))
                    }
                    CrosstermEvent::Key(key)
                        if key.code == ratatui::crossterm::event::KeyCode::Down =>
                    {
                        let mut key = *key;
                        key.code = ratatui::crossterm::event::KeyCode::Left;
                        Some(CrosstermEvent::Key(key))
                    }
                    _ => None,
                };
                let outcome = rat_widget::slider::handle_events(
                    state,
                    focused,
                    remapped.as_ref().unwrap_or(event),
                );
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_number_input::RatWidgetNumberInputState>(
            "RatWidgetNumberInput",
            rat_widget_number_input::rat_widget_number_input_state_from_value,
            rat_widget_number_input::render_schema_rat_widget_number_input_to_buffer,
        )
        .aliases(&["rwNumberInput"])
        .focusable_default(true)
        .state_patch(rat_widget_number_input::apply_number_input_state_from_value)
        .state_projection(
            |state: &rat_widget_number_input::RatWidgetNumberInputState| {
                Ok(json!({
                    "value": rat_widget_number_input::number_input_value_to_json(state),
                }))
            },
        )
        .value_adapter(
            |state: &rat_widget_number_input::RatWidgetNumberInputState| {
                Ok(rat_widget_number_input::number_input_value_to_json(state))
            },
            |state: &mut rat_widget_number_input::RatWidgetNumberInputState, value| {
                let before = rat_widget_number_input::number_input_value_to_json(state);
                rat_widget_number_input::set_number_input_value_from_json(state, value)?;
                Ok(before != rat_widget_number_input::number_input_value_to_json(state))
            },
        )
        .focus_projection(
            |state: &mut rat_widget_number_input::RatWidgetNumberInputState, focused| {
                rat_widget::focus::HasFocus::focus(state).set(focused);
                Ok(())
            },
        )
        .screen_cursor(
            |state: &rat_widget_number_input::RatWidgetNumberInputState| {
                HasScreenCursor::screen_cursor(state)
            },
        )
        .event_handler(
            |state: &mut rat_widget_number_input::RatWidgetNumberInputState, focused, event| {
                let outcome = rat_widget::number_input::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<
            rat_widget_text_input_mask::RatWidgetTextInputMaskState,
        >(
            "RatWidgetTextInputMask",
            rat_widget_text_input_mask::rat_widget_text_input_mask_state_from_value,
            rat_widget_text_input_mask::render_schema_rat_widget_text_input_mask_to_buffer,
        )
        .aliases(&["rwTextInputMask"])
        .focusable_default(true)
        .state_patch(rat_widget_text_input_mask::apply_text_input_mask_state_from_value)
        .state_projection(
            |state: &rat_widget_text_input_mask::RatWidgetTextInputMaskState| {
                Ok(json!({
                    "value": rat_widget_text_input_mask::text_input_mask_value_to_json(state),
                }))
            },
        )
        .value_adapter(
            |state: &rat_widget_text_input_mask::RatWidgetTextInputMaskState| {
                Ok(rat_widget_text_input_mask::text_input_mask_value_to_json(
                    state,
                ))
            },
            |state: &mut rat_widget_text_input_mask::RatWidgetTextInputMaskState, value| {
                let before = rat_widget_text_input_mask::text_input_mask_value_to_json(state);
                rat_widget_text_input_mask::set_text_input_mask_value_from_json(state, value)?;
                Ok(before != rat_widget_text_input_mask::text_input_mask_value_to_json(state))
            },
        )
        .focus_projection(
            |state: &mut rat_widget_text_input_mask::RatWidgetTextInputMaskState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .screen_cursor(
            |state: &rat_widget_text_input_mask::RatWidgetTextInputMaskState| {
                HasScreenCursor::screen_cursor(state)
            },
        )
        .event_handler(
            |state: &mut rat_widget_text_input_mask::RatWidgetTextInputMaskState,
             focused,
             event| {
                let outcome = rat_widget::text_input_mask::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_textarea::RatWidgetTextAreaState>(
            "RatWidgetTextArea",
            rat_widget_textarea::rat_widget_textarea_state_from_value,
            rat_widget_textarea::render_schema_rat_widget_textarea_to_buffer,
        )
        .aliases(&["rwTextArea"])
        .focusable_default(true)
        .state_patch(rat_widget_textarea::apply_textarea_state_from_value)
        .state_projection(|state: &rat_widget_textarea::RatWidgetTextAreaState| {
            Ok(rat_widget_textarea::textarea_state_to_json(state))
        })
        .value_adapter(
            |state: &rat_widget_textarea::RatWidgetTextAreaState| {
                Ok(rat_widget_textarea::textarea_value_to_json(state))
            },
            |state: &mut rat_widget_textarea::RatWidgetTextAreaState, value| {
                let before = rat_widget_textarea::textarea_value_to_json(state);
                rat_widget_textarea::set_textarea_value_from_json(state, value)?;
                Ok(before != rat_widget_textarea::textarea_value_to_json(state))
            },
        )
        .focus_projection(
            |state: &mut rat_widget_textarea::RatWidgetTextAreaState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .screen_cursor(|state: &rat_widget_textarea::RatWidgetTextAreaState| {
            HasScreenCursor::screen_cursor(state)
        })
        .event_handler(
            |state: &mut rat_widget_textarea::RatWidgetTextAreaState, focused, event| {
                let outcome = rat_widget::textarea::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_date_input::RatWidgetDateInputState>(
            "RatWidgetDateInput",
            rat_widget_date_input::rat_widget_date_input_state_from_value,
            rat_widget_date_input::render_schema_rat_widget_date_input_to_buffer,
        )
        .aliases(&["rwDateInput"])
        .focusable_default(true)
        .state_patch(rat_widget_date_input::apply_date_input_state_from_value)
        .state_projection(|state: &rat_widget_date_input::RatWidgetDateInputState| {
            Ok(json!({
                "value": rat_widget_date_input::date_input_value_to_json(state),
            }))
        })
        .value_adapter(
            |state: &rat_widget_date_input::RatWidgetDateInputState| {
                Ok(rat_widget_date_input::date_input_value_to_json(state))
            },
            |state: &mut rat_widget_date_input::RatWidgetDateInputState, value| {
                let before = rat_widget_date_input::date_input_value_to_json(state);
                rat_widget_date_input::set_date_input_value_from_json(state, value)?;
                Ok(before != rat_widget_date_input::date_input_value_to_json(state))
            },
        )
        .focus_projection(
            |state: &mut rat_widget_date_input::RatWidgetDateInputState, focused| {
                rat_widget::focus::HasFocus::focus(state).set(focused);
                Ok(())
            },
        )
        .screen_cursor(|state: &rat_widget_date_input::RatWidgetDateInputState| {
            HasScreenCursor::screen_cursor(state)
        })
        .event_handler(
            |state: &mut rat_widget_date_input::RatWidgetDateInputState, focused, event| {
                let outcome = rat_widget::date_input::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_radio::RatWidgetRadioState>(
            "RatWidgetRadio",
            rat_widget_radio::rat_widget_radio_state_from_value,
            rat_widget_radio::render_schema_rat_widget_radio_to_buffer,
        )
        .aliases(&["rwRadio"])
        .focusable_default(true)
        .state_patch(rat_widget_radio::apply_rat_widget_radio_state_from_value)
        .state_projection(|state: &rat_widget_radio::RatWidgetRadioState| {
            Ok(json!({
                "value": rat_widget_radio::rat_widget_radio_value_to_json(state),
                "selected": rat_widget_radio::rat_widget_radio_selected_to_json(state),
            }))
        })
        .value_adapter(
            |state: &rat_widget_radio::RatWidgetRadioState| {
                Ok(rat_widget_radio::rat_widget_radio_value_to_json(state))
            },
            |state: &mut rat_widget_radio::RatWidgetRadioState, value| {
                let before = rat_widget_radio::rat_widget_radio_value_to_json(state);
                rat_widget_radio::set_rat_widget_radio_value_from_json(state, value)?;
                Ok(before != rat_widget_radio::rat_widget_radio_value_to_json(state))
            },
        )
        .focus_projection(
            |state: &mut rat_widget_radio::RatWidgetRadioState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler(
            |state: &mut rat_widget_radio::RatWidgetRadioState, focused, event| {
                let outcome = rat_widget::radio::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_list::RatWidgetListState>(
            "RatWidgetList",
            rat_widget_list::rat_widget_list_state_from_value,
            rat_widget_list::render_schema_rat_widget_list_to_buffer,
        )
        .aliases(&["rwList"])
        .focusable_default(true)
        .state_patch(rat_widget_list::apply_rat_widget_list_state_from_value)
        .state_projection(|state: &rat_widget_list::RatWidgetListState| {
            Ok(rat_widget_list::rat_widget_list_state_to_json(state))
        })
        .value_adapter(
            |state: &rat_widget_list::RatWidgetListState| {
                Ok(rat_widget_list::rat_widget_list_value_to_json(state))
            },
            rat_widget_list::set_rat_widget_list_value_from_json,
        )
        .focus_projection(|state: &mut rat_widget_list::RatWidgetListState, focused| {
            state.focus.set(focused);
            Ok(())
        })
        .event_handler(
            |state: &mut rat_widget_list::RatWidgetListState, focused, event| {
                let outcome = rat_widget::list::handle_events(state, focused, event);
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_paragraph::RatWidgetParagraphState>(
            "RatWidgetParagraph",
            rat_widget_paragraph::rat_widget_paragraph_state_from_value,
            rat_widget_paragraph::render_schema_rat_widget_paragraph_to_buffer,
        )
        .aliases(&["rwParagraph"])
        .focusable_default(true)
        .state_patch(rat_widget_paragraph::apply_rat_widget_paragraph_state_from_value)
        .state_projection(|state: &rat_widget_paragraph::RatWidgetParagraphState| {
            Ok(rat_widget_paragraph::rat_widget_paragraph_state_to_json(
                state,
            ))
        })
        .focus_projection(
            |state: &mut rat_widget_paragraph::RatWidgetParagraphState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .event_handler(
            |state: &mut rat_widget_paragraph::RatWidgetParagraphState, focused, event| {
                let outcome = rat_widget::paragraph::handle_events(state, focused, event);
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_calendar::RatWidgetCalendarState>(
            "RatWidgetCalendar",
            rat_widget_calendar::rat_widget_calendar_state_from_value,
            rat_widget_calendar::render_schema_rat_widget_calendar_to_buffer,
        )
        .aliases(&["rwCalendar"])
        .focusable_default(true)
        .state_patch(rat_widget_calendar::apply_rat_widget_calendar_state_from_value)
        .state_projection(|state: &rat_widget_calendar::RatWidgetCalendarState| {
            Ok(rat_widget_calendar::rat_widget_calendar_state_to_json(
                state,
            ))
        })
        .value_adapter(
            |state: &rat_widget_calendar::RatWidgetCalendarState| {
                Ok(rat_widget_calendar::calendar_selected_date_to_json(state))
            },
            rat_widget_calendar::set_calendar_selected_date_from_json,
        )
        .focus_projection(
            |state: &mut rat_widget_calendar::RatWidgetCalendarState, focused| {
                rat_widget::focus::HasFocus::focus(state).set(focused);
                Ok(())
            },
        )
        .event_handler(
            |state: &mut rat_widget_calendar::RatWidgetCalendarState, focused, event| {
                use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind};
                rat_widget::focus::HasFocus::focus(state).set(focused);
                // Upstream Month handles day selection but deliberately has no
                // month scrolling (unlike CalendarState). Bridge that missing
                // behavior for the public single-month rwCalendar adapter.
                if focused {
                    if let Event::Key(key) = event {
                        if key.kind == KeyEventKind::Press && key.modifiers.is_empty() {
                            let next = match key.code {
                                KeyCode::PageUp => state
                                    .start_date()
                                    .checked_sub_months(chrono::Months::new(1)),
                                KeyCode::PageDown => state
                                    .start_date()
                                    .checked_add_months(chrono::Months::new(1)),
                                _ => None,
                            };
                            if let Some(next) = next {
                                let outcome = if state.set_start_date(next) {
                                    rat_widget::event::Outcome::Changed
                                } else {
                                    rat_widget::event::Outcome::Unchanged
                                };
                                return Ok(outcome.into());
                            }
                        }
                    }
                }
                let outcome = rat_widget::event::HandleEvent::handle(
                    state,
                    event,
                    rat_widget::event::Regular,
                );
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    // Phase 11: stateful upstream containers. Upstream state owns layout and
    // interaction; Tetelestui only renders schema children into the areas the
    // upstream container computed.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_splitter::RatWidgetSplitterState>(
            "RatWidgetSplitter",
            rat_widget_splitter::rat_widget_splitter_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwSplitter"])
        .focusable_default(true)
        .state_patch(rat_widget_splitter::apply_rat_widget_splitter_state_from_value)
        .state_projection(|state: &rat_widget_splitter::RatWidgetSplitterState| {
            Ok(rat_widget_splitter::rat_widget_splitter_state_to_json(
                state,
            ))
        })
        .focus_projection(
            |state: &mut rat_widget_splitter::RatWidgetSplitterState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .stateful_children_layout(
            |area, buf, node, children, state: &mut rat_widget_splitter::RatWidgetSplitterState| {
                let areas =
                    rat_widget_splitter::render_schema_rat_widget_splitter_layout_to_buffer(
                        area, buf, node, state,
                    )?;
                if areas.len() != children.len() {
                    bail!(
                        "rwSplitter produced {} pane areas for {} active children",
                        areas.len(),
                        children.len()
                    );
                }
                Ok(areas)
            },
        )
        .children_after_render(
            rat_widget_splitter::render_schema_rat_widget_splitter_chrome_to_buffer,
        )
        .event_handler(
            |state: &mut rat_widget_splitter::RatWidgetSplitterState, focused, event| {
                let outcome = rat_widget::splitter::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_tabbed::RatWidgetTabbedState>(
            "RatWidgetTabbed",
            rat_widget_tabbed::rat_widget_tabbed_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwTabbed"])
        .focusable_default(true)
        .state_patch(rat_widget_tabbed::apply_rat_widget_tabbed_state_from_value)
        .state_projection(|state: &rat_widget_tabbed::RatWidgetTabbedState| {
            Ok(rat_widget_tabbed::rat_widget_tabbed_state_to_json(state))
        })
        .focus_projection(
            |state: &mut rat_widget_tabbed::RatWidgetTabbedState, focused| {
                state.focus.set(focused);
                Ok(())
            },
        )
        .stateful_children_layout(
            |area, buf, node, children, state: &mut rat_widget_tabbed::RatWidgetTabbedState| {
                let body = rat_widget_tabbed::render_schema_rat_widget_tabbed_layout_to_buffer(
                    area, buf, node, state,
                )?;
                if children.len() > 1 {
                    bail!(
                        "rwTabbed active tree must expose exactly one selected child, got {}",
                        children.len()
                    );
                }
                Ok(children.iter().map(|_| body).collect())
            },
        )
        .children_after_render(rat_widget_tabbed::render_schema_rat_widget_tabbed_tabs_to_buffer)
        .active_children(|state: &rat_widget_tabbed::RatWidgetTabbedState, count| {
            if count == 0 {
                return Ok(Vec::new());
            }
            let selected = state.selected().unwrap_or(0).min(count - 1);
            Ok(vec![selected])
        })
        .event_handler(
            |state: &mut rat_widget_tabbed::RatWidgetTabbedState, focused, event| {
                let outcome =
                    rat_widget_tabbed::handle_tabbed_event_with_defaults(state, focused, event);
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_dialog_frame::RatWidgetDialogFrameState>(
            "RatWidgetDialogFrame",
            rat_widget_dialog_frame::rat_widget_dialog_frame_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwDialogFrame"])
        .focusable_default(true)
        .stateful_children_layout(
            |area,
             buf,
             node,
             children,
             state: &mut rat_widget_dialog_frame::RatWidgetDialogFrameState| {
                let body =
                rat_widget_dialog_frame::render_schema_rat_widget_dialog_frame_layout_to_buffer(
                    area, buf, node, state,
                )?;
                if children.len() > 1 {
                    bail!("rwDialogFrame accepts one schema content child");
                }
                Ok(children.iter().map(|_| body).collect())
            },
        )
        .event_handler_result(
            |state: &mut rat_widget_dialog_frame::RatWidgetDialogFrameState, focused, event| {
                use rat_widget::dialog_frame::DialogOutcome;
                let outcome = rat_widget::dialog_frame::handle_events(state, focused, event);
                Ok(match outcome {
                    DialogOutcome::Continue => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Continue)
                    }
                    DialogOutcome::Unchanged => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Unchanged)
                    }
                    DialogOutcome::Changed => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Changed)
                    }
                    DialogOutcome::Ok => SchemaElementEventResult {
                        outcome: SchemaElementEventOutcome::Changed,
                        named: vec![SchemaElementNamedEvent::new("ok", Value::Null)],
                        bind_value: None,
                    },
                    DialogOutcome::Cancel => SchemaElementEventResult {
                        outcome: SchemaElementEventOutcome::Changed,
                        named: vec![SchemaElementNamedEvent::new("cancel", Value::Null)],
                        bind_value: None,
                    },
                })
            },
        ),
    )?;

    // Phase 12: offscreen/relocated containers. These registrations own the
    // upstream temporary-buffer/page mechanics; the registry callback keeps
    // universal child rendering type-agnostic.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_view::RatWidgetViewState>(
            "RatWidgetView",
            rat_widget_view::rat_widget_view_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwView"])
        .focusable_default(true)
        .state_projection(|state: &rat_widget_view::RatWidgetViewState| {
            Ok(rat_widget_view::view_offsets_to_json(state))
        })
        .focus_projection(|state: &mut rat_widget_view::RatWidgetViewState, focused| {
            state.focus.set(focused);
            Ok(())
        })
        .relocatable::<rat_widget_view::RatWidgetViewState>()
        .special_children_renderer(
            |area,
             buf,
             node,
             children,
             state: &mut rat_widget_view::RatWidgetViewState,
             renderer| {
                let widget = rat_widget_view::schema_rat_widget_view_from_value(node)?;
                let mut view_buf = widget.into_buffer(area, state);
                let relocation = RelocationContext::visible(view_buf.shift(), state.widget_area);
                let child_result = (|| -> Result<()> {
                    for (index, child) in children.iter().enumerate() {
                        let child_area = relocated_child_rect(child, index)?;
                        if view_buf.is_visible_area(child_area) {
                            renderer.render_child(child_area, view_buf.buffer(), child)?;
                            renderer.relocate_child(child, relocation)?;
                            renderer.validate_relocated_surfaces(child)?;
                        } else {
                            renderer.relocate_child(child, RelocationContext::hidden())?;
                        }
                    }
                    Ok(())
                })();
                view_buf.finish(buf, state);
                child_result
            },
        )
        .event_handler(
            |state: &mut rat_widget_view::RatWidgetViewState, focused, event| {
                let outcome = rat_widget::view::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_clipper::RatWidgetClipperState>(
            "RatWidgetClipper",
            rat_widget_clipper::rat_widget_clipper_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwClipper"])
        .focusable_default(true)
        .state_projection(|state: &rat_widget_clipper::RatWidgetClipperState| {
            Ok(rat_widget_clipper::clipper_offsets_to_json(state))
        })
        .focus_projection(
            |state: &mut rat_widget_clipper::RatWidgetClipperState, focused| {
                state.container.set(focused);
                Ok(())
            },
        )
        .relocatable::<rat_widget_clipper::RatWidgetClipperState>()
        .special_children_renderer(
            |area,
             buf,
             node,
             children,
             state: &mut rat_widget_clipper::RatWidgetClipperState,
             renderer| {
                let widget = rat_widget_clipper::schema_rat_widget_clipper_from_value(node)?;
                let mut clip_buf = widget.into_buffer(area, state);
                let shift = (
                    state.widget_area.x as i16 - state.horizontal_offset() as i16,
                    state.widget_area.y as i16 - state.vertical_offset() as i16,
                );
                let relocation = RelocationContext::visible(shift, state.widget_area);
                let child_result = (|| -> Result<()> {
                    for (index, child) in children.iter().enumerate() {
                        let key = relocated_child_key(child, index)?;
                        if let Some(child_area) = clip_buf.locate_widget(key) {
                            renderer.render_child(child_area, clip_buf.buffer(), child)?;
                            renderer.relocate_child(child, relocation)?;
                            renderer.validate_relocated_surfaces(child)?;
                        } else {
                            renderer.relocate_child(child, RelocationContext::hidden())?;
                        }
                    }
                    Ok(())
                })();
                clip_buf.finish(buf, state);
                child_result
            },
        )
        .event_handler(
            |state: &mut rat_widget_clipper::RatWidgetClipperState, focused, event| {
                let outcome = rat_widget::clipper::handle_events(state, focused, event);
                let outcome: rat_widget::event::Outcome = outcome.into();
                Ok(outcome.into())
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_form::RatWidgetFormState>(
            "RatWidgetForm",
            rat_widget_form::rat_widget_form_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwForm"])
        .focusable_default(true)
        .state_projection(|state: &rat_widget_form::RatWidgetFormState| {
            Ok(rat_widget_form::form_page_to_json(state))
        })
        .focus_projection(|state: &mut rat_widget_form::RatWidgetFormState, focused| {
            state.container.set(focused);
            Ok(())
        })
        .relocatable::<rat_widget_form::RatWidgetFormState>()
        .special_children_renderer(
            |area,
             buf,
             node,
             children,
             state: &mut rat_widget_form::RatWidgetFormState,
             renderer| {
                let widget = rat_widget_form::borrowed_form_from_value(node)?;
                let child_areas = {
                    let form_buf = widget.into_buffer(area, buf, state);
                    children
                        .iter()
                        .enumerate()
                        .map(|(index, child)| {
                            let key = relocated_child_key(child, index)?;
                            Ok(form_buf.locate_widget(key))
                        })
                        .collect::<Result<Vec<_>>>()?
                };
                let relocation = RelocationContext::visible((0, 0), state.widget_area);
                for (child, child_area) in children.iter().zip(child_areas) {
                    if let Some(child_area) = child_area {
                        renderer.render_child(child_area, buf, child)?;
                        renderer.relocate_child(child, relocation)?;
                        renderer.validate_relocated_surfaces(child)?;
                    } else {
                        renderer.relocate_child(child, RelocationContext::hidden())?;
                    }
                }
                Ok(())
            },
        )
        .event_handler_result(
            |state: &mut rat_widget_form::RatWidgetFormState, focused, event| {
                use rat_widget::event::FormOutcome;
                let outcome = rat_widget::form::handle_events(state, focused, event);
                Ok(match outcome {
                    FormOutcome::Continue => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Continue)
                    }
                    FormOutcome::Unchanged => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Unchanged)
                    }
                    FormOutcome::Changed => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Changed)
                    }
                    FormOutcome::Page => SchemaElementEventResult {
                        outcome: SchemaElementEventOutcome::Changed,
                        named: vec![SchemaElementNamedEvent::new(
                            "page",
                            rat_widget_form::form_page_to_json(state),
                        )],
                        bind_value: None,
                    },
                })
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_hover::RatWidgetHoverState>(
            "RatWidgetHover",
            rat_widget_hover::rat_widget_hover_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwHover"])
        .special_children_renderer(
            |area,
             buf,
             node,
             children,
             state: &mut rat_widget_hover::RatWidgetHoverState,
             renderer| {
                let props = node.get("props").unwrap_or(node);
                let hover_area = relocated_hover_area(props, area)?;
                {
                    let hover_buf = state.buffer_mut(hover_area);
                    for (index, child) in children.iter().enumerate() {
                        let local = relocated_child_rect(child, index)?;
                        let child_area = Rect::new(
                            hover_area.x.saturating_add(local.x),
                            hover_area.y.saturating_add(local.y),
                            local.width,
                            local.height,
                        );
                        renderer.render_child(child_area, hover_buf, child)?;
                        renderer.relocate_child(
                            child,
                            RelocationContext::visible((0, 0), hover_area),
                        )?;
                        renderer.validate_relocated_surfaces(child)?;
                    }
                }
                ratatui::widgets::StatefulWidget::render(
                    rat_widget::hover::Hover::new(),
                    area,
                    buf,
                    state,
                );
                Ok(())
            },
        ),
    )?;
    // Phase 13: dialogs are ordinary persistent registrations. They use the
    // same NativeStateStore/event/projection machinery as every other migrated
    // rat-widget and compose with schema Layers/focus policy instead of a dialog stack.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_file_dialog::RatWidgetFileDialogState>(
            "RatWidgetFileDialog",
            rat_widget_file_dialog::rat_widget_file_dialog_state_from_value,
            rat_widget_file_dialog::render_schema_rat_widget_file_dialog_to_buffer,
        )
        .aliases(&["rwFileDialog"])
        .focusable_default(true)
        .focus_navigation(true)
        .relocatable::<rat_widget_file_dialog::RatWidgetFileDialogState>()
        .state_patch(rat_widget_file_dialog::apply_file_dialog_state_from_value)
        .state_projection(|state: &rat_widget_file_dialog::RatWidgetFileDialogState| {
            Ok(json!({"active": state.active()}))
        })
        .screen_cursor(|state: &rat_widget_file_dialog::RatWidgetFileDialogState| {
            HasScreenCursor::screen_cursor(state)
        })
        .event_handler_result(
            |state: &mut rat_widget_file_dialog::RatWidgetFileDialogState, focused, event| {
                use rat_widget::event::FileOutcome;
                let outcome = rat_widget_file_dialog::handle_events(state, focused, event)
                    .map_err(anyhow::Error::from)?;
                Ok(match outcome {
                    FileOutcome::Continue => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Continue)
                    }
                    FileOutcome::Unchanged => {
                        SchemaElementEventResult::plain(SchemaElementEventOutcome::Unchanged)
                    }
                    FileOutcome::Changed => SchemaElementEventResult {
                        outcome: SchemaElementEventOutcome::Changed,
                        named: vec![SchemaElementNamedEvent::new(
                            "change",
                            json!({"active": state.active()}),
                        )],
                        bind_value: None,
                    },
                    FileOutcome::Cancel => SchemaElementEventResult {
                        outcome: SchemaElementEventOutcome::Changed,
                        named: vec![SchemaElementNamedEvent::new(
                            "cancel",
                            json!({"active": false}),
                        )],
                        bind_value: None,
                    },
                    FileOutcome::Ok(path) => {
                        let value = Value::String(path.display().to_string());
                        SchemaElementEventResult {
                            outcome: SchemaElementEventOutcome::Changed,
                            named: vec![SchemaElementNamedEvent::new(
                                "submit",
                                json!({"active": false, "value": value.clone()}),
                            )],
                            bind_value: Some(value),
                        }
                    }
                    FileOutcome::OkList(paths) => {
                        let value = Value::Array(
                            paths
                                .into_iter()
                                .map(|path| Value::String(path.display().to_string()))
                                .collect(),
                        );
                        SchemaElementEventResult {
                            outcome: SchemaElementEventOutcome::Changed,
                            named: vec![SchemaElementNamedEvent::new(
                                "submit",
                                json!({"active": false, "value": value.clone()}),
                            )],
                            bind_value: Some(value),
                        }
                    }
                })
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_msgdialog::RatWidgetMsgDialogState>(
            "RatWidgetMsgDialog",
            rat_widget_msgdialog::rat_widget_msgdialog_state_from_value,
            rat_widget_msgdialog::render_schema_rat_widget_msgdialog_to_buffer,
        )
        .aliases(&["rwMsgDialog"])
        .focusable_default(true)
        .relocatable::<rat_widget_msgdialog::RatWidgetMsgDialogState>()
        .state_patch(rat_widget_msgdialog::apply_msgdialog_state_from_value)
        .state_projection(|state: &rat_widget_msgdialog::RatWidgetMsgDialogState| {
            Ok(rat_widget_msgdialog::rat_widget_msgdialog_message_to_json(
                state,
            ))
        })
        .event_handler_result(
            |state: &mut rat_widget_msgdialog::RatWidgetMsgDialogState, _focused, event| {
                let was_active = state.active();
                let outcome = rat_widget::msgdialog::handle_dialog_events(state, event);
                let generic: SchemaElementEventOutcome = outcome.into();
                let mut named = Vec::new();
                if was_active && !state.active() {
                    use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind};
                    let name = match event {
                        Event::Key(key)
                            if key.kind == KeyEventKind::Press && key.code == KeyCode::Esc =>
                        {
                            "cancel"
                        }
                        Event::Key(key)
                            if key.kind == KeyEventKind::Press && key.code == KeyCode::Enter =>
                        {
                            "submit"
                        }
                        _ => "close",
                    };
                    named.push(SchemaElementNamedEvent::new(name, json!({"active": false})));
                }
                Ok(SchemaElementEventResult {
                    outcome: generic,
                    named,
                    bind_value: None,
                })
            },
        ),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_popup::RatWidgetPopupState>(
            "RatWidgetPopup",
            rat_widget_popup::rat_widget_popup_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["rwPopup"])
        .state_projection(|state: &rat_widget_popup::RatWidgetPopupState| Ok(json!({"active": state.active.get(), "area": [state.area.x, state.area.y, state.area.width, state.area.height]})))
        .active_children(|state: &rat_widget_popup::RatWidgetPopupState, count| {
            if state.active.get() && count > 0 { Ok(vec![0]) } else { Ok(Vec::new()) }
        })
        .stateful_children_layout(|area, buf, node, children, state: &mut rat_widget_popup::RatWidgetPopupState| {
            let popup_area = rat_widget_popup::render_schema_rat_widget_popup_layout_to_buffer(area, buf, node, state)?;
            if children.len() > 1 { bail!("rwPopup accepts one schema child"); }
            Ok(children.iter().map(|_| popup_area).collect())
        }),
    )?;

    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_line_number::RatWidgetLineNumberState>(
            "RatWidgetLineNumber",
            rat_widget_line_number::rat_widget_line_number_state_from_value,
            rat_widget_line_number::render_schema_rat_widget_line_number_to_buffer,
        )
        .aliases(&["rwLineNumber"])
        .state_projection(|state: &rat_widget_line_number::RatWidgetLineNumberState| {
            Ok(json!({"start": rat_widget_line_number::rat_widget_line_number_start(state)}))
        }),
    )?;
    registry.register_stateless(
        "RatWidgetPaired",
        &["rwPaired"],
        false,
        rat_widget_paired::render_schema_rat_widget_paired_to_buffer,
    )?;
    registry.register_stateless(
        "RatWidgetShadow",
        &["rwShadow"],
        false,
        rat_widget_shadow::render_schema_rat_widget_shadow_to_buffer,
    )?;
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget_statusline::RatWidgetStatusLineState>(
            "RatWidgetStatusLine",
            rat_widget_statusline::rat_widget_statusline_state_from_value,
            rat_widget_statusline::render_schema_rat_widget_statusline_to_buffer,
        )
        .aliases(&["rwStatusLine"])
        .state_patch(rat_widget_statusline::apply_rat_widget_statusline_state_from_value)
        .state_projection(|state: &rat_widget_statusline::RatWidgetStatusLineState| {
            Ok(rat_widget_statusline::rat_widget_statusline_state_to_json(
                state,
            ))
        }),
    )?;
    registry.register_stateless(
        "RatWidgetStatusLineStacked",
        &["rwStatusLineStacked"],
        false,
        rat_widget_statusline_stacked::render_schema_rat_widget_statusline_stacked_to_buffer,
    )?;

    Ok(())
}

fn relocated_child_key(child: &Value, index: usize) -> Result<usize> {
    child
        .get("placement")
        .and_then(Value::as_object)
        .and_then(|p| {
            p.get("layout_key")
                .or_else(|| p.get("key"))
                .or_else(|| p.get("slot"))
        })
        .or_else(|| child.get("layout_key"))
        .or_else(|| child.get("key"))
        .or_else(|| child.get("slot"))
        .map(|v| {
            v.as_u64()
                .map(|v| v as usize)
                .ok_or_else(|| anyhow!("child layout key must be an unsigned integer"))
        })
        .transpose()
        .map(|v| v.unwrap_or(index))
}

fn relocated_child_rect(child: &Value, index: usize) -> Result<Rect> {
    let value = child
        .get("placement")
        .or_else(|| child.get("layout"))
        .or_else(|| child.get("rect"))
        .or_else(|| child.get("area"));
    let Some(value) = value else {
        return Ok(Rect::new(0, (index as u16).saturating_mul(2), 40, 1));
    };
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("relocated child placement must be an object"))?;
    let n = |name: &str, fallback: Option<&str>, default: u16| -> Result<u16> {
        let v = obj.get(name).or_else(|| fallback.and_then(|f| obj.get(f)));
        match v {
            None => Ok(default),
            Some(v) => v
                .as_u64()
                .map(|v| v as u16)
                .ok_or_else(|| anyhow!("placement.{name} must be an unsigned integer")),
        }
    };
    Ok(Rect::new(
        n("x", None, 0)?,
        n("y", None, 0)?,
        n("width", Some("w"), 40)?,
        n("height", Some("h"), 1)?,
    ))
}

fn relocated_hover_area(props: &Value, fallback: Rect) -> Result<Rect> {
    let value = props
        .get("area")
        .or_else(|| props.get("rect"))
        .or_else(|| props.get("layout"));
    let Some(value) = value else {
        return Ok(fallback);
    };
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rwHover area must be an object"))?;
    let read = |name: &str, alt: Option<&str>, default: u16| -> Result<u16> {
        match obj.get(name).or_else(|| alt.and_then(|a| obj.get(a))) {
            None => Ok(default),
            Some(v) => v
                .as_u64()
                .map(|v| v as u16)
                .ok_or_else(|| anyhow!("rwHover {name} must be an unsigned integer")),
        }
    };
    Ok(Rect::new(
        read("x", None, fallback.x)?,
        read("y", None, fallback.y)?,
        read("width", Some("w"), fallback.width)?,
        read("height", Some("h"), fallback.height)?,
    ))
}

fn node_type(node: &Value) -> Result<&str> {
    node.get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("schema node requires string field `type`"))
}

fn node_runtime_id(node: &Value) -> Option<&str> {
    node.get("id").and_then(Value::as_str)
}

fn normalize_type(type_name: &str) -> String {
    type_name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{buffer::Buffer, layout::Rect};

    #[test]
    fn registered_surface_hit_areas_use_native_geometry() {
        let registry = SchemaElementRegistry::core();
        let expected = Rect::new(4, 3, 18, 6);

        let mut choice = rat_widget_choice::RatWidgetChoiceState::default();
        choice.popup.area = expected;
        assert_eq!(
            registry
                .surface_hit_area("rwChoice", "popup", &choice)
                .unwrap(),
            Some(expected)
        );

        let mut combo = rat_widget_combobox::RatWidgetComboboxState::default();
        combo.choice.popup.area = expected;
        assert_eq!(
            registry
                .surface_hit_area("rwCombobox", "popup", &combo)
                .unwrap(),
            Some(expected)
        );

        let mut popup_menu = rat_widget_menu::RatWidgetPopupMenuState::default();
        popup_menu.popup.area = expected;
        assert_eq!(
            registry
                .surface_hit_area("rwPopupMenu", "popup", &popup_menu)
                .unwrap(),
            Some(expected)
        );

        let mut menubar = rat_widget_menu::RatWidgetMenubarState::default();
        menubar.popup.popup.area = expected;
        assert_eq!(
            registry
                .surface_hit_area("rwMenubar", "popup", &menubar)
                .unwrap(),
            Some(expected)
        );

        let mut toolbar = rat_widget_toolbar::RatWidgetToolbarState::default();
        toolbar.collapsed.popup.area = expected;
        assert_eq!(
            registry
                .surface_hit_area("rwToolbar", "collapsed_popup", &toolbar)
                .unwrap(),
            Some(expected)
        );
        assert_eq!(
            registry
                .surface_hit_area("rwChoice", "not_a_surface", &choice)
                .unwrap(),
            None
        );
    }

    #[test]
    fn core_aliases_resolve_to_canonical_names() {
        let registry = SchemaElementRegistry::core();
        assert_eq!(registry.canonical_name("rFill"), Some("RatatuiFill"));
        assert_eq!(
            registry.canonical_name("rwCheckbox"),
            Some("RatWidgetCheckbox")
        );
        assert_eq!(
            registry.canonical_name("rwTextInput"),
            Some("RatWidgetTextInput")
        );
    }

    #[test]
    fn user_can_claim_unprefixed_short_name() {
        let mut registry = SchemaElementRegistry::core();
        registry
            .register_stateless("Button", &[], false, |_area, _buf, _node| Ok(()))
            .unwrap();
        assert_eq!(registry.canonical_name("Button"), Some("Button"));
        assert_eq!(
            registry.canonical_name("rwCheckbox"),
            Some("RatWidgetCheckbox")
        );
    }

    #[test]
    fn text_input_state_persists_across_renders() {
        let registry = SchemaElementRegistry::core();
        let mut states = NativeStateStore::default();
        let node = json!({"type":"rwTextInput","id":"name","props":{}});
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);

        registry
            .render_value_to_buffer_with_states(area, &mut buf, &node, &mut states)
            .unwrap();
        let state = states
            .get_mut::<rat_widget_text_input::RatWidgetTextInputState>("name")
            .unwrap();
        rat_widget_text_input::set_text_input_value_from_json(state, &json!("persistent")).unwrap();

        registry
            .render_value_to_buffer_with_states(area, &mut buf, &node, &mut states)
            .unwrap();
        assert_eq!(
            states
                .get::<rat_widget_text_input::RatWidgetTextInputState>("name")
                .unwrap()
                .text(),
            "persistent"
        );
    }

    #[test]
    fn same_widget_type_gets_independent_state_per_id() {
        let registry = SchemaElementRegistry::core();
        let mut states = NativeStateStore::default();
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);
        let a = json!({"type":"rwTextInput","id":"a","props":{}});
        let b = json!({"type":"rwTextInput","id":"b","props":{}});

        registry
            .render_value_to_buffer_with_states(area, &mut buf, &a, &mut states)
            .unwrap();
        registry
            .render_value_to_buffer_with_states(area, &mut buf, &b, &mut states)
            .unwrap();

        rat_widget_text_input::set_text_input_value_from_json(
            states
                .get_mut::<rat_widget_text_input::RatWidgetTextInputState>("a")
                .unwrap(),
            &json!("only-a"),
        )
        .unwrap();

        assert_eq!(
            states
                .get::<rat_widget_text_input::RatWidgetTextInputState>("a")
                .unwrap()
                .text(),
            "only-a"
        );
        assert_eq!(
            states
                .get::<rat_widget_text_input::RatWidgetTextInputState>("b")
                .unwrap()
                .text(),
            ""
        );
    }

    #[test]
    fn duplicate_registration_requires_explicit_replace() {
        let mut registry = SchemaElementRegistry::core();
        let duplicate =
            SchemaElementRegistration::stateless("RatatuiFill", |_area, _buf, _node| Ok(()))
                .aliases(&["rFill"]);
        assert!(registry.register(duplicate).is_err());

        let replacement =
            SchemaElementRegistration::stateless("RatatuiFill", |_area, _buf, _node| Ok(()))
                .aliases(&["rFill"]);
        registry.replace(replacement).unwrap();
        assert_eq!(registry.canonical_name("rFill"), Some("RatatuiFill"));
    }

    #[test]
    fn same_native_state_id_cannot_change_registered_type() {
        let registry = SchemaElementRegistry::core();
        let mut states = NativeStateStore::default();
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);
        let input = json!({"type":"rwTextInput","id":"same","props":{}});
        let checkbox = json!({"type":"rwCheckbox","id":"same","props":{}});

        registry
            .render_value_to_buffer_with_states(area, &mut buf, &input, &mut states)
            .unwrap();
        assert!(
            registry
                .render_value_to_buffer_with_states(area, &mut buf, &checkbox, &mut states)
                .is_err()
        );
        assert_eq!(states.type_name("same"), Some("RatWidgetTextInput"));
    }

    #[test]
    fn text_input_event_flows_through_registered_upstream_handler() {
        use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

        let registry = SchemaElementRegistry::core();
        let mut states = NativeStateStore::default();
        let node = json!({"type":"rwTextInput","id":"name","props":{}});
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);
        registry
            .render_value_to_buffer_with_states(area, &mut buf, &node, &mut states)
            .unwrap();

        let state = registry
            .native_state_for_node(&node, &mut states)
            .unwrap()
            .unwrap();
        let outcome = registry
            .handle_event(
                "rwTextInput",
                state,
                true,
                &Event::Key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE)),
            )
            .unwrap()
            .unwrap();
        assert!(outcome.consumed());

        let state = registry
            .native_state_for_node(&node, &mut states)
            .unwrap()
            .unwrap();
        assert_eq!(
            registry.read_value("rwTextInput", state).unwrap(),
            Some(json!("A"))
        );
    }

    #[test]
    fn checkbox_registration_exposes_expected_capabilities() {
        let registry = SchemaElementRegistry::core();
        let registration = registry.resolve("rwCheckbox").unwrap();
        let caps = registration.capabilities();
        assert!(caps.stateful);
        assert!(caps.render);
        assert!(caps.bind_value);
        assert!(caps.focus_projection);
        assert!(caps.event_handler);
        assert!(!caps.screen_cursor);
    }
}
