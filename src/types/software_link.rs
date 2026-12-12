use serde::{Deserialize, Serialize};

use crate::types::SoftwareType;

#[derive(Serialize, Deserialize, Clone, Debug, Eq, Hash, PartialEq)]
pub struct SoftwareLink {
    typ: SoftwareType,
    name: String,
    version: String,
}

impl SoftwareLink {
    pub fn new(typ: SoftwareType, name: String, version: String) -> SoftwareLink {
        SoftwareLink { typ, name, version }
    }

    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn get_software_type(&self) -> &SoftwareType {
        &self.typ
    }

    pub fn get_version(&self) -> &str {
        &self.version
    }

}
