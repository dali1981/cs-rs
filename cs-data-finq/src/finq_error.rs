use cs_domain::repositories::RepositoryError;
use finq_sdk::{ClientError, ConfigError, FlatfileError, SdkError, WebSocketError};

/// Map a `finq_sdk::SdkError` to a domain `RepositoryError`, keeping "no data"
/// distinct from read, IO, and parse failures (ADR-0004, SPEC-vendor-boundary R6).
pub(crate) fn map_finq_error(err: SdkError, context: &str) -> RepositoryError {
    match err {
        SdkError::NoData { .. } => RepositoryError::NotFound(format!("{context}: {err}")),
        SdkError::Validation(val_err) => RepositoryError::Parse(format!("{context}: {val_err}")),
        SdkError::InvalidDateRange { .. } => RepositoryError::Parse(format!("{context}: {err}")),
        SdkError::Config(cfg_err) => match cfg_err {
            ConfigError::MissingApiKey | ConfigError::MissingDataDir => {
                RepositoryError::Storage(format!("{context}: {cfg_err}"))
            }
        },
        SdkError::Flatfiles(flat_err) => match flat_err {
            FlatfileError::NoDataAvailable { .. } | FlatfileError::FileNotFound { .. } => {
                RepositoryError::NotFound(format!("{context}: {flat_err}"))
            }
            FlatfileError::Io(io_err) => RepositoryError::Io(std::io::Error::new(
                io_err.kind(),
                format!("{context}: {io_err}"),
            )),
            FlatfileError::Parquet(polars_err) => {
                RepositoryError::Polars(format!("{context}: {polars_err}"))
            }
            FlatfileError::SchemaMismatch(msg) => {
                RepositoryError::Parse(format!("{context}: {msg}"))
            }
            FlatfileError::Validation(val_err) => {
                RepositoryError::Parse(format!("{context}: {val_err}"))
            }
            FlatfileError::InvalidDateRange { .. } => {
                RepositoryError::Parse(format!("{context}: {flat_err}"))
            }
            FlatfileError::InvalidTimeframe(tf) => {
                RepositoryError::Unsupported(format!("{context}: invalid timeframe: {tf}"))
            }
        },
        SdkError::Rest(rest_err) => match rest_err {
            ClientError::NotFound(_) => RepositoryError::NotFound(format!("{context}: {rest_err}")),
            ClientError::ParseError(_) | ClientError::Json(_) => {
                RepositoryError::Parse(format!("{context}: {rest_err}"))
            }
            ClientError::MissingApiKey
            | ClientError::AuthFailed(_)
            | ClientError::ServerError { .. }
            | ClientError::Timeout
            | ClientError::Connection(_)
            | ClientError::Http(_) => RepositoryError::Storage(format!("{context}: {rest_err}")),
        },
        SdkError::WebSocket(ws_err) => match ws_err {
            WebSocketError::ParseError(_)
            | WebSocketError::Json(_)
            | WebSocketError::Validation(_) => {
                RepositoryError::Parse(format!("{context}: {ws_err}"))
            }
            WebSocketError::ConnectionFailed(_)
            | WebSocketError::AuthFailed
            | WebSocketError::ConnectionClosed
            | WebSocketError::SubscriptionFailed { .. }
            | WebSocketError::InvalidChannel(_)
            | WebSocketError::Protocol(_) => {
                RepositoryError::Storage(format!("{context}: {ws_err}"))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finq_sdk::{ClientError, ConfigError, ValidationError, WebSocketError};
    use std::path::PathBuf;

    #[test]
    fn not_found_sdk_errors_map_to_repository_not_found() {
        let cases = [
            SdkError::NoData {
                symbol: "AAPL".into(),
                date: "2025-02-25".into(),
            },
            SdkError::Flatfiles(FlatfileError::NoDataAvailable {
                symbol: "AAPL".into(),
                from: "2025-02-25".into(),
                to: "2025-02-25".into(),
            }),
            SdkError::Flatfiles(FlatfileError::FileNotFound {
                path: PathBuf::from("/tmp/missing.parquet"),
            }),
            SdkError::Rest(ClientError::NotFound("missing".into())),
        ];

        for err in cases {
            let mapped = map_finq_error(err, "ctx");
            assert!(
                matches!(mapped, RepositoryError::NotFound(_)),
                "expected NotFound, got {mapped:?}"
            );
        }
    }

    #[test]
    fn non_not_found_sdk_errors_never_map_to_not_found() {
        let cases = vec![
            (
                SdkError::Flatfiles(FlatfileError::Io(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "denied",
                ))),
                "io",
            ),
            (
                SdkError::Flatfiles(FlatfileError::Parquet(polars::error::PolarsError::NoData(
                    "corrupt".into(),
                ))),
                "polars",
            ),
            (
                SdkError::Flatfiles(FlatfileError::SchemaMismatch("bad schema".into())),
                "parse",
            ),
            (
                SdkError::Flatfiles(FlatfileError::Validation(ValidationError::InvalidPrice)),
                "parse",
            ),
            (
                SdkError::Flatfiles(FlatfileError::InvalidDateRange {
                    from: "2025-02-26".into(),
                    to: "2025-02-25".into(),
                }),
                "parse",
            ),
            (SdkError::Validation(ValidationError::InvalidPrice), "parse"),
            (
                SdkError::InvalidDateRange {
                    from: "2025-02-26".into(),
                    to: "2025-02-25".into(),
                },
                "parse",
            ),
            (
                SdkError::Rest(ClientError::ParseError("bad".into())),
                "parse",
            ),
            (
                SdkError::WebSocket(WebSocketError::ParseError("bad".into())),
                "parse",
            ),
            (
                SdkError::Flatfiles(FlatfileError::InvalidTimeframe("7m".into())),
                "unsupported",
            ),
            (SdkError::Config(ConfigError::MissingApiKey), "storage"),
            (SdkError::Rest(ClientError::Timeout), "storage"),
            (
                SdkError::Rest(ClientError::Connection("reset".into())),
                "storage",
            ),
            (
                SdkError::Rest(ClientError::ServerError {
                    status: 500,
                    message: "boom".into(),
                }),
                "storage",
            ),
            (
                SdkError::Rest(ClientError::AuthFailed("bad key".into())),
                "storage",
            ),
            (SdkError::Rest(ClientError::MissingApiKey), "storage"),
            (
                SdkError::WebSocket(WebSocketError::ConnectionClosed),
                "storage",
            ),
        ];

        for (err, expected) in cases {
            let mapped = map_finq_error(err, "ctx");
            let matches_expected = match expected {
                "io" => matches!(
                    &mapped,
                    RepositoryError::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied
                ),
                "polars" => matches!(mapped, RepositoryError::Polars(_)),
                "parse" => matches!(mapped, RepositoryError::Parse(_)),
                "unsupported" => matches!(mapped, RepositoryError::Unsupported(_)),
                "storage" => matches!(mapped, RepositoryError::Storage(_)),
                _ => false,
            };
            assert!(matches_expected, "expected {expected}, got {mapped:?}");
            assert!(
                mapped.to_string().contains("ctx"),
                "missing context 'ctx' in mapped {expected} error: {mapped}"
            );
        }
    }
}
