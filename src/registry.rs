use crate::schema::SchemaNode;

pub struct WidgetRegistry;

impl WidgetRegistry {
    pub fn new() -> Self {
        Self
    }

    pub fn has_builder(&self, _node: &SchemaNode) -> bool {
        false
    }
}