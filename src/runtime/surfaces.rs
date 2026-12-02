use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{ids::NodeId, layers::LayerId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSurface {
    pub source: NodeId,
    pub type_name: String,
    pub name: String,
    pub layer: LayerId,
    pub occurrence_order: usize,
    pub activation_order: u64,
    pub manual: bool,
    pub capture: bool,
}

impl ActiveSurface {
    pub fn key(&self) -> String {
        format!("{}.{}", self.source.as_str(), self.name)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SurfaceRuntime {
    #[serde(default)]
    active: BTreeSet<String>,
    #[serde(default)]
    activation: BTreeMap<String, u64>,
    #[serde(default = "default_sequence")]
    next_sequence: u64,
}

fn default_sequence() -> u64 {
    1
}

impl SurfaceRuntime {
    pub fn update_activation<I>(&mut self, keys: I)
    where
        I: IntoIterator<Item = String>,
    {
        let now = keys.into_iter().collect::<BTreeSet<_>>();
        for key in now.difference(&self.active) {
            let seq = self.next_sequence.max(1);
            self.next_sequence = seq.saturating_add(1);
            self.activation.insert(key.clone(), seq);
        }
        self.active = now;
    }

    pub fn activation(&self, key: &str) -> u64 {
        self.activation.get(key).copied().unwrap_or(0)
    }
}
