use cs_domain::repositories::RepositoryError;
use finq_sdk::{FlatfileError, SdkError};

/// Map a `finq_sdk::SdkError` to a domain `RepositoryError`, keeping "no data"
/// distinct from read, IO, and parse failures (ADR-0004, SPEC-vendor-boundary R6).
pub(crate) fn map_finq_error(err: SdkError, context: &str) -> RepositoryError {
    match err {
        SdkError::NoData { .. }
        | SdkError::Flatfiles(
            FlatfileError::NoDataAvailable { .. } | FlatfileError::FileNotFound { .. },
        ) => RepositoryError::NotFound(format!("{context}: {err}")),
        SdkError::Flatfiles(FlatfileError::Io(io_err)) => RepositoryError::Io(io_err),
        SdkError::Flatfiles(FlatfileError::SchemaMismatch(msg)) => {
            RepositoryError::Parse(format!("{context}: {msg}"))
        }
        SdkError::Flatfiles(FlatfileError::Validation(val_err)) => {
            RepositoryError::Parse(format!("{context}: {val_err}"))
        }
        SdkError::Validation(val_err) => RepositoryError::Parse(format!("{context}: {val_err}")),
        SdkError::Flatfiles(FlatfileError::Parquet(polars_err)) => {
            RepositoryError::Polars(format!("{context}: {polars_err}"))
        }
        other => RepositoryError::Polars(format!("{context}: {other}")),
    }
}
