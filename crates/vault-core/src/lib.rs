mod crypto;
mod gateway;
mod models;
mod store;

pub use gateway::{Gateway, IconCollection, ProxyRequest, ProxyResponse, SubscriptionDraft};
pub use models::{BackendInput, SafeBackendSummary};
pub use store::{nutstore, MasterKeyProvider, Vault};
pub type Result<T> = std::result::Result<T, &'static str>;
