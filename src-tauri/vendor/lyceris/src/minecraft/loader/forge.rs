use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::PathBuf,
    pin::Pin,
};

use crate::{
    json::version::meta::{
        custom::{CustomMeta, Data, Installer, Library},
        vanilla::{self, VersionMeta},
    },
    minecraft::{config::Config, emitter::Emitter, parse::parse_lib_path},
    util::extract::{extract_specific_directory, extract_specific_file},
};

use super::{verified_installer, Loader};

const INSTALLER_JAR_ENDPOINT: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge/{loader_version}/forge-{loader_version}-installer.jar";

/// The `Forge` loader implementation for managing Minecraft installations
/// using the Forge loader.
pub struct Forge(pub String);

impl From<Forge> for Box<dyn Loader> {
    /// Converts a `Forge` instance into a boxed `Loader`.
    ///
    /// # Parameters
    /// - `value`: The `Forge` instance to convert.
    ///
    /// # Returns
    /// A boxed `Loader` instance.
    fn from(value: Forge) -> Self {
        Box::new(value)
    }
}

impl Loader for Forge {
    /// Merges the configuration and version metadata with the Forge-specific
    /// data.
    ///
    /// # Parameters
    /// - `config`: The configuration for the installation process.
    /// - `meta`: The version metadata to be merged.
    /// - `emitter`: An optional emitter for logging progress.
    ///
    /// # Returns
    /// A future that resolves to the updated version metadata.
    fn merge<'a>(
        &'a self,
        config: &'a Config<()>,
        mut meta: VersionMeta,
        emitter: Option<&'a Emitter>,
    ) -> Pin<Box<dyn Future<Output = crate::Result<VersionMeta>> + Send + 'a>> {
        Box::pin(async move {
            let version_name = config
                .version_name
                .as_ref()
                .map(|name| name.to_owned())
                .or_else(|| Some(format!("{}-{}", config.version, self.0)))
                .unwrap_or_else(|| config.version.to_string());

            verified_installer::validate_coordinate(&version_name)?;
            let installer = verified_installer::fetch(INSTALLER_JAR_ENDPOINT, &version_name, emitter).await?;
            let installer_path = installer.path();
            let mut profile: Installer = verified_installer::read_json(&installer_path, "install_profile.json")?;
            let version: CustomMeta = verified_installer::read_json(&installer_path, "version.json")?;

            let libraries = config.game_dir.canonicalize()?.join("libraries");
            extract_specific_directory(&installer_path, "maven", &libraries)?;
            process_data(config, &installer_path, &libraries, &mut profile.data).await?;

            meta.data = Some(merge_data(
                config,
                &meta,
                profile.data.unwrap_or_default(),
                config
                    .game_dir
                    .join("versions")
                    .join(&version_name)
                    .join(format!("{}.jar", version_name)),
            ));

            meta.processors = profile.processors;


            meta.libraries.retain(|lib| {
                version
                    .libraries
                    .iter()
                    .all(|v_lib| v_lib.name.split(':').nth(1) != lib.name.split(':').nth(1))
            });

            let mut seen = HashSet::new();

            meta.libraries
                .extend(merge_libraries(config, version.libraries, &mut seen, false));
            meta.libraries.extend(merge_libraries(
                config,
                profile.libraries,
                &mut seen,
                true,
            ));

            if let Some(ref mut arguments) = meta.arguments {
                if let Some(jvm) = version.arguments.jvm {
                    arguments.jvm.extend(jvm);
                }
                if let Some(game) = version.arguments.game {
                    arguments.game.extend(game);
                }
            }

            meta.main_class = version.main_class;

            Ok(meta)
        })
    }

    fn get_version(&self) -> String {
        self.0.to_string()
    }
}

fn merge_data(
    config: &Config<impl Loader>,
    meta: &VersionMeta,
    installer_data: HashMap<String, Data>,
    version_path: PathBuf,
) -> HashMap<String, Data> {
    [
        (
            "SIDE".to_string(),
            Data {
                client: "client".to_string(),
                server: "".to_string(),
            },
        ),
        (
            "MINECRAFT_VERSION".to_string(),
            Data {
                client: meta.id.clone(),
                server: "".to_string(),
            },
        ),
        (
            "ROOT".to_string(),
            Data {
                client: config.game_dir.to_string_lossy().into_owned(),
                server: "".to_string(),
            },
        ),
        (
            "LIBRARY_DIR".to_string(),
            Data {
                client: config
                    .game_dir
                    .join("libraries")
                    .to_string_lossy()
                    .into_owned(),
                server: "".to_string(),
            },
        ),
        (
            "MINECRAFT_JAR".to_string(),
            Data {
                client: version_path.to_string_lossy().into_owned(),
                server: "".to_string(),
            },
        ),
    ]
    .into_iter()
    .chain(installer_data)
    .collect()
}

async fn process_data(
    config: &Config<impl Loader>,
    installer_path: &std::path::PathBuf,
    libraries: &std::path::Path,
    data: &mut Option<HashMap<String, Data>>,
) -> crate::Result<()> {
    if let Some(ref mut data) = data {
        for value in data.values_mut() {
            if value.client.starts_with('/') {
                let file_path = &value.client[1..];
                let file = file_path.rsplit('/').next().ok_or(crate::Error::NotFound(
                    "File not found for the processor".to_string(),
                ))?;
                let file_name = file.split('.').next().ok_or(crate::Error::NotFound(
                    "File name not found for the processor".to_string(),
                ))?;
                let ext = file.rsplit('.').next().ok_or(crate::Error::NotFound(
                    "File extension not found for the processor".to_string(),
                ))?;
                let path = format!(
                    "com.cubidron.lyceris:forge-installer-extracts:{}:{}@{}",
                    config.version, file_name, ext
                );

                extract_specific_file(
                    installer_path,
                    file_path,
                    &libraries.join(parse_lib_path(&path)?),
                )?;

                value.client = format!("[{}]", path);
            }
        }
    }
    Ok(())
}

fn merge_libraries(
    config: &Config<impl Loader>,
    libraries: Vec<Library>,
    seen: &mut HashSet<String>,
    skip_args: bool,
) -> Vec<vanilla::Library> {
    libraries
        .into_iter()
        .filter_map(|lib| {
            if !seen.insert(lib.name.clone()) {
                return None;
            }

            if let Some(url) = lib.url {
                let path = parse_lib_path(&lib.name).ok()?;
                return Some(vanilla::Library {
                    downloads: Some(vanilla::LibraryDownloads {
                        artifact: Some(vanilla::File {
                            path: Some(
                                config
                                    .get_libraries_path()
                                    .join(&path)
                                    .to_string_lossy()
                                    .into_owned(),
                            ),
                            sha1: lib.sha1.unwrap_or_default(),
                            size: lib.size.unwrap_or_default(),
                            url: format!("{}/{}", url, path),
                        }),
                        classifiers: None,
                    }),
                    extract: None,
                    name: lib.name.clone(),
                    rules: None,
                    natives: None,
                    skip_args,
                });
            }

            if let Some(downloads) = lib.downloads {
                if let Some(artifact) = downloads.artifact {
                    if let Some(path) = artifact.path {
                        return Some(vanilla::Library {
                            downloads: Some(vanilla::LibraryDownloads {
                                artifact: Some(vanilla::File {
                                    path: Some(
                                        config
                                            .get_libraries_path()
                                            .join(path)
                                            .to_string_lossy()
                                            .into_owned(),
                                    ),
                                    sha1: lib.sha1.unwrap_or_default(),
                                    size: lib.size.unwrap_or_default(),
                                    url: artifact.url,
                                }),
                                classifiers: None,
                            }),
                            extract: None,
                            name: lib.name.clone(),
                            rules: None,
                            natives: None,
                            skip_args,
                        });
                    }
                }
            }

            None
        })
        .collect()
}
