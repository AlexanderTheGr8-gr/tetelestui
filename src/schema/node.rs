use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaNode {
    #[serde(rename = "type")]
    pub type_name: String,

    #[serde(default)]
    pub id: Option<String>,

    #[serde(default)]
    pub props: Value,

    #[serde(default)]
    pub children: Vec<SchemaNode>,
}
