use cs_domain::repositories::RepositoryError;
use ib_data_collector::Error as IbError;

/// Map an `ib_data_collector::Error` to a domain `RepositoryError`, keeping
/// "no data" distinct from IO, parse, and storage failures (R6, APP-08).
pub(crate) fn map_ib_error(err: IbError, context: &str) -> RepositoryError {
    match err {
        IbError::NoData(msg) => RepositoryError::NotFound(format!("{context}: {msg}")),
        IbError::Io(io_err) => RepositoryError::Storage(format!("IO error: {io_err}")),
        IbError::Json(e) => RepositoryError::Parse(format!("{context}: {e}")),
        IbError::Toml(e) => RepositoryError::Parse(format!("{context}: {e}")),
        IbError::Parquet(e) => RepositoryError::Storage(format!("{context}: parquet error: {e}")),
        IbError::Arrow(e) => RepositoryError::Storage(format!("{context}: arrow error: {e}")),
        IbError::Storage(msg)
        | IbError::Config(msg)
        | IbError::Connection(msg)
        | IbError::IbApi(msg) => RepositoryError::Storage(format!("{context}: {msg}")),
    }
}
