use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedColor {
    pub modified_secs: u64,
    pub modified_nanos: u32,
    #[serde(default)]
    pub rgb: Option<[u8; 3]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ColorCache {
    #[serde(default)]
    pub entries: BTreeMap<String, CachedColor>,
}
