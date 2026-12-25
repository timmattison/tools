//! The host of the plugins: one engine, and the load of a plugin folder.

use std::path::Path;
use std::sync::OnceLock;

use semver::{Version, VersionReq};
use wasmtime::component::{Component, Instance, InstancePre, Linker};
use wasmtime::{Cache, CacheConfig, Config, Engine, Store, Strategy};

use crate::abi;
use crate::error::{HostError, LoadError, LoadProblem};
use crate::manifest::{ComponentFile, Manifest, PluginFolder, PluginType};
use crate::plugin::{
    AnalyzerPlugin, FilterPlugin, InPlaceFilterPlugin, Loaded, Plugin, RendererPlugin,
    SpanFilterPlugin,
};
use crate::sandbox::{self, CallState, Limits, Sandbox};

#[cfg(test)]
mod tests;

/// The version of the WIT package `nle:plugin` in `wit/`, which is the version
/// of the plugin API.
pub const API_VERSION: Version = Version::new(0, 1, 2);

/// The directory of the cache of compiled plugins, below the cache directory of
/// the user.
const CACHE_DIRECTORY: [&str; 2] = ["nle", "wasmtime"];

/// The host of the plugins. A program has one, because each host has an engine
/// of its own.
pub struct Host {
    engine: Engine,
    linker: Linker<CallState>,
}

impl Host {
    /// The one host of this process. The first call makes it, with its cache of
    /// compiled code below `dirs::cache_dir()`. When the system names no such
    /// directory, each start of the process compiles its plugins again.
    ///
    /// # Errors
    ///
    /// Gives a [`HostError`] when the host does not start. Each later call gives
    /// the same error.
    pub fn shared() -> Result<&'static Self, &'static HostError> {
        static HOST: OnceLock<Result<Host, HostError>> = OnceLock::new();
        HOST.get_or_init(|| {
            let directory = dirs::cache_dir().map(|mut directory| {
                directory.extend(CACHE_DIRECTORY);
                directory
            });
            Self::new(directory.as_deref())
        })
        .as_ref()
    }

    /// A host with its cache of compiled code in `cache_directory`, or with no
    /// cache. An editor uses [`Host::shared`]. This function is for a test,
    /// which must not write to the cache of the user.
    ///
    /// # Errors
    ///
    /// Gives a [`HostError`] when the cache directory is not usable, or when the
    /// WASM runtime does not start.
    pub fn new(cache_directory: Option<&Path>) -> Result<Self, HostError> {
        let cache = cache_directory
            .map(|directory| {
                let mut config = CacheConfig::new();
                config.with_directory(directory);
                Cache::new(config).map_err(|error| HostError::Cache {
                    directory: directory.to_path_buf(),
                    reason: error.root_cause().to_string(),
                })
            })
            .transpose()?;
        let runtime = |error: wasmtime::Error| HostError::Runtime(format!("{error:#}"));
        // The threads proposal is off, because the crate feature `threads` of
        // wasmtime is off. Each of these settings keeps the answer of a plugin
        // the same on each machine, or bounds its work.
        let mut config = Config::new();
        config
            .strategy(Strategy::Cranelift)
            .cranelift_nan_canonicalization(true)
            .wasm_relaxed_simd(false)
            .consume_fuel(true)
            .epoch_interruption(true)
            .cache(cache);
        let engine = Engine::new(&config).map_err(runtime)?;
        let linker = sandbox::linker(&engine).map_err(runtime)?;
        Ok(Self { engine, linker })
    }

    /// Loads the plugin in `folder`. Each call of the plugin gets `limits`.
    ///
    /// The load makes one instance of the component, and drops it. Thus a
    /// component that does not agree with the WIT package fails here, and not in
    /// the middle of a render.
    ///
    /// # Errors
    ///
    /// Gives a [`LoadError`] when the manifest breaks a rule, when `entry` does
    /// not give a regular file inside the folder, or when its component does not
    /// agree with the API of this host.
    pub fn load(&self, folder: &Path, limits: Limits) -> Result<Plugin, LoadError> {
        self.load_folder(&PluginFolder::open(folder)?, limits)
    }

    /// Loads the plugin in `folder` as [`Host::load`] does, and does not read the
    /// manifest again. An editor that compares the names of its plugins
    /// first loads the same name that it compared.
    ///
    /// # Errors
    ///
    /// Gives a [`LoadError`] when `entry` does not give a regular file inside
    /// the folder, or when its component does not agree with the API of this host.
    pub fn load_folder(&self, folder: &PluginFolder, limits: Limits) -> Result<Plugin, LoadError> {
        self.load_read(folder.manifest(), &folder.read_component()?, limits)
    }

    /// Loads the plugin of `manifest` from the bytes of `component`, and does
    /// not read a file. An editor that compares the component first loads the
    /// same bytes that it compared.
    ///
    /// # Errors
    ///
    /// Gives a [`LoadError`] when the component does not agree with the API of
    /// this host.
    pub fn load_read(
        &self,
        manifest: &Manifest,
        component: &ComponentFile,
        limits: Limits,
    ) -> Result<Plugin, LoadError> {
        self.load_component(manifest.clone(), component, limits)
            .map_err(|problem| LoadError::Plugin {
                plugin: manifest.name().clone(),
                version: manifest.version().clone(),
                problem: Box::new(problem),
            })
    }

    fn load_component(
        &self,
        manifest: Manifest,
        file: &ComponentFile,
        limits: Limits,
    ) -> Result<Plugin, LoadProblem> {
        let plugin_type = manifest.plugin_type();
        let component =
            Component::new(&self.engine, file.bytes()).map_err(|error| LoadProblem::Component {
                path: file.path().to_path_buf(),
                reason: format!("{error:#}"),
            })?;
        self.check_api_version(&component, plugin_type)?;
        let instance = self
            .linker
            .instantiate_pre(&component)
            .map_err(|error| LoadProblem::Import(format!("{error:#}")))?;
        let loaded = Loaded::new(manifest, Sandbox::new(&self.engine, limits));
        Ok(match plugin_type {
            PluginType::InPlaceFilter => {
                use abi::in_place_filter::{
                    InPlaceFilterPlugin as Bindings, InPlaceFilterPluginPre,
                };
                check_instance(&loaded, &instance, |store, instance| {
                    Bindings::new(store, instance).map(drop)
                })?;
                let pre = InPlaceFilterPluginPre::new(instance).map_err(interface)?;
                Plugin::InPlaceFilter(InPlaceFilterPlugin::new(loaded, pre))
            }
            PluginType::SpanFilter => {
                use abi::span_filter::{SpanFilterPlugin as Bindings, SpanFilterPluginPre};
                check_instance(&loaded, &instance, |store, instance| {
                    Bindings::new(store, instance).map(drop)
                })?;
                let pre = SpanFilterPluginPre::new(instance).map_err(interface)?;
                Plugin::SpanFilter(SpanFilterPlugin::new(loaded, pre))
            }
            PluginType::Analyzer => {
                use abi::analyzer::{AnalyzerPlugin as Bindings, AnalyzerPluginPre};
                check_instance(&loaded, &instance, |store, instance| {
                    Bindings::new(store, instance).map(drop)
                })?;
                let pre = AnalyzerPluginPre::new(instance).map_err(interface)?;
                Plugin::Analyzer(AnalyzerPlugin::new(loaded, pre))
            }
            PluginType::Renderer => {
                use abi::renderer::{RendererPlugin as Bindings, RendererPluginPre};
                check_instance(&loaded, &instance, |store, instance| {
                    Bindings::new(store, instance).map(drop)
                })?;
                let pre = RendererPluginPre::new(instance).map_err(interface)?;
                Plugin::Renderer(RendererPlugin::new(loaded, pre))
            }
            PluginType::Filter => {
                use abi::filter::{FilterPlugin as Bindings, FilterPluginPre};
                check_instance(&loaded, &instance, |store, instance| {
                    Bindings::new(store, instance).map(drop)
                })?;
                let pre = FilterPluginPre::new(instance).map_err(interface)?;
                Plugin::Filter(FilterPlugin::new(loaded, pre))
            }
        })
    }

    /// Makes sure that `component` exports the interface of `plugin_type`, in a
    /// version that this host knows: a version that is compatible with
    /// [`API_VERSION`] by the rule of cargo, and that is not newer.
    fn check_api_version(
        &self,
        component: &Component,
        plugin_type: PluginType,
    ) -> Result<(), LoadProblem> {
        let prefix = format!("nle:plugin/{plugin_type}@");
        let component_type = component.component_type();
        let versions: Vec<&str> = component_type
            .exports(&self.engine)
            .filter_map(|(name, _)| name.strip_prefix(&prefix))
            .collect();
        let known = |version: &&str| {
            VersionReq::parse(&format!("^{version}"))
                .is_ok_and(|request| request.matches(&API_VERSION))
        };
        match versions.first() {
            None => Err(LoadProblem::NoExport { plugin_type }),
            Some(_) if versions.iter().any(known) => Ok(()),
            Some(found) => Err(LoadProblem::ApiVersion {
                plugin_type,
                found: (*found).to_owned(),
                known: API_VERSION,
            }),
        }
    }
}

/// The problem of an interface whose functions have other types.
fn interface(error: wasmtime::Error) -> LoadProblem {
    LoadProblem::Interface(format!("{error:#}"))
}

/// Makes one instance, and gives it to `bindings`, which finds the functions of
/// the interface and makes sure of their types.
fn check_instance(
    loaded: &Loaded,
    instance: &InstancePre<CallState>,
    bindings: impl Fn(&mut Store<CallState>, &Instance) -> wasmtime::Result<()> + Send + Sync,
) -> Result<(), LoadProblem> {
    loaded
        .run(|store| {
            let instance = instance.instantiate(&mut *store)?;
            Ok(bindings(store, &instance))
        })
        .map_err(|failure| LoadProblem::Start {
            failure,
            log: loaded.log().lines(),
        })?
        .map_err(interface)
}
