use anchor_lang::prelude::*;
use anchor_lang::solana_program::{instruction::{AccountMeta, Instruction}, program::invoke_signed};

declare_id!("GBWZzz9ny1wcAQjUXZBx1aXHMrqAVt56jqJHrLZamJea");

#[program]
pub mod test_forwarder {
    use super::*;

    pub fn forward<'info>(ctx: Context<'info, Forward<'info>>, metadata: Vec<u8>, report: Vec<u8>) -> Result<()> {
        let receiver = ctx.accounts.receiver_program.key();
        let state = ctx.accounts.state.key();
        let (authority, bump) = Pubkey::find_program_address(&[b"forwarder", state.as_ref(), receiver.as_ref()], &crate::ID);
        require_keys_eq!(authority, ctx.accounts.forwarder_authority.key());

        let mut data = vec![214, 173, 18, 221, 173, 148, 151, 208];
        metadata.serialize(&mut data)?;
        report.serialize(&mut data)?;

        let mut metas = vec![
            AccountMeta::new_readonly(state, false),
            AccountMeta::new_readonly(authority, true),
        ];
        let mut infos = vec![ctx.accounts.state.to_account_info(), ctx.accounts.forwarder_authority.to_account_info()];
        for acc in ctx.remaining_accounts.iter() {
            metas.push(if acc.is_writable { AccountMeta::new(acc.key(), false) } else { AccountMeta::new_readonly(acc.key(), false) });
            infos.push(acc.clone());
        }
        let ix = Instruction { program_id: receiver, accounts: metas, data };
        invoke_signed(&ix, &infos, &[&[b"forwarder", state.as_ref(), receiver.as_ref(), &[bump]]])?;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Forward<'info> {
    pub state: UncheckedAccount<'info>,
    pub forwarder_authority: UncheckedAccount<'info>,
    #[account(executable)]
    pub receiver_program: UncheckedAccount<'info>,
}
