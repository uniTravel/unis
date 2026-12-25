// #[cfg(test)]
// mod tests;

mod approve;
mod create;
mod limit;
mod verify;

pub use approve::ApproveAccount;
pub use create::CreateAccount;
pub use limit::LimitAccount;
pub use verify::VerifyAccount;

#[cfg(feature = "test-utils")]
pub use approve::approve;
#[cfg(feature = "test-utils")]
pub use create::create;
#[cfg(feature = "test-utils")]
pub use limit::limit;
#[cfg(feature = "test-utils")]
pub use verify::verify;

use crate::Account;
use unis::{
    diagnose::CheckError,
    domain::{Command, CommandEnum, Event},
    macros::{command_enum, event_enum},
};

#[event_enum(Account)]
pub enum AccountEvent {
    Created(create::AccountCreated) = 0,
    Verified(verify::AccountVerified) = 1,
    Approved(approve::AccountApproved) = 2,
    Limited(limit::AccountLimited) = 3,
}

#[command_enum]
pub enum AccountCommand {
    Create(create::CreateAccount) = 0,
    Verify(verify::VerifyAccount) = 1,
    Approve(approve::ApproveAccount) = 2,
    Limit(limit::LimitAccount) = 3,
}

impl CommandEnum for AccountCommand {
    type A = Account;
    type E = AccountEvent;

    #[inline(always)]
    async fn apply(self, agg: &mut Self::A) -> Result<Self::E, CheckError> {
        match self {
            AccountCommand::Create(com) => Ok(AccountEvent::Created(com.process(agg)?)),
            AccountCommand::Verify(com) => Ok(AccountEvent::Verified(com.process(agg)?)),
            AccountCommand::Limit(com) => Ok(AccountEvent::Limited(com.process(agg)?)),
            AccountCommand::Approve(com) => Ok(AccountEvent::Approved(com.process(agg)?)),
        }
    }

    #[inline(always)]
    fn ctor(&self) -> bool {
        match self {
            AccountCommand::Create(_) => true,
            _ => false,
        }
    }
}
