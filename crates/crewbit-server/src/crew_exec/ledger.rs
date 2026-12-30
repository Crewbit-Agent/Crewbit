//! Which table a run is accounted in. The Gateway and runners enforce the same limits for both; only the record differs.
use crewbit_store::Result;
use crewbit_store::repo::crew_exec::{CrewExecRepository, CrewExecution, Usage};
use crewbit_store::repo::discovery::DiscoveryRepository;
use sqlx::SqlitePool;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ledger {
    /// A Project execution (`crew_executions`).
    Execution,
    /// A Project Discovery turn (`discovery_turns`): planning only, no Project.
    Discovery,
}

impl Ledger {
    pub(crate) async fn get(self, pool: &SqlitePool, id: &str) -> Result<CrewExecution> {
        match self {
            Self::Execution => CrewExecRepository::get(pool, id).await,
            Self::Discovery => DiscoveryRepository::execution(pool, id).await,
        }
    }
    pub(crate) async fn add_usage(self, pool: &SqlitePool, id: &str, u: &Usage) -> Result<()> {
        match self {
            Self::Execution => CrewExecRepository::add_usage(pool, id, u).await.map(drop),
            Self::Discovery => DiscoveryRepository::add_usage(pool, id, u).await,
        }
    }
    pub(crate) async fn note_failed_request(self, pool: &SqlitePool, id: &str) -> Result<()> {
        match self {
            Self::Execution => CrewExecRepository::note_failed_request(pool, id).await,
            Self::Discovery => DiscoveryRepository::note_failed_request(pool, id).await,
        }
    }
    pub(crate) async fn event(
        self,
        pool: &SqlitePool,
        id: &str,
        kind: &str,
        detail: &serde_json::Value,
    ) -> Result<()> {
        match self {
            Self::Execution => CrewExecRepository::event(pool, id, kind, detail).await,
            Self::Discovery => DiscoveryRepository::event(pool, id, kind, detail).await,
        }
    }
}
