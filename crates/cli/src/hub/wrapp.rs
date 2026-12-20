use std::{fs::File, io::SeekFrom, path::PathBuf};

use anyhow::Context as _;
use clap::Subcommand;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};
use webrogue_cli_goodies::{SpinnerType, step_async};
use webrogue_hub_client::{
    api_base_path::http_api_url,
    openapi::{
        apis::{configuration::Configuration, default_api},
        models,
    },
};
use webrogue_vfs::{ArchiveOptions, ArchiveWasmAction};

const PART_BATCH: usize = 50;

#[derive(Subcommand, Debug, Clone)]
pub enum WrappCommand {
    /// Upload a WRAPP to Webrogue Hub
    Upload {
        /// Path to the WRAPP file
        wrapp_path: PathBuf,
        /// Name shown in Webrogue Hub (defaults to one specified in config)
        #[arg(long)]
        name: Option<String>,
        /// Replace an existing WRAPP by ID instead of creating a new one. The
        /// WRAPP ID and its public URL are preserved.
        #[arg(long, conflicts_with = "name")]
        id: Option<String>,
        /// Keep WebAssembly as-is, without optimizations
        #[arg(long)]
        keep_wasm: bool,
    },
    /// Download a WRAPP from Webrogue Hub
    Download {
        /// WRAPP ID
        id: String,
        /// Output path (defaults to <name>.wrapp)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Publish an uploaded WRAPP, making it publicly visible
    Publish {
        /// WRAPP ID
        id: String,
    },
    /// List WRAPPs owned by the current user
    List,
    /// Delete a WRAPP from Webrogue Hub
    Delete {
        /// WRAPP ID
        id: String,
    },
}

pub async fn run(command: &WrappCommand, api_key: &str) -> anyhow::Result<()> {
    let configuration = configuration(api_key);
    match command {
        WrappCommand::Upload {
            wrapp_path,
            name,
            id,
            keep_wasm,
        } => {
            let keep_wasm = *keep_wasm;
            let wrapp_path = wrapp_path.clone();
            let (packed_wrapp, wrapp_name) = step_async(
                "Packing WRAPP file".to_string(),
                SpinnerType::Wrapp,
                move |_| async move {
                    tokio::task::spawn_blocking(move || -> anyhow::Result<(File, String)> {
                        let vfs = webrogue_vfs::VFS::build_from_path(&wrapp_path)?;
                        let mut packed_wrapp = tempfile::tempfile()?;
                        webrogue_vfs::archive(
                            &vfs,
                            &mut packed_wrapp,
                            ArchiveOptions {
                                wasm: if keep_wasm {
                                    ArchiveWasmAction::Keep
                                } else {
                                    ArchiveWasmAction::Modify(Box::new(|wasm| {
                                        let dir = tempfile::tempdir()?;
                                        let tmp1 = dir.path().join("in.wasm");
                                        let tmp2 = dir.path().join("out.wasm");
                                        Ok(Some(
                                            webrogue_wasm_processing::optimize(
                                                &wasm, &tmp1, &tmp2,
                                            )?
                                            .unwrap_or(wasm),
                                        ))
                                    }))
                                },
                            },
                        )?;
                        Ok((packed_wrapp, vfs.config().name.clone()))
                    })
                    .await?
                },
            )
            .await?;
            upload(
                &configuration,
                packed_wrapp,
                name.as_deref().unwrap_or(&wrapp_name),
                id.as_deref(),
            )
            .await?;
            Ok(())
        }
        WrappCommand::Download { id, output } => {
            download(&configuration, id, output.as_deref()).await
        }
        WrappCommand::Publish { id } => publish(&configuration, id).await,
        WrappCommand::List => list(&configuration).await,
        WrappCommand::Delete { id } => delete(&configuration, id).await,
    }
}

fn configuration(api_key: &str) -> Configuration {
    let mut configuration = Configuration::new();
    configuration.bearer_access_token = Some(api_key.to_owned());
    configuration.base_path = http_api_url();
    configuration
}

async fn upload(
    configuration: &Configuration,
    wrapp_file: File,
    name: &str,
    replace_id: Option<&str>,
) -> anyhow::Result<()> {
    let mut file = tokio::fs::File::from_std(wrapp_file);
    file.seek(SeekFrom::Start(0)).await?;
    let size = file
        .metadata()
        .await
        .context("Unable to stat temporary WRAPP file")?
        .len() as i64;
    anyhow::ensure!(size > 0, "temporary WRAPP file is empty");

    let created = if let Some(id) = replace_id {
        let _ = default_api::abort_wrapp_upload(configuration, id).await;
        step_async(
            "Starting WRAPP replacement".to_string(),
            SpinnerType::Upload,
            |_| async {
                default_api::replace_wrapp(
                    configuration,
                    id,
                    models::ReplaceWrappRequest::new(size),
                )
                .await
                .with_context(|| format!("Unable to start replacing the WRAPP {id}"))
            },
        )
        .await?
    } else {
        step_async(
            "Creating WRAPP".to_string(),
            SpinnerType::Upload,
            |_| async {
                default_api::create_wrapp(
                    configuration,
                    models::CreateWrappRequest::new(name.to_string(), size),
                )
                .await
                .context("Unable to create the WRAPP")
            },
        )
        .await?
    };
    let id = created.id.to_string();

    let result = {
        let created = created.clone();
        step_async("Uploading WRAPP".to_string(), SpinnerType::Upload, |step| {
            let step = step.clone();
            async move { upload_parts(configuration, &id, &created, &mut file, size, &step).await }
        })
        .await
    };
    let id = created.id.to_string();
    let wrapp = match result {
        Ok(wrapp) => wrapp,
        Err(error) => {
            // Do not leave a dangling multipart upload behind.
            let _ = default_api::abort_wrapp_upload(configuration, &id).await;
            return Err(error);
        }
    };

    webrogue_cli_goodies::note(&format!(
        "Uploaded (id: {}, name: {})",
        wrapp.id, wrapp.name
    ));
    Ok(())
}

async fn upload_parts(
    configuration: &Configuration,
    id: &str,
    created: &models::CreateWrappResponse,
    file: &mut tokio::fs::File,
    size: i64,
    step: &webrogue_cli_goodies::Step,
) -> anyhow::Result<models::WrappInfo> {
    let part_numbers: Vec<i32> = (1..=created.part_count).collect();
    let mut completed = Vec::with_capacity(part_numbers.len());

    for batch in part_numbers.chunks(PART_BATCH) {
        let response = default_api::get_wrapp_part_urls(
            configuration,
            id,
            models::PartUrlsRequest::new(batch.to_vec()),
        )
        .await
        .context("Unable to get presigned upload URLs")?;

        for part in response.urls {
            let start = (part.part_number as i64 - 1) * created.part_size;
            let end = (start + created.part_size).min(size);
            anyhow::ensure!(
                start >= 0 && start <= end && end <= size,
                "Invalid byte range for part {}",
                part.part_number
            );
            let mut body = vec![0u8; (end - start) as usize];

            file.seek(SeekFrom::Start(start as u64))
                .await
                .with_context(|| format!("Unable to seek to part {}", part.part_number))?;
            file.read_exact(&mut body)
                .await
                .with_context(|| format!("Unable to read part {}", part.part_number))?;

            let response = configuration
                .client
                .put(&part.url)
                .body(body)
                .send()
                .await
                .with_context(|| format!("Unable to upload part {}", part.part_number))?;
            anyhow::ensure!(
                response.status().is_success(),
                "Upload of part {} failed: {}",
                part.part_number,
                response.status()
            );

            let etag = response
                .headers()
                .get("etag")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
                .with_context(|| format!("Part {} did not return an ETag", part.part_number))?;

            completed.push(models::CompletedPart::new(part.part_number, etag));
            step.report_progress(completed.len() as f32 / part_numbers.len() as f32);
        }
    }

    completed.sort_by_key(|part| part.part_number);
    let response = default_api::complete_wrapp_upload(
        configuration,
        id,
        models::CompleteUploadRequest::new(completed),
    )
    .await
    .context("Unable to complete the upload")?;

    Ok(*response.wrapp)
}

async fn download(
    configuration: &Configuration,
    id: &str,
    output: Option<&std::path::Path>,
) -> anyhow::Result<()> {
    let wrapp = *default_api::get_wrapp(configuration, id)
        .await
        .context("Unable to get the WRAPP")?
        .wrapp;

    let url = match &wrapp.download_url {
        Some(url) => url.clone(),
        None => {
            default_api::get_wrapp_download_url(configuration, id)
                .await
                .context("Unable to get a download URL")?
                .url
        }
    };

    let response = configuration
        .client
        .get(url)
        .send()
        .await
        .context("Unable to download the WRAPP")?;
    anyhow::ensure!(
        response.status().is_success(),
        "Download failed: {}",
        response.status()
    );
    let data = response
        .bytes()
        .await
        .context("Unable to read the downloaded WRAPP")?;

    let output = output
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(&wrapp.name));
    std::fs::write(&output, &data)
        .with_context(|| format!("Unable to write {}", output.display()))?;

    webrogue_cli_goodies::note(&format!(
        "Downloaded {} to {}",
        wrapp.name,
        output.display()
    ));
    Ok(())
}

fn default_output_path(name: &str) -> PathBuf {
    if name.to_lowercase().ends_with(".wrapp") {
        PathBuf::from(name)
    } else {
        PathBuf::from(format!("{name}.wrapp"))
    }
}

async fn publish(configuration: &Configuration, id: &str) -> anyhow::Result<()> {
    let response = step_async("Publishing".to_string(), SpinnerType::Upload, |_| {
        default_api::publish_wrapp(configuration, id)
    })
    .await
    .context("Unable to get the WRAPP")?;

    webrogue_cli_goodies::note(&format!("Download URL: {}", response.url));
    Ok(())
}

async fn list(configuration: &Configuration) -> anyhow::Result<()> {
    let response = default_api::list_wrapps(configuration)
        .await
        .context("Unable to list WRAPPs")?;

    if response.wrapps.is_empty() {
        webrogue_cli_goodies::note(&format!("No WRAPPs uploaded yet"));
        return Ok(());
    }

    for wrapp in response.wrapps {
        let mut flags = Vec::new();
        if wrapp.is_public {
            flags.push("public");
        }
        if wrapp.is_example {
            flags.push("example");
        }
        let flags = if flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", flags.join(", "))
        };
        println!(
            "{}\t{}\t{} bytes{}",
            wrapp.id, wrapp.name, wrapp.size, flags
        );
    }
    Ok(())
}

async fn delete(configuration: &Configuration, id: &str) -> anyhow::Result<()> {
    default_api::delete_wrapp(configuration, id)
        .await
        .context("Unable to delete the WRAPP")?;
    webrogue_cli_goodies::note(&format!("Deleted {id}"));
    Ok(())
}
