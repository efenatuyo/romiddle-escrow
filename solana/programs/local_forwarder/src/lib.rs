use anchor_lang::prelude::*;
use anchor_lang::solana_program::{
    instruction::{AccountMeta, Instruction},
    program::invoke_signed,
};

declare_id!("E1rw6k9dNPSyC3Nur4b7e8rSjWopyw7qC5jqtithkPTb");

pub const STATE_SEED: &[u8] = b"state";
pub const FORWARDER_SEED: &[u8] = b"forwarder";
pub const ON_REPORT: [u8; 8] = [214, 173, 18, 221, 173, 148, 151, 208];

#[program]
pub mod local_forwarder {
    use super::*;

    pub fn init_state(ctx: Context<InitState>) -> Result<()> {
        let s = &mut ctx.accounts.state;
        s.oracle = ctx.accounts.oracle.key();
        s.bump = ctx.bumps.state;
        Ok(())
    }

    pub fn report<'info>(ctx: Context<'info, Report<'info>>, metadata: Vec<u8>, report: Vec<u8>) -> Result<()> {
        let receiver = ctx.accounts.receiver_program.key();
        let state = ctx.accounts.state.key();
        let (authority, bump) = Pubkey::find_program_address(&[FORWARDER_SEED, state.as_ref(), receiver.as_ref()], &crate::ID);
        require_keys_eq!(authority, ctx.accounts.forwarder_authority.key(), RelayError::WrongAuthority);

        let mut data = ON_REPORT.to_vec();
        metadata.serialize(&mut data)?;
        report.serialize(&mut data)?;

        let mut metas = vec![AccountMeta::new_readonly(state, false), AccountMeta::new_readonly(authority, true)];
        let mut infos = vec![ctx.accounts.state.to_account_info(), ctx.accounts.forwarder_authority.to_account_info()];
        for acc in ctx.remaining_accounts.iter() {
            metas.push(if acc.is_writable { AccountMeta::new(acc.key(), false) } else { AccountMeta::new_readonly(acc.key(), false) });
            infos.push(acc.clone());
        }
        let ix = Instruction { program_id: receiver, accounts: metas, data };
        invoke_signed(&ix, &infos, &[&[FORWARDER_SEED, state.as_ref(), receiver.as_ref(), &[bump]]])?;
        Ok(())
    }
}

#[account]
#[derive(InitSpace)]
pub struct State {
    pub oracle: Pubkey,
    pub bump: u8,
}

#[derive(Accounts)]
pub struct InitState<'info> {
    #[account(mut)]
    pub oracle: Signer<'info>,
    #[account(init, payer = oracle, space = 8 + State::INIT_SPACE, seeds = [STATE_SEED, oracle.key().as_ref()], bump)]
    pub state: Account<'info, State>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Report<'info> {
    #[account(seeds = [STATE_SEED, oracle.key().as_ref()], bump = state.bump, has_one = oracle @ RelayError::WrongOracle)]
    pub state: Account<'info, State>,
    pub oracle: Signer<'info>,
    pub forwarder_authority: UncheckedAccount<'info>,
    #[account(executable)]
    pub receiver_program: UncheckedAccount<'info>,
}

#[error_code]
pub enum RelayError {
    #[msg("The forwarder authority is not this program's PDA for the state and receiver")]
    WrongAuthority,
    #[msg("The report is not signed by the state's oracle")]
    WrongOracle,
}
