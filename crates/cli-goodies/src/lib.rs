use schemars::JsonSchema;
use serde::Serialize;
use std::io::{Write as _, stderr};
mod json_api;
mod select;
mod spinners;
mod stepping;
mod thread;

pub use inquire;
pub use json_api::{JsonApiResponse, enable_json_api, is_json_api_enabled};
pub use select::select;
pub use spinners::SpinnerType;
pub use stepping::Step;

use crate::thread::Command;

pub fn write_error(err: &str) {
    Command::PrintRawError(err.to_owned()).dispatch();
}
pub fn error(message: &str) {
    Command::PrintMessage(MessageLevel::Error, message.to_owned()).dispatch();
}
pub fn warning(message: &str) {
    Command::PrintMessage(MessageLevel::Warning, message.to_owned()).dispatch();
}
pub fn note(message: &str) {
    Command::PrintMessage(MessageLevel::Note, message.to_owned()).dispatch();
}

pub fn step<T, E>(
    message: String,
    spinner: SpinnerType,
    func: impl FnOnce(&Step) -> Result<T, E>,
) -> Result<T, E> {
    // let state = step_start(message);
    let step = Step::new(message, spinner);
    Command::StartStep(step.clone()).dispatch();
    let result = func(&step);
    Command::StopStep(step, result.is_ok()).dispatch();
    result
}

pub async fn step_async<T, E, Fut: Future<Output = Result<T, E>>>(
    message: String,
    spinner: SpinnerType,
    future: impl FnOnce(&Step) -> Fut,
) -> Result<T, E> {
    let step = Step::new(message, spinner);
    Command::StartStep(step.clone()).dispatch();
    let result = (future)(&step).await;
    Command::StopStep(step, result.is_ok()).dispatch();
    result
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

pub(crate) fn write_raw_stderr(data: &str) {
    let mut stderr = stderr().lock();
    let _ = stderr.write_all(data.as_bytes());
    let _ = stderr.flush();
}
