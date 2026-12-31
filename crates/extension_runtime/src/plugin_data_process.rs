//! Reads and writes what plugins have stored through a short-lived process per side, each with the rights
//! plugins of that side have (`PluginDataMain.kt`). So nothing with the viewer's rights ever opens a file an
//! untrusted plugin may have made, and a link planted there leads nowhere the plugin could not go itself.

use std::path::{Path, PathBuf};
use std::time::Duration;

use extension_api::GatewayError;
use serde_json::{json, Value};

use crate::plugin_data_move::{DataPage, DataSides, StoredData};
use crate::plugin_folders::Side;
use crate::plugin_launches::PluginLaunches;
use crate::{RpcTransport, SidecarProcessTransport};

/// Tells the sidecar to hand stored data over and to do nothing else.
const ONLY_DATA: &str = "-Dcloudstream.plugin.data.only=true";

/// Time for one step: the longest looks through the code of every plugin for the settings files it opens.
const STEP_TIMEOUT: Duration = Duration::from_secs(120);

/// Starts the processes.
pub(crate) struct DataProcesses(PluginLaunches);

impl DataProcesses {
    pub(crate) fn new(launches: PluginLaunches) -> Self {
        Self(launches)
    }
}

impl DataSides for DataProcesses {
    fn open(&self, side: Side, plugin: &Path) -> Box<dyn StoredData> {
        let mut config = self.0.of(side).clone();
        config.add_java_option(ONLY_DATA);
        Box::new(DataProcess {
            transport: SidecarProcessTransport::new(config),
            plugin: plugin.to_path_buf(),
        })
    }
}

/// One such process, started with the first call and ended when this is dropped.
struct DataProcess {
    transport: SidecarProcessTransport,
    plugin: PathBuf,
}

impl DataProcess {
    fn call(&self, method: &str, mut params: Value) -> Result<Value, GatewayError> {
        if let Some(fields) = params.as_object_mut() {
            fields.insert("path".to_owned(), json!(self.plugin.to_string_lossy()));
        }
        self.transport.call(method, params, STEP_TIMEOUT)
    }
}

impl StoredData for DataProcess {
    fn prepare(&self) {
        // Should this fail, the first real call fails as well and says why.
        let _ = self.call("ping", json!({}));
    }

    fn export(&self, first: bool, with_unknown: bool) -> Result<DataPage, GatewayError> {
        let params = json!({ "first": first, "withUnknown": with_unknown });
        self.call("export_plugin_data", params).map(DataPage)
    }

    fn import(&self, first: bool, page: DataPage) -> Result<(), GatewayError> {
        let params = json!({ "first": first, "page": page.0 });
        self.call("import_plugin_data", params).map(drop)
    }

    fn delete(&self) -> Result<(), GatewayError> {
        self.call("delete_plugin_data", json!({})).map(drop)
    }
}
