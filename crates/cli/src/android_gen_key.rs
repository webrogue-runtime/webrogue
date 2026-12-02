use std::path::PathBuf;

use clap::Args;

#[derive(Args, Debug, Clone)]
pub struct AndroidKeygen {
    pub output: PathBuf,
    pub alias: String,
    pub password: String,
    #[arg(long, default_value = "Android Release Key")]
    pub common_name: String,
    #[arg(long)]
    pub organization_name: Option<String>,
    #[arg(long)]
    pub country_name: Option<String>,
}

impl AndroidKeygen {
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
