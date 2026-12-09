use anyhow::Context;
use schemars::JsonSchema;
use serde::Deserialize;
use webrogue_cli_goodies::enable_json_api;

#[derive(Deserialize, Debug, JsonSchema)]
pub enum Request {
    #[cfg(feature = "compile")]
    #[serde(rename = "compile")]
    Compile {
        cache: Option<std::path::PathBuf>,
        command: webrogue_app_builder::Commands,
    },
    #[cfg(feature = "compile")]
    #[serde(rename = "android-gen-key")]
    AndroidGenKey {
        command: crate::android_gen_key::AndroidGenKeyCommand,
    },
}

#[allow(unreachable_code)]
pub fn run() -> anyhow::Result<()> {
    enable_json_api();
    let mut request = "".to_string();
    std::io::stdin().read_line(&mut request)?;
    let request = serde_json::from_str::<Request>(&request)
        .context("unable to parse JSON API request form stdin")?;

    match request {
        #[cfg(feature = "compile")]
        Request::Compile { cache, command } => command.run(cache.as_ref())?,
        #[cfg(feature = "compile")]
        Request::AndroidGenKey { command } => command.run()?,
    };

    Ok(())
}
