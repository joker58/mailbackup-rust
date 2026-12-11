use std::sync::Arc;

use mailbackup_runtime::AppService;

pub struct DesktopState {
    pub service: Arc<AppService>,
}
