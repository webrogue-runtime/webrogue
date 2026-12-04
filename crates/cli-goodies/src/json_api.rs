use std::sync::atomic::{AtomicBool, Ordering};

use schemars::JsonSchema;
use serde::Serialize;

static IS_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn enable_json_api() {
    IS_ENABLED.store(true, Ordering::SeqCst);
}

pub fn is_json_api_enabled() -> bool {
    IS_ENABLED.load(Ordering::SeqCst)
}

#[derive(Serialize, Debug, JsonSchema)]
pub enum JsonApiResponse {
    #[serde(rename = "message")]
    Message { level: MessageLevel, text: String },
    #[serde(rename = "step")]
    Step { text: String },
}

#[derive(Serialize, Debug, JsonSchema)]
pub enum MessageLevel {
    #[serde(rename = "note")]
    Note,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "error")]
    Error,
}

impl JsonApiResponse {
    pub fn write(&self) {
        let json = serde_json::to_string(self).expect("Response should be serializable to JSON");
        println!("{}", json);
    }
}
