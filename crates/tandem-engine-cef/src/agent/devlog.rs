//! Reading an agent page's journal of console messages and requests. See
//! [`super::journal`] and ADR 0058.

use tandem_core::{DevLog, DevLogQuery};
use tandem_engine::EngineError;

use super::AgentPage;

impl AgentPage {
    /// Reads the page's journal as `query` asks. Turns on the events it is kept
    /// from first, for a page the agent has not driven yet, such as one it just took.
    pub(super) async fn read_log(&mut self, query: &DevLogQuery) -> Result<DevLog, EngineError> {
        self.track_network(false).await?;
        let devtools = self.page_events().await?;
        devtools.journal(|journal| journal.read(query))
    }
}
