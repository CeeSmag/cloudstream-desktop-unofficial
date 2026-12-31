//! Runs extensions out-of-process and exposes them through the `ProviderGateway` trait.
//! Unsafe FFI is confined to the Windows Job/AppContainer and Linux Landlock/rlimit modules.
#![deny(unsafe_code)]

#[cfg(any(windows, test))]
mod acl_session_cache;
mod base64_decode;
mod call_timeouts;
mod converted_code;
#[cfg(feature = "test-support")]
pub mod fake_link_search;
#[cfg(feature = "test-support")]
pub mod fake_search_runtime;
mod jvm_crash_report;
mod jvm_profile;
mod load_reply_audit;
mod old_runtime_copy;
mod plugin_data_move;
mod plugin_data_process;
mod plugin_folders;
mod plugin_homes;
mod plugin_launches;
mod plugin_setting_reply;
#[cfg(test)]
mod plugin_trust_switch_tests;
mod plugin_worker_interception;
mod plugin_worker_maps;
mod plugin_worker_pool;
mod plugin_worker_resident;
mod plugin_worker_settings_ui;
mod plugin_worker_starts;
mod reply_router;
mod reply_wait;
mod rpc_message;
mod rpc_provider_gateway;
mod rpc_settings_ui;
mod rpc_transport;
mod rpc_video_interception;
#[cfg(windows)]
mod sidecar_app_container_acl;
#[cfg(windows)]
mod sidecar_app_container_attrs;
#[cfg(windows)]
mod sidecar_app_container_cmdline;
#[cfg(windows)]
mod sidecar_app_container_ffi;
#[cfg(windows)]
mod sidecar_app_container_launch;
#[cfg(windows)]
#[cfg(test)]
mod sidecar_app_container_launch_tests;
#[cfg(windows)]
mod sidecar_app_container_mirror;
#[cfg(windows)]
mod sidecar_app_container_profile;
#[cfg(any(windows, test))]
mod sidecar_child_programs;
#[cfg(windows)]
mod sidecar_job_object;
mod sidecar_launch_config;
#[cfg(target_os = "linux")]
mod sidecar_linux_landlock;
#[cfg(all(target_os = "linux", test))]
mod sidecar_linux_landlock_tests;
#[cfg(target_os = "linux")]
mod sidecar_linux_limits;
#[cfg(target_os = "linux")]
mod sidecar_linux_paths;
mod sidecar_output;
mod sidecar_process_kill;
#[cfg(any(windows, test))]
mod sidecar_process_mitigation;
mod sidecar_process_start;
mod sidecar_process_transport;
mod sidecar_replies;
mod sidecar_spawn_mode;
mod sidecar_spawn_thread;
#[cfg(test)]
#[cfg(windows)]
mod trusted_folder_tests;

pub use jvm_profile::JvmProfile;
pub use plugin_folders::PluginFolders;
pub use plugin_launches::PluginLaunches;
pub use plugin_worker_pool::PluginWorkerPool;
pub use rpc_provider_gateway::RpcProviderGateway;
pub use rpc_transport::RpcTransport;
pub use sidecar_launch_config::SidecarLaunchConfig;
pub use sidecar_process_transport::SidecarProcessTransport;
pub use sidecar_replies::check_reply;
pub use sidecar_spawn_thread::SidecarSpawner;

/// Removes the Windows AppContainer profile created for the plugin sidecar, if any.
/// On non-Windows platforms this is a no-op.
pub fn delete_sidecar_app_container() -> Result<(), extension_api::GatewayError> {
    #[cfg(windows)]
    {
        sidecar_app_container_profile::delete_sidecar_container()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}
