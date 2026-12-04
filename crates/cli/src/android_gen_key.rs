use std::path::PathBuf;

use clap::Args;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Args, Debug, Clone, Deserialize, JsonSchema)]
pub struct AndroidGenKeyCommand {
    /// Path (usually with .p12 file extension) to put resulting PKCS12 keystore file to
    pub output: PathBuf,
    #[arg(long)]
    pub alias: String,
    #[arg(long)]
    pub password: String,
    /// Certificate common name
    #[arg(long, default_value = "Android Release Key")]
    pub common_name: String,
    /// Certificate organization name
    #[arg(long)]
    pub organization_name: Option<String>,
    /// Certificate country name (usually a two-letter code)
    #[arg(long)]
    pub country_name: Option<String>,
}

impl AndroidGenKeyCommand {
    pub fn run(&self) -> anyhow::Result<()> {
        let keystore = webrogue_android_apk::generate_pkcs12(
            &self.alias,
            &self.password,
            &self.common_name,
            self.organization_name.as_deref(),
            self.country_name.as_deref(),
        )?;
        std::fs::write(&self.output, keystore)?;
        Ok(())
    }
}
