use std::collections::{BTreeMap, BTreeSet, VecDeque};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::registry::SchemaElementRegistry;

use super::{identity::OccurrenceHandle, ids::NodeId, resolved::ResolvedSchemaTree};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusGroup {
    pub id: String,
    pub order: i64,
    pub declaration_order: usize,
    #[serde(default)]
    pub trap_focus: bool,
    pub remembered: Option<NodeId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusNode {
    pub id: NodeId,
    pub order: i64,
    pub order_explicit: bool,
    pub occurrence_order: usize,
    pub group: String,
    pub focusable: bool,
    pub available: bool,
    pub eligible: bool,
    pub occurrence: OccurrenceHandle,
    pub trap_owner_group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrapActivation {
    pub owner: NodeId,
    pub group: String,
    pub return_focus: Option<NodeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusRequest {
    Direct(NodeId),
    Next,
    Previous,
    NextGroup,
    PreviousGroup,
    Blur,
    Force(NodeId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusLifecycleKind {
    Blur,
    Focus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusLifecycleEvent {
    pub kind: FocusLifecycleKind,
    pub target: NodeId,
    pub related_target: Option<NodeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusTransition {
    pub from: Option<NodeId>,
    pub to: Option<NodeId>,
    pub reason: String,
    pub changed: bool,
    pub vetoed: bool,
}

impl FocusTransition {
    fn unchanged(current: Option<NodeId>, reason: impl Into<String>, vetoed: bool) -> Self {
        Self {
            from: current.clone(),
            to: current,
            reason: reason.into(),
            changed: false,
            vetoed,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FocusManager {
    nodes: Vec<FocusNode>,
    groups: Vec<FocusGroup>,
    current: Option<NodeId>,
    history: VecDeque<NodeId>,
    history_limit: usize,
    trap_stack: Vec<TrapActivation>,
}

/// Compatibility alias for code outside the runtime that still names the old
/// pre-Phase-7 type. Runtime policy is entirely `FocusManager` now.
pub type FocusTree = FocusManager;

#[derive(Debug, Clone, Default)]
struct ParsedFocus {
    enabled: Option<bool>,
    group: Option<String>,
    order: Option<i64>,
    explicit_group: bool,
}

impl FocusManager {
    pub fn from_resolved(
        schema: &Value,
        resolved: &ResolvedSchemaTree,
        elements: &SchemaElementRegistry,
        history_limit: usize,
    ) -> Result<Self> {
        let mut groups = parse_groups(schema)?;
        let group_index: BTreeMap<String, usize> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| (group.id.clone(), index))
            .collect();
        let trap_groups: BTreeSet<String> = groups
            .iter()
            .filter(|group| group.trap_focus)
            .map(|group| group.id.clone())
            .collect();

        let mut effective_group_by_occurrence = BTreeMap::<OccurrenceHandle, String>::new();
        let mut nodes = Vec::new();

        for (occurrence_order, resolved_node) in resolved.nodes().iter().enumerate() {
            let source = resolved
                .source_value(schema, resolved_node.occurrence)
                .unwrap_or(&resolved_node.value);
            let obj = source.as_object();
            let parsed = parse_focus(obj.and_then(|obj| obj.get("focus")));
            let inherited_group = resolved_node
                .parent
                .and_then(|parent| effective_group_by_occurrence.get(&parent).cloned())
                .unwrap_or_else(|| "main".to_string());
            let group = parsed
                .group
                .clone()
                .unwrap_or_else(|| inherited_group.clone());
            if !group_index.contains_key(&group) {
                bail!("focus element references unknown focus group `{group}`");
            }
            effective_group_by_occurrence.insert(resolved_node.occurrence, group.clone());

            let focusable_default = resolved_node
                .type_name
                .as_deref()
                .and_then(|ty| elements.resolve(ty))
                .map(|registration| registration.focusable_default_value())
                .unwrap_or(false);
            let focusable = parsed.enabled.unwrap_or(focusable_default);

            let trap_owner_group = if parsed.explicit_group
                && trap_groups.contains(&group)
                && inherited_group != group
            {
                Some(group.clone())
            } else {
                None
            };

            if trap_owner_group.is_some() && resolved_node.id.is_none() {
                bail!("focus-trap boundary for group `{group}` requires a stable element ID");
            }

            let Some(id) = resolved_node.id.clone() else {
                continue;
            };
            nodes.push(FocusNode {
                id,
                order: parsed.order.unwrap_or(0),
                order_explicit: parsed.order.is_some(),
                occurrence_order,
                group,
                focusable,
                available: resolved_node.effective_visible && resolved_node.effective_enabled,
                eligible: focusable
                    && resolved_node.effective_visible
                    && resolved_node.effective_enabled,
                occurrence: resolved_node.occurrence,
                trap_owner_group,
            });
        }

        for group in &mut groups {
            let mut candidates: Vec<&FocusNode> = nodes
                .iter()
                .filter(|node| node.group == group.id && node.eligible)
                .collect();
            candidates.sort_by_key(|node| (node.order, node.occurrence_order));
            group.remembered = candidates.first().map(|node| node.id.clone());
        }

        let initial = schema
            .get("focus")
            .and_then(Value::as_object)
            .and_then(|focus| focus.get("initial"))
            .and_then(Value::as_str)
            .map(NodeId::from);

        let mut manager = Self {
            nodes,
            groups,
            current: None,
            history: VecDeque::new(),
            history_limit,
            trap_stack: Vec::new(),
        };

        manager.activate_initial_traps();
        manager.current = initial
            .filter(|id| manager.is_focus_candidate(id))
            .filter(|id| manager.trap_allows(id))
            .or_else(|| manager.preferred_in_active_group());
        manager.remember_current();
        Ok(manager)
    }

    pub fn inherit_runtime_state(&mut self, previous: &FocusManager) {
        self.history = previous.history.clone();
        self.trim_history();

        let focus_nodes = &self.nodes;
        for group in &mut self.groups {
            if let Some(old) = previous.groups.iter().find(|old| old.id == group.id) {
                let valid = old.remembered.as_ref().is_some_and(|id| {
                    focus_nodes
                        .iter()
                        .any(|node| node.id == *id && node.eligible && node.group == group.id)
                });
                if valid {
                    group.remembered = old.remembered.clone();
                }
            }
        }

        let visible_owners: BTreeMap<NodeId, String> = self
            .nodes
            .iter()
            .filter(|node| node.available)
            .filter_map(|node| {
                node.trap_owner_group
                    .as_ref()
                    .map(|group| (node.id.clone(), group.clone()))
            })
            .collect();

        let mut removed_return = None;
        self.trap_stack = previous
            .trap_stack
            .iter()
            .filter_map(|entry| {
                if visible_owners.get(&entry.owner) == Some(&entry.group) {
                    Some(entry.clone())
                } else {
                    removed_return = entry.return_focus.clone().or(removed_return.clone());
                    None
                }
            })
            .collect();

        let previous_had_runtime = previous.current.is_some()
            || !previous.history.is_empty()
            || !previous.trap_stack.is_empty();
        let fresh_default = self
            .current
            .clone()
            .filter(|id| self.is_focus_candidate(id));
        let mut current = previous
            .current
            .clone()
            .filter(|id| self.is_focus_candidate(id));
        if current.is_none() && !previous_had_runtime {
            current = fresh_default.clone();
        }
        for node in self.nodes.clone() {
            let Some(group) = node.trap_owner_group.clone() else {
                continue;
            };
            if !node.available || self.trap_stack.iter().any(|entry| entry.owner == node.id) {
                continue;
            }
            self.trap_stack.push(TrapActivation {
                owner: node.id,
                group,
                return_focus: current.clone(),
            });
        }

        if self.trap_stack.is_empty() {
            current = removed_return
                .filter(|id| self.is_focus_candidate(id))
                .or(current)
                .or_else(|| self.restore_from_history())
                .or(fresh_default)
                .or_else(|| self.preferred_in_group("main"));
        } else if !current.as_ref().is_some_and(|id| self.trap_allows(id)) {
            current = self.preferred_in_active_group();
        }
        self.current = current;
        self.remember_current();
    }

    pub fn nodes(&self) -> &[FocusNode] {
        &self.nodes
    }
    pub fn groups(&self) -> &[FocusGroup] {
        &self.groups
    }
    pub fn trap_stack(&self) -> &[TrapActivation] {
        &self.trap_stack
    }
    pub fn current(&self) -> Option<&NodeId> {
        self.current.as_ref()
    }
    pub fn history(&self) -> &VecDeque<NodeId> {
        &self.history
    }

    pub fn is_focus_candidate(&self, id: &NodeId) -> bool {
        self.nodes
            .iter()
            .any(|node| node.id == *id && node.eligible)
    }

    pub fn set_focus(&mut self, id: NodeId) -> bool {
        self.request(FocusRequest::Direct(id), "legacy-direct", |_| false)
            .changed
    }

    pub fn clear(&mut self) {
        self.current = None;
    }

    pub fn first_in_layer(&mut self, _layer: Option<&super::layers::LayerId>) -> Option<NodeId> {
        let target = self.preferred_in_active_group();
        if let Some(target) = target.clone() {
            let _ = self.request(FocusRequest::Direct(target), "legacy-first", |_| false);
        }
        self.current.clone()
    }

    pub fn next(
        &mut self,
        _layer: Option<&super::layers::LayerId>,
        _group: Option<&str>,
    ) -> Option<NodeId> {
        let _ = self.request(FocusRequest::Next, "legacy-next", |_| false);
        self.current.clone()
    }

    pub fn previous(
        &mut self,
        _layer: Option<&super::layers::LayerId>,
        _group: Option<&str>,
    ) -> Option<NodeId> {
        let _ = self.request(FocusRequest::Previous, "legacy-previous", |_| false);
        self.current.clone()
    }

    pub fn request<F>(
        &mut self,
        request: FocusRequest,
        reason: impl Into<String>,
        mut veto: F,
    ) -> FocusTransition
    where
        F: FnMut(&FocusLifecycleEvent) -> bool,
    {
        let reason = reason.into();
        match request {
            FocusRequest::Direct(target) => self.request_direct(target, reason, false, &mut veto),
            FocusRequest::Force(target) => self.request_direct(target, reason, true, &mut veto),
            FocusRequest::Blur => self.request_blur(reason, false, &mut veto),
            FocusRequest::Next => self.request_traversal(1, reason, &mut veto),
            FocusRequest::Previous => self.request_traversal(-1, reason, &mut veto),
            FocusRequest::NextGroup => self.request_group_traversal(1, reason, &mut veto),
            FocusRequest::PreviousGroup => self.request_group_traversal(-1, reason, &mut veto),
        }
    }

    fn request_direct<F>(
        &mut self,
        target: NodeId,
        reason: String,
        force: bool,
        veto: &mut F,
    ) -> FocusTransition
    where
        F: FnMut(&FocusLifecycleEvent) -> bool,
    {
        let from = self.current.clone();
        if from.as_ref() == Some(&target) {
            return FocusTransition::unchanged(from, reason, false);
        }
        if !self.is_focus_candidate(&target) || (!force && !self.trap_allows(&target)) {
            return FocusTransition::unchanged(from, reason, false);
        }
        if !force {
            if let Some(old) = from.as_ref() {
                if veto(&FocusLifecycleEvent {
                    kind: FocusLifecycleKind::Blur,
                    target: old.clone(),
                    related_target: Some(target.clone()),
                }) {
                    return FocusTransition::unchanged(from, reason, true);
                }
            }
            if veto(&FocusLifecycleEvent {
                kind: FocusLifecycleKind::Focus,
                target: target.clone(),
                related_target: from.clone(),
            }) {
                return FocusTransition::unchanged(from, reason, true);
            }
        }
        self.commit(from, Some(target), reason)
    }

    fn request_blur<F>(&mut self, reason: String, force: bool, veto: &mut F) -> FocusTransition
    where
        F: FnMut(&FocusLifecycleEvent) -> bool,
    {
        let from = self.current.clone();
        let Some(old) = from.clone() else {
            return FocusTransition::unchanged(None, reason, false);
        };
        if !force
            && veto(&FocusLifecycleEvent {
                kind: FocusLifecycleKind::Blur,
                target: old,
                related_target: None,
            })
        {
            return FocusTransition::unchanged(from, reason, true);
        }
        self.commit(from, None, reason)
    }

    fn request_traversal<F>(
        &mut self,
        delta: isize,
        reason: String,
        veto: &mut F,
    ) -> FocusTransition
    where
        F: FnMut(&FocusLifecycleEvent) -> bool,
    {
        let from = self.current.clone();
        if let Some(old) = from.as_ref() {
            if veto(&FocusLifecycleEvent {
                kind: FocusLifecycleKind::Blur,
                target: old.clone(),
                related_target: None,
            }) {
                return FocusTransition::unchanged(from, reason, true);
            }
        }
        let group = self
            .active_trap_group()
            .map(str::to_string)
            .or_else(|| {
                from.as_ref()
                    .and_then(|id| self.node(id).map(|node| node.group.clone()))
            })
            .unwrap_or_else(|| "main".to_string());
        let candidates = self.ordered_candidates(&group);
        if candidates.is_empty() {
            return FocusTransition::unchanged(from, reason, false);
        }
        let start = from
            .as_ref()
            .and_then(|id| candidates.iter().position(|candidate| candidate == id));
        for step in 1..=candidates.len() {
            let index = match start {
                Some(index) => (index as isize + delta * step as isize)
                    .rem_euclid(candidates.len() as isize) as usize,
                None if delta >= 0 => step - 1,
                None => candidates.len() - step,
            };
            let target = candidates[index].clone();
            if from.as_ref() == Some(&target) {
                continue;
            }
            if veto(&FocusLifecycleEvent {
                kind: FocusLifecycleKind::Focus,
                target: target.clone(),
                related_target: from.clone(),
            }) {
                continue;
            }
            return self.commit(from, Some(target), reason);
        }
        FocusTransition::unchanged(from, reason, false)
    }

    fn request_group_traversal<F>(
        &mut self,
        delta: isize,
        reason: String,
        veto: &mut F,
    ) -> FocusTransition
    where
        F: FnMut(&FocusLifecycleEvent) -> bool,
    {
        let from = self.current.clone();
        if self.active_trap_group().is_some() {
            return FocusTransition::unchanged(from, reason, false);
        }
        if let Some(old) = from.as_ref() {
            if veto(&FocusLifecycleEvent {
                kind: FocusLifecycleKind::Blur,
                target: old.clone(),
                related_target: None,
            }) {
                return FocusTransition::unchanged(from, reason, true);
            }
        }
        let groups = self.ordered_eligible_groups();
        if groups.is_empty() {
            return FocusTransition::unchanged(from, reason, false);
        }
        let current_group = from
            .as_ref()
            .and_then(|id| self.node(id).map(|node| node.group.as_str()))
            .unwrap_or("main");
        let start = groups
            .iter()
            .position(|group| group == current_group)
            .unwrap_or(0);
        for step in 1..=groups.len() {
            let idx =
                (start as isize + delta * step as isize).rem_euclid(groups.len() as isize) as usize;
            let group = &groups[idx];
            let target = self.remembered_or_first(group);
            let Some(target) = target else {
                continue;
            };
            if veto(&FocusLifecycleEvent {
                kind: FocusLifecycleKind::Focus,
                target: target.clone(),
                related_target: from.clone(),
            }) {
                continue;
            }
            return self.commit(from, Some(target), reason);
        }
        FocusTransition::unchanged(from, reason, false)
    }

    fn commit(
        &mut self,
        from: Option<NodeId>,
        to: Option<NodeId>,
        reason: String,
    ) -> FocusTransition {
        if from == to {
            return FocusTransition::unchanged(from, reason, false);
        }
        if let Some(old) = from.as_ref() {
            self.history.push_back(old.clone());
            self.trim_history();
        }
        self.current = to.clone();
        self.remember_current();
        FocusTransition {
            from,
            to,
            reason,
            changed: true,
            vetoed: false,
        }
    }

    fn trim_history(&mut self) {
        while self.history.len() > self.history_limit {
            self.history.pop_front();
        }
    }

    fn restore_from_history(&mut self) -> Option<NodeId> {
        while let Some(candidate) = self.history.pop_back() {
            if self.is_focus_candidate(&candidate) && self.trap_allows(&candidate) {
                return Some(candidate);
            }
        }
        None
    }

    fn active_trap_group(&self) -> Option<&str> {
        self.trap_stack.last().map(|entry| entry.group.as_str())
    }

    fn trap_allows(&self, id: &NodeId) -> bool {
        self.active_trap_group()
            .map_or(true, |group| self.is_focus_candidate_in_group(id, group))
    }

    fn node(&self, id: &NodeId) -> Option<&FocusNode> {
        self.nodes.iter().find(|node| node.id == *id)
    }

    fn is_focus_candidate_in_group(&self, id: &NodeId, group: &str) -> bool {
        self.nodes
            .iter()
            .any(|node| node.id == *id && node.eligible && node.group == group)
    }

    fn ordered_candidates(&self, group: &str) -> Vec<NodeId> {
        let mut nodes: Vec<&FocusNode> = self
            .nodes
            .iter()
            .filter(|node| node.eligible && node.group == group)
            .collect();
        nodes.sort_by_key(|node| (node.order, node.occurrence_order));
        nodes.into_iter().map(|node| node.id.clone()).collect()
    }

    fn ordered_eligible_groups(&self) -> Vec<String> {
        let mut groups: Vec<&FocusGroup> = self
            .groups
            .iter()
            .filter(|group| !self.ordered_candidates(&group.id).is_empty())
            .collect();
        groups.sort_by_key(|group| (group.order, group.declaration_order));
        groups.into_iter().map(|group| group.id.clone()).collect()
    }

    fn remembered_or_first(&self, group: &str) -> Option<NodeId> {
        self.groups
            .iter()
            .find(|entry| entry.id == group)
            .and_then(|entry| entry.remembered.clone())
            .filter(|id| self.is_focus_candidate_in_group(id, group))
            .or_else(|| self.ordered_candidates(group).into_iter().next())
    }

    fn preferred_in_group(&self, group: &str) -> Option<NodeId> {
        self.remembered_or_first(group)
    }

    fn preferred_in_active_group(&self) -> Option<NodeId> {
        self.active_trap_group()
            .and_then(|group| self.preferred_in_group(group))
            .or_else(|| self.preferred_in_group("main"))
            .or_else(|| {
                self.ordered_eligible_groups()
                    .into_iter()
                    .find_map(|group| self.preferred_in_group(&group))
            })
    }

    fn remember_current(&mut self) {
        let Some(current) = self.current.clone() else {
            return;
        };
        let Some(group_id) = self.node(&current).map(|node| node.group.clone()) else {
            return;
        };
        if let Some(group) = self.groups.iter_mut().find(|group| group.id == group_id) {
            group.remembered = Some(current);
        }
    }

    fn activate_initial_traps(&mut self) {
        let mut return_focus = self.current.clone();
        for node in self.nodes.clone() {
            let Some(group) = node.trap_owner_group.clone() else {
                continue;
            };
            if !node.available {
                continue;
            }
            self.trap_stack.push(TrapActivation {
                owner: node.id,
                group,
                return_focus: return_focus.clone(),
            });
            return_focus = self.preferred_in_active_group();
        }
    }
}

fn parse_groups(schema: &Value) -> Result<Vec<FocusGroup>> {
    let mut groups = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(items) = schema
        .get("focus")
        .and_then(Value::as_object)
        .and_then(|focus| focus.get("groups"))
        .and_then(Value::as_array)
    {
        for (declaration_order, item) in items.iter().enumerate() {
            let (id, order, trap_focus) = if let Some(obj) = item.as_object() {
                let Some(id) = obj.get("id").and_then(Value::as_str) else {
                    continue;
                };
                (
                    id.to_string(),
                    obj.get("order").and_then(Value::as_i64).unwrap_or(0),
                    obj.get("trap_focus")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
            } else if let Some(text) = item.as_str() {
                let mut parts = text.split(':');
                let Some(id) = parts.next().filter(|id| !id.is_empty()) else {
                    continue;
                };
                let order = parts
                    .next()
                    .and_then(|value| value.parse::<i64>().ok())
                    .unwrap_or(0);
                let trap_focus = parts
                    .next()
                    .map(|value| value.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
                (id.to_string(), order, trap_focus)
            } else {
                continue;
            };
            if !seen.insert(id.clone()) {
                bail!("duplicate focus group `{id}`");
            }
            groups.push(FocusGroup {
                id,
                order,
                declaration_order,
                trap_focus,
                remembered: None,
            });
        }
    }
    if seen.insert("main".to_string()) {
        groups.insert(
            0,
            FocusGroup {
                id: "main".to_string(),
                order: 0,
                declaration_order: 0,
                trap_focus: false,
                remembered: None,
            },
        );
        for (index, group) in groups.iter_mut().enumerate() {
            group.declaration_order = index;
        }
    }
    Ok(groups)
}

fn parse_focus(value: Option<&Value>) -> ParsedFocus {
    let Some(value) = value else {
        return ParsedFocus::default();
    };
    match value {
        Value::Bool(enabled) => ParsedFocus {
            enabled: Some(*enabled),
            ..Default::default()
        },
        Value::Number(number) => ParsedFocus {
            enabled: Some(true),
            order: number.as_i64(),
            ..Default::default()
        },
        Value::String(text) => parse_focus_string(text),
        Value::Object(obj) => ParsedFocus {
            enabled: obj.get("enabled").and_then(Value::as_bool),
            group: obj.get("group").and_then(Value::as_str).map(str::to_string),
            order: obj.get("order").and_then(Value::as_i64),
            explicit_group: obj.get("group").and_then(Value::as_str).is_some(),
        },
        _ => ParsedFocus::default(),
    }
}

fn parse_focus_string(text: &str) -> ParsedFocus {
    let text = text.trim();
    if text.eq_ignore_ascii_case("false") {
        return ParsedFocus {
            enabled: Some(false),
            ..Default::default()
        };
    }
    if text.eq_ignore_ascii_case("true") {
        return ParsedFocus {
            enabled: Some(true),
            ..Default::default()
        };
    }
    if let Ok(order) = text.parse::<i64>() {
        return ParsedFocus {
            enabled: Some(true),
            order: Some(order),
            ..Default::default()
        };
    }
    if let Some((group, order)) = text.rsplit_once(':') {
        if let Ok(order) = order.trim().parse::<i64>() {
            return ParsedFocus {
                enabled: Some(true),
                group: Some(group.trim().to_string()),
                order: Some(order),
                explicit_group: true,
            };
        }
    }
    ParsedFocus {
        group: Some(text.to_string()),
        explicit_group: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        registry::SchemaElementRegistry,
        runtime::{
            BreakpointSet, LayerStack, normalize_structural_schema, prepare_schema_identity,
        },
    };
    use serde_json::json;

    fn manager(mut schema: Value) -> FocusManager {
        let registry = SchemaElementRegistry::core();
        normalize_structural_schema(&mut schema).unwrap();
        let identity = prepare_schema_identity(&mut schema, &registry).unwrap();
        let layers = LayerStack::from_schema(&schema);
        let breakpoints = BreakpointSet::from_schema(&schema).unwrap();
        let resolved =
            ResolvedSchemaTree::resolve(&schema, &identity, &layers, &breakpoints).unwrap();
        FocusManager::from_resolved(&schema, &resolved, &registry, 200).unwrap()
    }

    #[test]
    fn shorthand_and_group_order_parse() {
        let focus = manager(json!({
            "focus": {"groups":[{"id":"secondary","order":20}]},
            "nodes": {
                "a":{"type":"rwTextInput","focus":true},
                "b":{"type":"rwTextInput","focus":"secondary:10"}
            },
            "layers":[{"id":"base","root":{"type":"yOverlay","children":[{"ref":"a"},{"ref":"b"}]}}]
        }));
        assert_eq!(focus.nodes().len(), 2);
        assert_eq!(
            focus
                .nodes()
                .iter()
                .find(|n| n.id.as_str() == "b")
                .unwrap()
                .group,
            "secondary"
        );
    }

    #[test]
    fn next_skips_focus_veto_candidate() {
        let mut focus = manager(json!({
            "nodes": {
                "a":{"type":"rwTextInput","focus":true},
                "b":{"type":"rwTextInput","focus":true},
                "c":{"type":"rwTextInput","focus":true}
            },
            "layers":[{"id":"base","root":{"type":"yOverlay","children":[{"ref":"a"},{"ref":"b"},{"ref":"c"}]}}]
        }));
        focus.current = Some(NodeId::from("a"));
        let change = focus.request(FocusRequest::Next, "tab", |event| {
            event.kind == FocusLifecycleKind::Focus && event.target.as_str() == "b"
        });
        assert!(change.changed);
        assert_eq!(focus.current().unwrap().as_str(), "c");
    }

    #[test]
    fn blur_veto_stops_direct_transition() {
        let mut focus = manager(json!({
            "nodes": {"a":{"type":"rwTextInput","focus":true},"b":{"type":"rwTextInput","focus":true}},
            "layers":[{"id":"base","root":{"type":"yOverlay","children":[{"ref":"a"},{"ref":"b"}]}}]
        }));
        focus.current = Some(NodeId::from("a"));
        let change = focus.request(FocusRequest::Direct(NodeId::from("b")), "direct", |event| {
            event.kind == FocusLifecycleKind::Blur
        });
        assert!(change.vetoed);
        assert_eq!(focus.current().unwrap().as_str(), "a");
    }
}
