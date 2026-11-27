use anchor_lang::prelude::*;

#[error_code]
pub enum EscrowError {
    #[msg("New orders are paused")]
    Paused,
    #[msg("Only the order signer can fund orders")]
    NotOrderSigner,
    #[msg("The order id does not match the terms")]
    WrongOrderId,
    #[msg("The payment window has closed")]
    PayByPassed,
    #[msg("The payment window is still open")]
    NotExpiredYet,
    #[msg("Bad terms")]
    BadTerms,
    #[msg("The deposit holds less than the price")]
    Underpaid,
    #[msg("Too many open orders")]
    IndexFull,
    #[msg("The forwarder authority is not the expected PDA")]
    InvalidForwarderAuthority,
    #[msg("The forwarder state is not the configured one")]
    InvalidForwarderState,
    #[msg("Metadata is too short")]
    BadMetadata,
    #[msg("The report comes from another workflow")]
    WrongWorkflow,
    #[msg("The report is for another network")]
    WrongNetwork,
    #[msg("The observation is from the future")]
    FutureObservation,
    #[msg("The order account does not match the report")]
    WrongOrder,
    #[msg("The order is not in a state that allows this")]
    WrongState,
    #[msg("Too early")]
    TooEarly,
    #[msg("An account does not match the order")]
    WrongAccount,
    #[msg("Only the owner can do this")]
    NotOwner,
    #[msg("Nothing is pending")]
    NoPending,
    #[msg("Only the program's upgrade authority can initialize it")]
    NotUpgradeAuthority,
    #[msg("Arithmetic overflow")]
    Overflow,
}
