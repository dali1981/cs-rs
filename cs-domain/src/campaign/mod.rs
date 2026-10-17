//! Trading campaign and session scheduling
//!
//! A campaign defines the trading intent for one symbol.
//! Sessions are the atomic execution units generated from campaigns.

mod period_policy;
mod schedule;
mod session;
mod trading_campaign;

pub use period_policy::PeriodPolicy;
pub use schedule::SessionSchedule;
pub use session::{EarningsTimingType, SessionAction, SessionContext, TradingSession};
pub use trading_campaign::{SessionError, TradingCampaign};
