// #[cfg(test)]
// mod tests;

mod change_limit;
mod deposit;
mod init;
mod open;
mod set_limit;
mod set_trans_limit;
mod transfer_in;
mod transfer_out;
mod withdraw;

pub use change_limit::ChangeLimit;
pub use deposit::Deposit;
pub use init::InitPeriod;
pub use open::OpenPeriod;
pub use set_limit::SetLimit;
pub use set_trans_limit::SetTransLimit;
pub use transfer_in::TransferIn;
pub use transfer_out::TransferOut;
pub use withdraw::Withdraw;

#[cfg(feature = "test-utils")]
pub use change_limit::change_limit;
#[cfg(feature = "test-utils")]
pub use deposit::deposit;
#[cfg(feature = "test-utils")]
pub use init::init;
#[cfg(feature = "test-utils")]
pub use open::open;
#[cfg(feature = "test-utils")]
pub use set_limit::set_limit;
#[cfg(feature = "test-utils")]
pub use set_trans_limit::set_trans_limit;
#[cfg(feature = "test-utils")]
pub use transfer_in::transfer_in;
#[cfg(feature = "test-utils")]
pub use transfer_out::transfer_out;
#[cfg(feature = "test-utils")]
pub use withdraw::withdraw;

use crate::Transaction;
use unis::{
    diagnose::CheckError,
    domain::{Command, CommandEnum, Event},
    macros::{command_enum, event_enum},
};

#[event_enum(Transaction)]
pub enum TransactionEvent {
    PeriodInited(init::PeriodInited) = 0,
    PeriodOpened(open::PeriodOpened) = 1,
    LimitSetted(set_limit::LimitSetted) = 2,
    LimitChanged(change_limit::LimitChanged) = 3,
    TransLimitSetted(set_trans_limit::TransLimitSetted) = 4,
    DepositFinished(deposit::DepositFinished) = 5,
    WithdrawFinished(withdraw::WithdrawFinished) = 6,
    TransferOutFinished(transfer_out::TransferOutFinished) = 7,
    TransferInFinished(transfer_in::TransferInFinished) = 8,
}

#[command_enum]
pub enum TransactionCommand {
    InitPeriod(init::InitPeriod) = 0,
    OpenPeriod(open::OpenPeriod) = 1,
    SetLimit(set_limit::SetLimit) = 2,
    ChangeLimit(change_limit::ChangeLimit) = 3,
    SetTransLimit(set_trans_limit::SetTransLimit) = 4,
    Deposit(deposit::Deposit) = 5,
    Withdraw(withdraw::Withdraw) = 6,
    TransferOut(transfer_out::TransferOut) = 7,
    TransferIn(transfer_in::TransferIn) = 8,
}

impl CommandEnum for TransactionCommand {
    type A = Transaction;
    type E = TransactionEvent;

    #[inline(always)]
    async fn apply(self, agg: &mut Self::A) -> Result<Self::E, CheckError> {
        match self {
            TransactionCommand::InitPeriod(com) => {
                Ok(TransactionEvent::PeriodInited(com.process(agg)?))
            }
            TransactionCommand::OpenPeriod(com) => {
                Ok(TransactionEvent::PeriodOpened(com.process(agg)?))
            }
            TransactionCommand::SetLimit(com) => {
                Ok(TransactionEvent::LimitSetted(com.process(agg)?))
            }
            TransactionCommand::ChangeLimit(com) => {
                Ok(TransactionEvent::LimitChanged(com.process(agg)?))
            }
            TransactionCommand::SetTransLimit(com) => {
                Ok(TransactionEvent::TransLimitSetted(com.process(agg)?))
            }
            TransactionCommand::Deposit(com) => {
                Ok(TransactionEvent::DepositFinished(com.process(agg)?))
            }
            TransactionCommand::Withdraw(com) => {
                Ok(TransactionEvent::WithdrawFinished(com.process(agg)?))
            }
            TransactionCommand::TransferOut(com) => {
                Ok(TransactionEvent::TransferOutFinished(com.process(agg)?))
            }
            TransactionCommand::TransferIn(com) => {
                Ok(TransactionEvent::TransferInFinished(com.process(agg)?))
            }
        }
    }

    #[inline(always)]
    fn ctor(&self) -> bool {
        match self {
            TransactionCommand::InitPeriod(_) => true,
            TransactionCommand::OpenPeriod(_) => true,
            _ => false,
        }
    }
}
