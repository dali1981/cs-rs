//! CLI wrapper for CallPut with ValueEnum support

use clap::ValueEnum;
use cs_domain::CallPut;

/// CLI argument type for option type (with clap ValueEnum)
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OptionTypeArg {
    /// Call option
    Call,
    /// Call option (short alias)
    #[value(alias = "c")]
    C,
    /// Put option
    Put,
    /// Put option (short alias)
    #[value(alias = "p")]
    P,
}

impl From<OptionTypeArg> for CallPut {
    fn from(arg: OptionTypeArg) -> Self {
        match arg {
            OptionTypeArg::Call | OptionTypeArg::C => CallPut::Call,
            OptionTypeArg::Put | OptionTypeArg::P => CallPut::Put,
        }
    }
}
